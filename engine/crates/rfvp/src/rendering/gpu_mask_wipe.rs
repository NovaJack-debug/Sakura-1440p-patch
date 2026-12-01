use crate::rfvp_render::{GpuCommonResources, RenderTarget};
use crate::subsystem::resources::motion_manager::{DissolveType, MotionManager};

pub(super) struct GpuMaskWipe {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    snapshot: Option<RenderTarget>,
    binding: Option<wgpu::BindGroup>,
    source: Option<(u32, u64, String)>,
    phase: Option<(u32, bool)>,
}

pub(super) fn uses_gpu_wipe(motion: &MotionManager) -> bool {
    matches!(
        motion.get_dissolve_type(),
        DissolveType::MaskFadeIn | DissolveType::MaskFadeInOut
    )
}

impl GpuMaskWipe {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let texture_binding = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wipe inputs"),
            entries: &[
                texture_binding(0, wgpu::TextureSampleType::Float { filterable: false }),
                texture_binding(1, wgpu::TextureSampleType::Uint),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                    count: None,
                },
            ],
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wipe phase"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mask wipe layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mask wipe"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gpu_mask_wipe.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mask wipe"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "fullscreen",
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "dissolve",
                targets: &[Some(wgpu::ColorTargetState {
                    format: RenderTarget::FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        Self {
            pipeline,
            layout,
            params,
            snapshot: None,
            binding: None,
            source: None,
            phase: None,
        }
    }

    pub(super) fn prepare(
        &mut self,
        resources: &GpuCommonResources,
        encoder: &mut wgpu::CommandEncoder,
        target: &RenderTarget,
        motion: &MotionManager,
    ) {
        if !uses_gpu_wipe(motion) {
            self.source = None;
            self.binding = None;
            self.phase = None;
            return;
        }

        let serial = motion.get_dissolve_serial();
        let mask_graph = motion.get_dissolve_mask_graph();
        let generation = mask_graph.get_generation();
        let path = mask_graph.get_texture_path();
        let source_changed = self.source.as_ref().map_or(true, |(s, g, p)| {
            *s != serial || *g != generation || p != path
        });
        let size = target.backing_size();
        let resize = self.snapshot.as_ref().map_or(true, |snapshot| {
            snapshot.backing_size() != size || snapshot.logical_size() != target.logical_size()
        });
        if source_changed || resize {
            self.source = Some((serial, generation, path.to_owned()));
            self.binding = None;
            let Some((width, height, _, _, alpha)) = mask_graph.export_alpha_mask() else {
                return;
            };
            if width == 0 || height == 0 {
                return;
            }
            if resize {
                self.snapshot = Some(RenderTarget::new(
                    resources,
                    target.logical_size(),
                    size,
                    Some("wipe previous frame"),
                ));
            }
            let snapshot = self.snapshot.as_ref().expect("wipe snapshot allocated");
            target.encode_copy_to(encoder, snapshot);

            let extent = wgpu::Extent3d {
                width: u32::from(width),
                height: u32::from(height),
                depth_or_array_layers: 1,
            };
            let mask = resources.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("wipe alpha mask"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Uint,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            resources.queue.write_texture(
                mask.as_image_copy(),
                &alpha,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(extent.width),
                    rows_per_image: Some(extent.height),
                },
                extent,
            );
            let mask_view = mask.create_view(&Default::default());
            self.binding = Some(resources.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("wipe frame and mask"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(snapshot.raw_view()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&mask_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.params.as_entire_binding(),
                    },
                ],
            }));
        }

        let hard = motion.get_dissolve_type() == DissolveType::MaskFadeIn;
        let alpha = motion.get_dissolve_alpha().clamp(0.0, 1.0);
        let phase = if hard {
            ((1.0 - alpha) * 255.0) as u32
        } else {
            (alpha * 510.0 + 0.5) as u32
        };
        if self.phase != Some((phase, hard)) {
            self.phase = Some((phase, hard));
            resources.queue.write_buffer(
                &self.params,
                0,
                bytemuck::cast_slice(&[phase, u32::from(hard), 0, 0]),
            );
        }
    }

    pub(super) fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if let Some(binding) = &self.binding {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, binding, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
