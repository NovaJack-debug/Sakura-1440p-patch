#[path = "gpu_mask_wipe.rs"]
mod gpu_mask_wipe;
#[path = "portrait_view.rs"]
mod portrait_view;
#[path = "sakura_petals.rs"]
mod sakura_petals;
#[cfg(windows)]
#[path = "sakura_options.rs"]
mod sakura_options;
use gpu_mask_wipe::{uses_gpu_wipe, GpuMaskWipe};

use std::{collections::HashMap, sync::Arc};

use glam::{mat4, vec2, vec3, vec4, Mat4, Vec2, Vec3, Vec4};
use image::DynamicImage;

use crate::{
    rfvp_render::{
        pipelines::sprite::SpritePipeline,
        vertices::{PosColTexVertex, VertexSource},
        GpuCommonResources, GpuTexture, RenderTarget, TextureBindGroup, VertexBuffer,
    },
    subsystem::resources::{
        color_manager::ColorManager,
        motion_manager::{snow::SnowMotion, MotionManager},
    },
};

use crate::subsystem::resources::{
    graph_buff::{GraphBuff, GraphBuffLoadKind},
    prim::{Prim, PrimManager, PrimType},
};

#[derive(Clone, Copy, Debug)]
enum DrawTextureKey {
    #[cfg(windows)]
    Interface,
    #[cfg(windows)]
    MenuReturn,
    Graph(u16),
    White,
    Mask,
    /// Sprt texture id -1: the frame last shown (see `capture_prev_frame`).
    PrevFrame,
}

#[derive(Clone, Debug)]
struct DrawItem {
    reading: bool,
    tex: DrawTextureKey,
    /// `PrimSetBlend(id, 1)`: SRCALPHA/ONE instead of SRCALPHA/INVSRCALPHA.
    additive: bool,
    vertex_range: std::ops::Range<u32>,
}

#[derive(Debug)]
struct GraphGpuEntry {
    generation: u64,
    texture: Arc<GpuTexture>,
}

/// GPU primitive renderer for Sprt/Tile/Group traversal.
///
/// Design goals:
/// - Preserve scene graph draw order.
/// - Upload GraphBuff images to GPU lazily and refresh on generation bumps.
/// - Keep rendering code independent from scripting/syscall layers.
pub struct GpuPrimRenderer {
    #[cfg(windows)]
    options: sakura_options::Options,
    #[cfg(windows)]
    menu_cache: sakura_options::MenuCache,
    pub portrait_view: portrait_view::PortraitView,
    virtual_size: (u32, u32),
    vb: VertexBuffer<PosColTexVertex>,
    vb_capacity: u32,
    vertices: Vec<PosColTexVertex>,
    draws: Vec<DrawItem>,
    /// Draw boundary: items [0..root0_draw_end) belong to the root=0 prim tree.
    /// Items [root0_draw_end..] belong to the overlay/custom root prim tree.
    root0_draw_end: usize,
    graph_cache: HashMap<u16, GraphGpuEntry>,
    white: GpuTexture,
    mask_wipe: GpuMaskWipe,
    mask_frame: super::mask_dissolve::MaskDissolveFrame,
    mask_texture: Option<GraphGpuEntry>,
    /// The frame last shown, for Sprt texture id -1; copied each frame one is drawn.
    text_scene: Option<([RenderTarget;2],std::time::Instant,u16)>,
    prev_frame: Option<RenderTarget>,
    /// Whether the draw list built last samples `prev_frame`.
    wants_prev_frame: bool,

    // Debug HUD: prim tile preview (opt-in via env)
    debug_tiles: Vec<DebugPrimTile>,
    debug_tiles_enabled: bool,
    debug_tiles_max: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PrimRenderStats {
    pub quad_count: usize,
    pub vertex_count: usize,
    pub draw_calls: usize,
    pub cached_graphs: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebugPrimTileKind {
    Sprt,
    Text,
    Snow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DebugPrimTile {
    pub prim_id: i16,
    pub graph_id: u16,
    pub kind: DebugPrimTileKind,

    // Graph state snapshot (from GraphBuff) at the time the tile was collected.
    // This is intentionally small and Copy so we can pass tiles through the HUD snapshot.
    pub graph_gen: u64,
    pub graph_ready: bool,
    pub graph_has_cpu: bool,
    pub graph_w: u16,
    pub graph_h: u16,
    pub graph_r: u8,
    pub graph_g: u8,
    pub graph_b: u8,
}

impl GpuPrimRenderer {
    fn use_nearest_graph_sampler(graph_id: u16, graph: &GraphBuff) -> bool {
        (4064..=4095).contains(&graph_id) || graph.load_kind == GraphBuffLoadKind::GaijiGlyph
    }

    pub fn new(resources: Arc<GpuCommonResources>, virtual_size: (u32, u32)) -> Self {
        let vb_capacity = 1024 * 6; // initial: 1024 quads
        let vb = VertexBuffer::new_updatable(
            resources.as_ref(),
            vb_capacity,
            Some("GpuPrimRenderer.vertex_buffer"),
        );

        let white = {
            let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 255, 255, 255]));
            GpuTexture::new(
                resources.as_ref(),
                &DynamicImage::ImageRgba8(img),
                Some("white_1x1"),
            )
        };

        Self {
            #[cfg(windows)]
            options: Default::default(),
            #[cfg(windows)]
            menu_cache: sakura_options::MenuCache::new(resources.clone()),
            portrait_view: Default::default(),
            virtual_size,
            vb,
            vb_capacity,
            vertices: Vec::with_capacity(vb_capacity as usize),
            draws: Vec::new(),
            root0_draw_end: 0,
            graph_cache: HashMap::new(),
            white,
            mask_wipe: GpuMaskWipe::new(&resources.device),
            mask_frame: Default::default(),
            mask_texture: None,
            text_scene: None,
            prev_frame: None,
            wants_prev_frame: false,

            debug_tiles: Vec::new(),
            debug_tiles_enabled: false,
            debug_tiles_max: 0,
        }
    }

    pub fn set_virtual_size(&mut self, virtual_size: (u32, u32)) {
        self.virtual_size = virtual_size;
    }

    pub fn stats(&self) -> PrimRenderStats {
        // Each quad is two triangles => 6 vertices.
        let vertex_count = self.vertices.len();
        let quad_count = vertex_count / 6;
        PrimRenderStats {
            quad_count,
            vertex_count,
            draw_calls: self.draws.len(),
            cached_graphs: self.graph_cache.len(),
        }
    }

    pub fn debug_tiles(&self) -> &[DebugPrimTile] {
        &self.debug_tiles
    }

    pub fn debug_graph_native(
        &self,
        graph_id: u16,
    ) -> Option<(u64, &wgpu::TextureView, (u32, u32))> {
        let e = self.graph_cache.get(&graph_id)?;
        Some((e.generation, e.texture.raw_view(), e.texture.size()))
    }

    pub fn prepare_mask_wipe(
        &mut self,
        resources: &GpuCommonResources,
        encoder: &mut wgpu::CommandEncoder,
        target: &RenderTarget,
        motion: &MotionManager,
    ) {
        self.mask_wipe.prepare(resources, encoder, target, motion);
    }

    pub fn draw_mask_wipe<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        self.mask_wipe.draw(render_pass);
    }

    pub fn remove_graph_cache(&mut self, graph_id: u16) {
        self.graph_cache.remove(&graph_id);
    }

    fn prune_unloaded_graph_cache(&mut self, graphs: &[GraphBuff]) {
        self.graph_cache
            .retain(|graph_id, _| match graphs.get(*graph_id as usize) {
                Some(graph) => {
                    graph.get_texture_ready()
                        && (graph.get_texture().is_some() || graph.is_cpu_evicted())
                }
                None => false,
            });
    }

    /// Whether the GPU holds `graph_id` at `generation` (so its CPU copy may be evicted).
    pub fn is_graph_uploaded(&self, graph_id: u16, generation: u64) -> bool {
        self.graph_cache
            .get(&graph_id)
            .map_or(false, |e| e.generation == generation)
    }

    #[cfg(windows)]
    pub(crate) fn sync_options_font(&mut self, game: &crate::subsystem::world::GameData) {
        if self.options.sync(game) {
            self.menu_cache.prepare(game, &self.options);
            let graphs = game.motion_manager.graphs();
            self.graph_cache.retain(|id, _| {
                !graphs.get(*id as usize).is_some_and(|g| sakura_options::affected(g.get_texture_path()))
            });
        }
    }

    /// Use original atlas coordinates even after an HD upload and CPU eviction.
    fn graph_pixel_size(&self, _graph_id: u16, g: &GraphBuff) -> (u32, u32) {
        g.image_dimensions().unwrap_or((0, 0))
    }

    fn reload_debug_tile_cfg(&mut self) {
        let enabled = std::env::var("FVP_TEST").as_deref() == Ok("1");

        let max_tiles: usize = std::env::var("RFVP_HUD_PRIM_TILES_MAX")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(128);

        self.debug_tiles_enabled = enabled;
        self.debug_tiles_max = if enabled { max_tiles.max(1) } else { 0 };
    }

    fn push_debug_tile(
        &mut self,
        prim_id: i16,
        graph_id: u16,
        kind: DebugPrimTileKind,
        graph: Option<&GraphBuff>,
    ) {
        if !self.debug_tiles_enabled {
            return;
        }
        if self.debug_tiles.len() >= self.debug_tiles_max {
            return;
        }
        // Dedup by prim id (one tile per prim is enough for debugging).
        if self.debug_tiles.iter().any(|t| t.prim_id == prim_id) {
            return;
        }
        let (gen, ready, has_cpu, w, h) = match graph {
            Some(g) => (
                g.get_generation(),
                g.get_texture_ready(),
                g.get_texture().is_some(),
                g.get_width(),
                g.get_height(),
            ),
            None => (0, false, false, 0, 0),
        };
        let (r, g, b) = match graph {
            Some(gr) => (gr.get_r_value(), gr.get_g_value(), gr.get_b_value()),
            None => (0, 0, 0),
        };

        self.debug_tiles.push(DebugPrimTile {
            prim_id,
            graph_id,
            kind,
            graph_gen: gen,
            graph_ready: ready,
            graph_has_cpu: has_cpu,
            graph_w: w,
            graph_h: h,
            graph_r: r,
            graph_g: g,
            graph_b: b,
        });
    }

    /// Best-effort: upload textures for tiles if CPU pixels exist but the render path did not
    /// upload them (or upload was skipped due to earlier errors).
    ///
    /// This is debug-only and is meant to support HUD thumbnail previews.
    pub fn debug_force_upload_tiles(
        &mut self,
        resources: &GpuCommonResources,
        graphs: &[GraphBuff],
    ) {
        if !self.debug_tiles_enabled {
            return;
        }

        // Collect unique graph ids (avoid repeated lookups and uploads).
        let mut gids: Vec<u16> = Vec::new();
        gids.reserve(self.debug_tiles.len());
        for t in &self.debug_tiles {
            if !gids.contains(&t.graph_id) {
                gids.push(t.graph_id);
            }
        }

        for gid in gids {
            let Some(g) = graphs.get(gid as usize) else {
                continue;
            };
            // Only try to upload if CPU-side pixels exist.
            if g.get_texture().is_none() {
                continue;
            }
            self.upload_graph_if_needed(resources, gid, g);
        }
    }

    /// Rebuild renderer draw lists from the current motion manager state.
    /// This matches the callsite in `app.rs`.
    pub fn rebuild(&mut self, resources: &GpuCommonResources, motion: &MotionManager) {
        self.wants_prev_frame = false;
        self.build(resources, motion);
    }

    /// Copy the frame last shown out of `target` (before the next one is drawn into it) when
    /// the draw list built last has a Sprt with texture id -1. The original engine copies its
    /// back buffer into that texture after every present.
    pub fn capture_prev_frame(
        &mut self,
        resources: &GpuCommonResources,
        encoder: &mut wgpu::CommandEncoder,
        target: &RenderTarget,
    ) {
        #[cfg(windows)]
        self.capture_menu_return(resources, encoder, target);
        if !self.wants_prev_frame {
            self.prev_frame = None;
            return;
        }
        let stale = self.prev_frame.as_ref().map_or(true, |f| {
            f.backing_size() != target.backing_size() || f.logical_size() != target.logical_size()
        });
        if stale {
            self.prev_frame = Some(RenderTarget::new(
                resources,
                target.logical_size(),
                target.backing_size(),
                Some("rfvp prev frame"),
            ));
        }
        target.encode_copy_to(encoder, self.prev_frame.as_ref().expect("prev frame allocated"));
    }

    fn ensure_vb_capacity(&mut self, resources: &GpuCommonResources, needed_vertices: u32) {
        if needed_vertices <= self.vb_capacity {
            return;
        }

        let mut new_cap = self.vb_capacity.max(1);
        while new_cap < needed_vertices {
            new_cap = new_cap.saturating_mul(2);
        }

        self.vb =
            VertexBuffer::new_updatable(resources, new_cap, Some("GpuPrimRenderer.vertex_buffer"));
        self.vb_capacity = new_cap;
        self.vertices
            .reserve((new_cap - self.vertices.len() as u32) as usize);
    }

    fn virtual_projection(&self) -> Mat4 {
        // Virtual space: origin at top-left, x right, y down.
        let (w, h) = (self.virtual_size.0 as f32, self.virtual_size.1 as f32);
        mat4(
            vec4(2.0 / w, 0.0, 0.0, 0.0),
            vec4(0.0, -2.0 / h, 0.0, 0.0),
            vec4(0.0, 0.0, 1.0, 0.0),
            vec4(-1.0, 1.0, 0.0, 1.0),
        )
    }

    fn build_draw_model(
        &self,
        prim: &Prim,
        parent_x: f32,
        parent_y: f32,
        draw_x: f32,
        draw_y: f32,
        off_x: f32,
        off_y: f32,
        pivot_x: f32,
        pivot_y: f32,
        v3d_x: i32,
        v3d_y: i32,
        v3d_z: i32,
    ) -> Mat4 {
        let theta = -(prim.get_angle() as f32) * std::f32::consts::TAU / 3600.0;
        let attr = prim.get_attr();
        let pos_x = parent_x + draw_x;
        let pos_y = parent_y + draw_y;
        let local_x = off_x - pivot_x;
        let local_y = off_y - pivot_y;

        if (attr & 4) != 0 {
            let (vw, vh) = (self.virtual_size.0 as f32, self.virtual_size.1 as f32);
            let center_x = vw * 0.5;
            let center_y = vh * 0.5;

            let mut fx = prim.get_factor_x() as f32;
            let mut fy = prim.get_factor_y() as f32;
            if fx.abs() < 1e-6 {
                fx = 1.0;
            }
            if fy.abs() < 1e-6 {
                fy = 1.0;
            }

            let mut depth = prim.get_z() as f32 - v3d_z as f32;
            if depth.abs() < 1e-3 {
                depth = 1.0;
            }

            let sx = fx / depth;
            let sy = fy / depth;
            let cam_shift_x = 1000.0 * (v3d_x as f32) / fx;
            let cam_shift_y = 1000.0 * (v3d_y as f32) / fy;

            Mat4::from_translation(vec3(center_x, center_y, 0.0))
                * Mat4::from_scale(vec3(sx, sy, 1.0))
                * Mat4::from_translation(vec3(pos_x - cam_shift_x, pos_y - cam_shift_y, 0.0))
                * Mat4::from_rotation_z(theta)
                * Mat4::from_translation(vec3(local_x, local_y, 0.0))
        } else {
            let sx = prim.get_factor_x() as f32 / 1000.0;
            let sy = prim.get_factor_y() as f32 / 1000.0;

            Mat4::from_translation(vec3(pos_x + pivot_x, pos_y + pivot_y, 0.0))
                * Mat4::from_scale(vec3(sx, sy, 1.0))
                * Mat4::from_rotation_z(theta)
                * Mat4::from_translation(vec3(local_x, local_y, 0.0))
        }
    }

    fn upload_graph_if_needed(
        &mut self,
        resources: &GpuCommonResources,
        graph_id: u16,
        graph: &GraphBuff,
    ) {
        let gen = graph.get_generation();

        let Some(img) = graph.get_texture().as_ref() else {
            return;
        };

        // Fast path for frequently-updated CPU RGBA graphs (movie/text buffers): update in place.
        if let Some(e) = self.graph_cache.get_mut(&graph_id) {
            if e.generation == gen {
                return;
            }

            if graph.load_kind == GraphBuffLoadKind::RawRgba {
                if Arc::get_mut(&mut e.texture).is_some_and(|tex| tex.update_rgba8(resources, img)) {
                    e.generation = gen;
                    return;
                }
            }

            // Fallback: recreate texture on format/size changes.
        }

        #[cfg(windows)]
        if !Self::use_nearest_graph_sampler(graph_id, graph) {
            if let Some(texture) = self.menu_cache.find(graph.get_texture_path(), img) {
                self.graph_cache.insert(graph_id, GraphGpuEntry { generation: gen, texture });
                return;
            }
        }
        #[cfg(windows)]
        let options_image = self.options.render(graph.get_texture_path(), img);
        #[cfg(windows)]
        let img = options_image.as_ref().unwrap_or(img);
        let tex = if Self::use_nearest_graph_sampler(graph_id, graph) {
            GpuTexture::new_nearest(resources, img, Some(&format!("graph_{}", graph_id)))
        } else {
            GpuTexture::new(resources, img, Some(&format!("graph_{}", graph_id)))
        };
        self.graph_cache.insert(
            graph_id,
            GraphGpuEntry {
                generation: gen,
                texture: Arc::new(tex),
            },
        );
    }

    fn texture_bind_group(&self, key: DrawTextureKey) -> &TextureBindGroup {
        match key {
            #[cfg(windows)]
            DrawTextureKey::Interface => self.options.tab.texture().bind_group(),
            #[cfg(windows)]
            DrawTextureKey::MenuReturn => self.menu_return_frame().bind_group(),
            DrawTextureKey::White => self.white.bind_group(),
            DrawTextureKey::Mask => self.mask_texture.as_ref().expect("mask texture uploaded").texture.bind_group(),
            DrawTextureKey::PrevFrame => self.prev_frame.as_ref().expect("prev frame captured").bind_group(),
            DrawTextureKey::Graph(id) => self
                .graph_cache
                .get(&id)
                .expect("graph texture must be uploaded before use")
                .texture
                .bind_group(),
        }
    }

    fn emit_sprite_vertices(
        &mut self,
        model: Mat4,
        dst_w: f32,
        dst_h: f32,
        uv0: Vec2,
        uv1: Vec2,
        color: Vec4,
        tex: DrawTextureKey,
        additive: bool,
    ) {
        let base = self.vertices.len() as u32;

        // Two triangles (0,1,2) (2,1,3)
        let p0 = model.transform_point3(vec3(0.0, dst_h, 0.0));
        let p1 = model.transform_point3(vec3(0.0, 0.0, 0.0));
        let p2 = model.transform_point3(vec3(dst_w, dst_h, 0.0));
        let p3 = model.transform_point3(vec3(dst_w, 0.0, 0.0));

        let v0 = PosColTexVertex {
            position: p0,
            color,
            texture_coordinate: vec2(uv0.x, uv1.y),
        };
        let v1 = PosColTexVertex {
            position: p1,
            color,
            texture_coordinate: vec2(uv0.x, uv0.y),
        };
        let v2 = PosColTexVertex {
            position: p2,
            color,
            texture_coordinate: vec2(uv1.x, uv1.y),
        };
        let v3 = PosColTexVertex {
            position: p3,
            color,
            texture_coordinate: vec2(uv1.x, uv0.y),
        };

        self.vertices.extend_from_slice(&[v0, v1, v2, v2, v1, v3]);
        self.draws.push(DrawItem {
            reading: false,
            tex,
            additive,
            vertex_range: base..base + 6,
        });
    }

    fn collect_tree(
        &mut self,
        resources: &GpuCommonResources,
        prim_manager: &PrimManager,
        color_manager: &ColorManager,
        graphs: &[GraphBuff],
        snow_motions: &[SnowMotion],
        v3d_x: i32,
        v3d_y: i32,
        v3d_z: i32,
        prim_id: i16,
        parent_x: f32,
        parent_y: f32,
        visit: &mut [u8],
        depth: usize,
    ) {
        if prim_id < 0 {
            return;
        }

        let prim_idx = prim_id as usize;
        if prim_idx >= visit.len() {
            log::error!("collect_tree: invalid prim_id {prim_id}");
            return;
        }
        if depth > 4096 {
            log::error!("collect_tree: depth overflow at prim_id {prim_id}");
            return;
        }
        if visit[prim_idx] == 1 {
            log::error!("collect_tree: cycle detected at prim_id {prim_id}");
            return;
        }
        if visit[prim_idx] == 2 {
            return;
        }
        visit[prim_idx] = 1;

        let base_prim = prim_manager.get_prim_immutable(prim_id);
        if !base_prim.get_draw_flag() {
            visit[prim_idx] = 2;
            return;
        }

        let draw_x = base_prim.get_x() as f32;
        let draw_y = base_prim.get_y() as f32;
        let draw_alpha = base_prim.get_alpha() as f32 / 255.0;

        let mut draw_id = prim_id;
        let mut sprt = base_prim.get_sprt();
        // A sprite chain that loops back on itself must not hang the frame.
        let mut sprt_steps = 0u32;
        while sprt != -1 {
            sprt_steps += 1;
            if sprt_steps > 4096 {
                log::error!("collect_tree: sprt chain loops under prim_id {prim_id}");
                visit[prim_idx] = 2;
                return;
            }
            if sprt < 0 || sprt >= 4096 {
                log::error!("collect_tree: invalid sprt id {sprt} under prim_id {prim_id}");
                visit[prim_idx] = 2;
                return;
            }

            let sref = prim_manager.get_prim_immutable(sprt);
            if !sref.get_draw_flag() {
                visit[prim_idx] = 2;
                return;
            }

            draw_id = sprt;
            sprt = sref.get_sprt();
        }

        let draw_prim = prim_manager.get_prim_immutable(draw_id);
        let draw_type = draw_prim.get_type();
        let first_child = draw_prim.get_first_child_idx();

        crate::trace::render(format_args!(
            "[prim] depth={} prim_id={} draw_id={} parent=({:.2},{:.2}) draw_xy=({:.2},{:.2}) alpha={:.3} type={:?} attr=0x{:08X}",
            depth,
            prim_id,
            draw_id,
            parent_x,
            parent_y,
            draw_x,
            draw_y,
            draw_alpha,
            draw_type,
            draw_prim.get_attr(),
        ));

        match draw_type {
            PrimType::PrimTypeGroup | PrimType::PrimTypeNone => {
                // No direct draw. Traversal handled below.
            }

            PrimType::PrimTypeSprt if draw_prim.get_texture_id() == -1 => {
                // The frame last shown, stretched over the screen (or the prim's W/H with
                // attr bit 1). The whole frame is always sampled; U/V are not used.
                let attr = draw_prim.get_attr();
                let (mut w, mut h) = (self.virtual_size.0 as f32, self.virtual_size.1 as f32);
                if (attr & 1) != 0 {
                    w = draw_prim.get_w() as f32;
                    h = draw_prim.get_h() as f32;
                }
                if w > 0.0 && h > 0.0 && draw_alpha > 0.0 {
                    let (pivot_x, pivot_y) = if (attr & 2) != 0 {
                        (draw_prim.get_opx() as f32, draw_prim.get_opy() as f32)
                    } else {
                        (0.0, 0.0)
                    };
                    let model = self.build_draw_model(
                        &draw_prim, parent_x, parent_y, draw_x, draw_y, 0.0, 0.0, pivot_x,
                        pivot_y, v3d_x, v3d_y, v3d_z,
                    );
                    self.wants_prev_frame = true;
                    self.emit_sprite_vertices(
                        model,
                        w,
                        h,
                        vec2(0.0, 0.0),
                        vec2(1.0, 1.0),
                        vec4(1.0, 1.0, 1.0, draw_alpha),
                        DrawTextureKey::PrevFrame,
                        draw_prim.get_blend(),
                    );
                }
            }

            PrimType::PrimTypeSprt => {
                let tex_id = draw_prim.get_texture_id();
                let graph_id = if tex_id >= 0 {
                    Some(tex_id as u16)
                } else if tex_id == -2 {
                    Some(crate::subsystem::resources::videoplayer::MOVIE_GRAPH_ID)
                } else {
                    None
                };

                if let Some(graph_id) = graph_id {
                    if let Some(g) = graphs.get(graph_id as usize) {
                        if MotionManager::is_font_step_button(&draw_prim, g) {
                            visit[prim_idx] = 2;
                            return;
                        }
                        self.push_debug_tile(draw_id, graph_id, DebugPrimTileKind::Sprt, Some(g));
                        self.upload_graph_if_needed(resources, graph_id, g);
                        if self.graph_cache.contains_key(&graph_id) {
                            let (tw, th) = self.graph_pixel_size(graph_id, g);
                            if tw > 0 && th > 0 {
                                let attr = draw_prim.get_attr();
                                let use_rect = (attr & 1) != 0;

                                let (mut w, mut h, mut u, mut v, mut clip_x, mut clip_y) =
                                    if use_rect {
                                        let mut w = draw_prim.get_w() as f32;
                                        let mut h = draw_prim.get_h() as f32;
                                        if w <= 0.0 {
                                            w = g.get_width() as f32;
                                        }
                                        if h <= 0.0 {
                                            h = g.get_height() as f32;
                                        }
                                        (
                                            w,
                                            h,
                                            draw_prim.get_u() as f32 - g.get_offset_x() as f32,
                                            draw_prim.get_v() as f32 - g.get_offset_y() as f32,
                                            0.0,
                                            0.0,
                                        )
                                    } else {
                                        (
                                            g.get_width() as f32,
                                            g.get_height() as f32,
                                            0.0,
                                            0.0,
                                            0.0,
                                            0.0,
                                        )
                                    };

                                if use_rect {
                                    if u < 0.0 {
                                        clip_x = -u;
                                        w += u;
                                        u = 0.0;
                                    }
                                    if v < 0.0 {
                                        clip_y = -v;
                                        h += v;
                                        v = 0.0;
                                    }
                                    w = w.min(tw as f32 - u);
                                    h = h.min(th as f32 - v);
                                }

                                if w <= 0.0 || h <= 0.0 {
                                    visit[prim_idx] = 2;
                                    return;
                                }

                                let uv0 = vec2(u / tw as f32, v / th as f32);
                                let uv1 = vec2((u + w) / tw as f32, (v + h) / th as f32);
                                // The OP texture is 1440p but the script positions sprites in 720p.
                                // Cover the movie primitive with the entire texture, without a CPU resize.
                                let (w, h, uv0, uv1) = if tex_id == -2 && (tw, th) == (2560, 1440)
                                    && (draw_prim.get_w(), draw_prim.get_h()) == (1280, 720)
                                {
                                    (1280.0, 720.0, vec2(0.0, 0.0), vec2(1.0, 1.0))
                                } else {
                                    (w, h, uv0, uv1)
                                };
                                let color = vec4(1.0, 1.0, 1.0, draw_alpha);
                                let off_x = g.get_offset_x() as f32 + clip_x;
                                let off_y = g.get_offset_y() as f32 + clip_y;
                                let (pivot_x, pivot_y) = if (attr & 2) != 0 {
                                    (draw_prim.get_opx() as f32, draw_prim.get_opy() as f32)
                                } else {
                                    (g.get_u() as f32, g.get_v() as f32)
                                };
                                let model = self.build_draw_model(
                                    &draw_prim, parent_x, parent_y, draw_x, draw_y, off_x, off_y,
                                    pivot_x, pivot_y, v3d_x, v3d_y, v3d_z,
                                );

                                self.emit_sprite_vertices(
                                    self.portrait_view.model(g.get_texture_path(), model),
                                    w,
                                    h,
                                    uv0,
                                    uv1,
                                    color,
                                    DrawTextureKey::Graph(graph_id),
                                    draw_prim.get_blend(),
                                );
                            }
                        }
                    }
                }
            }

            PrimType::PrimTypeText => {
                let slot = draw_prim.get_text_index();
                if (0..=31).contains(&slot) {
                    let graph_id = 4064u16 + slot as u16;
                    if let Some(g) = graphs.get(graph_id as usize) {
                        self.push_debug_tile(draw_id, graph_id, DebugPrimTileKind::Text, Some(g));
                        self.upload_graph_if_needed(resources, graph_id, g);
                        if self.graph_cache.contains_key(&graph_id) {
                            let (tw, th) = self.graph_pixel_size(graph_id, g);
                            if tw > 0 && th > 0 {
                                let attr = draw_prim.get_attr();
                                let use_rect = (attr & 1) != 0;
                                if let Some(region) = g.text_texture_region(
                                    tw,
                                    th,
                                    use_rect,
                                    draw_prim.get_u() as f32,
                                    draw_prim.get_v() as f32,
                                    draw_prim.get_w() as f32,
                                    draw_prim.get_h() as f32,
                                ) {
                                    let uv0 = vec2(
                                        region.tex_x / tw as f32,
                                        region.tex_y / th as f32,
                                    );
                                    let uv1 = vec2(
                                        (region.tex_x + region.tex_w) / tw as f32,
                                        (region.tex_y + region.tex_h) / th as f32,
                                    );
                                    let color = vec4(1.0, 1.0, 1.0, draw_alpha);
                                    let off_x = g.get_offset_x() as f32 + region.draw_x;
                                    let off_y = g.get_offset_y() as f32 + region.draw_y;
                                    let (pivot_x, pivot_y) = if (attr & 2) != 0 {
                                        (draw_prim.get_opx() as f32, draw_prim.get_opy() as f32)
                                    } else {
                                        (g.get_u() as f32, g.get_v() as f32)
                                    };
                                    let model = self.build_draw_model(
                                        &draw_prim,
                                        parent_x,
                                        parent_y,
                                        draw_x,
                                        draw_y,
                                        off_x,
                                        off_y,
                                        pivot_x,
                                        pivot_y,
                                        v3d_x,
                                        v3d_y,
                                        v3d_z,
                                    );

                                    self.emit_sprite_vertices(
                                        model,
                                        region.draw_w,
                                        region.draw_h,
                                        uv0,
                                        uv1,
                                        color,
                                        DrawTextureKey::Graph(graph_id),
                                        draw_prim.get_blend(),
                                    );
                                }
                            }
                        }
                    }
                }
            }

            PrimType::PrimTypeSnow => {
                let snow_id = draw_prim.get_texture_id();
                if snow_id >= 0 {
                    if let Some(sm) = snow_motions.get(snow_id as usize) {
                        if sm.enabled
                            && sm.flake_count > 0
                            && sm.texture_id >= 0
                            && sm.flake_w > 1
                            && sm.flake_h > 1
                        {
                            let a0 = sm.color_r as f32;
                            let a1 = sm.color_b_or_extra as f32;
                            let a2 = sm.color_g as f32;
                            let p0 = sm.period_min as f32;
                            let p1 = sm.time_override as f32;
                            let p2 = sm.period_max as f32;
                            let base_tex = sm.texture_id as i32;
                            let vcnt = sm.variant_count.max(1) as u32;
                            let tile_w_cfg = (sm.flake_w - 1) as f32;
                            let tile_h_cfg = (sm.flake_h - 1) as f32;
                            let count = sm.flake_count.max(0).min(1024) as usize;
                            let strip = graphs.get(base_tex as usize)
                                .and_then(|g| sakura_petals::Strip::identify(g, sm));
                            let mut pushed_debug_tile = false;
                            for j in 0..count {
                                let idx = sm.flake_ptrs[j];
                                let flake = &sm.flakes[idx];
                                let period = flake.period;
                                let alpha_u8 = if period <= p0 || p1 <= p0 {
                                    a0
                                } else if period <= p1 {
                                    a0 + (period - p0) * (a1 - a0) / (p1 - p0)
                                } else if period <= p2 && p2 > p1 {
                                    a1 + (period - p1) * (a2 - a1) / (p2 - p1)
                                } else {
                                    a2
                                };
                                let alpha = (alpha_u8.clamp(0.0, 255.0) / 255.0) * draw_alpha;
                                let color = vec4(1.0, 1.0, 1.0, alpha);
                                let vi = (flake.variant_idx % vcnt) as i32;
                                let graph_i32 = if strip.is_some() { base_tex } else { base_tex + vi };
                                if graph_i32 < 0 {
                                    continue;
                                }
                                let graph_id = graph_i32 as u16;
                                if let Some(g) = graphs.get(graph_id as usize) {
                                    if !pushed_debug_tile {
                                        self.push_debug_tile(
                                            draw_id,
                                            graph_id,
                                            DebugPrimTileKind::Snow,
                                            Some(g),
                                        );
                                        pushed_debug_tile = true;
                                    }
                                    self.upload_graph_if_needed(resources, graph_id, g);
                                    if !self.graph_cache.contains_key(&graph_id) {
                                        continue;
                                    }
                                    let (tw, th) = self.graph_pixel_size(graph_id, g);
                                    if tw == 0 || th == 0 {
                                        continue;
                                    }
                                    let scale = if flake.period > 0.0 {
                                        1000.0 / flake.period
                                    } else {
                                        1.0
                                    };
                                    let (origin, size, uv0, uv1) = if let Some(strip) = &strip {
                                        strip.tile(vi)
                                    } else {
                                        let tile_w = tile_w_cfg.min(tw as f32 - 1.0).max(0.0);
                                        let tile_h = tile_h_cfg.min(th as f32 - 1.0).max(0.0);
                                        let size = vec2(tile_w, tile_h);
                                        (size * -0.5, size, Vec2::ZERO, size / vec2(tw as f32, th as f32))
                                    };
                                    let flake_model = Mat4::from_translation(vec3(
                                        parent_x + draw_x + flake.x + origin.x * scale,
                                        parent_y + draw_y + flake.y + origin.y * scale,
                                        0.0,
                                    ));
                                    self.emit_sprite_vertices(
                                        flake_model,
                                        size.x * scale,
                                        size.y * scale,
                                        uv0,
                                        uv1,
                                        color,
                                        DrawTextureKey::Graph(graph_id),
                                        draw_prim.get_blend(),
                                    );
                                }
                            }
                        }
                    }
                }
            }

            PrimType::PrimTypeTile => {
                let w = draw_prim.get_w() as f32;
                let h = draw_prim.get_h() as f32;
                let c = color_manager.tile_color(draw_prim.get_tile());
                if w > 0.0 && h > 0.0 {
                    let color = vec4(
                        c.get_r() as f32 / 255.0,
                        c.get_g() as f32 / 255.0,
                        c.get_b() as f32 / 255.0,
                        draw_alpha * (c.get_a() as f32 / 255.0),
                    );
                    // The original engine's draw_color_tile() uses only the
                    // accumulated parent position plus the tile's X/Y and W/H.
                    // Tile primitives do not apply rotation, scale, pivot, or V3D.
                    let model = Mat4::from_translation(vec3(
                        parent_x + draw_x,
                        parent_y + draw_y,
                        0.0,
                    ));
                    self.emit_sprite_vertices(
                        model,
                        w,
                        h,
                        // The original engine draws Tile primitives as an untextured
                        // diffuse-color quad. Keep the compatibility 1x1 white texture, but
                        // sample its center at every vertex so filtering can never pull an
                        // edge/border value into the solid rectangle.
                        vec2(0.5, 0.5),
                        vec2(0.5, 0.5),
                        color,
                        DrawTextureKey::White,
                        draw_prim.get_blend(),
                    );
                }
            }

            _ => {}
        }

        let mut children: Vec<i16> = Vec::new();
        let mut child = first_child;
        let mut steps: usize = 0;
        while child != -1 {
            if steps >= 4096 {
                log::error!(
                    "collect_tree: child sibling chain too long (possible cycle) at prim_id {prim_id}"
                );
                break;
            }
            steps += 1;
            if child < 0 || child >= 4096 {
                log::error!("collect_tree: invalid child id {child} under prim_id {prim_id}");
                break;
            }
            children.push(child);
            let p = prim_manager.get_prim_immutable(child);
            child = p.get_next_sibling_idx();
        }

        let next_parent_x = parent_x + draw_x;
        let next_parent_y = parent_y + draw_y;
        for cid in children {
            self.collect_tree(
                resources,
                prim_manager,
                color_manager,
                graphs,
                snow_motions,
                v3d_x,
                v3d_y,
                v3d_z,
                cid,
                next_parent_x,
                next_parent_y,
                visit,
                depth + 1,
            );
        }

        visit[prim_idx] = 2;
    }

    /// Build geometry and draw items from the current primitive tree.
    /// Each tree traversal uses its own bounded 4096-byte stack visitation buffer.
    pub fn build(&mut self, resources: &GpuCommonResources, motion: &MotionManager) {
        self.vertices.clear();
        self.draws.clear();

        self.reload_debug_tile_cfg();
        self.debug_tiles.clear();

        let prim_manager = motion.prim_manager();
        let graphs = motion.graphs();
        // The album script loads this sheet into slot 2503 only for standing art.
        let in_gallery = graphs.get(2503).is_some_and(|graph| {
            graph.get_texture_path().rsplit('/').next().is_some_and(|name| name.eq_ignore_ascii_case("a_bus_s1"))
        });
        self.portrait_view.set_active(in_gallery);
        let snow_motions = motion.snow_motions();

        self.prune_unloaded_graph_cache(graphs);

        // 1) draw root tree (slot 0) always
        {
            let mut visit = [0u8; 4096];
            self.collect_tree(
                resources,
                prim_manager,
                &motion.color_manager,
                graphs,
                snow_motions,
                motion.get_v3d_x(),
                motion.get_v3d_y(),
                motion.get_v3d_z(),
                0, // root
                0.0,
                0.0,
                &mut visit,
                0,
            );
        }

        if uses_gpu_wipe(motion) {
            self.mask_frame = Default::default();
        } else {
            self.mask_frame.prepare(motion);
        }
        if let Some(image) = &self.mask_frame.image {
            let generation = self.mask_frame.generation;
            let updated = self.mask_texture.as_mut().map_or(false, |entry| {
                if entry.generation == generation { return true; }
                if Arc::get_mut(&mut entry.texture).is_some_and(|tex| tex.update_rgba8(resources, image)) {
                    entry.generation = generation;
                    true
                } else { false }
            });
            if !updated {
                self.mask_texture = Some(GraphGpuEntry {
                    generation,
                    // sRGB: the colors are a captured frame's (or black).
                    texture: Arc::new(GpuTexture::new(resources, image, Some("dissolve_mask"))),
                });
            }
            self.emit_sprite_vertices(Mat4::IDENTITY,
                self.virtual_size.0 as f32, self.virtual_size.1 as f32,
                vec2(0.0,0.0), vec2(1.0,1.0), vec4(1.0,1.0,1.0,1.0), DrawTextureKey::Mask, false);
        } else { self.mask_texture = None; }

        // Record the draw boundary for root=0 so the caller can insert overlays (e.g. dissolves)
        // between the main scene tree and the overlay/custom root tree.
        self.root0_draw_end = self.draws.len();

        // 2) draw optional overlay root if non-zero
        let root = prim_manager.get_custom_root_prim_id() as i16;
        if root != 0 {
            let mut visit = [0u8; 4096]; // do NOT reuse visit; allow redraw
            self.collect_tree(
                resources,
                prim_manager,
                &motion.color_manager,
                graphs,
                snow_motions,
                motion.get_v3d_x(),
                motion.get_v3d_y(),
                motion.get_v3d_z(),
                root,
                0.0,
                0.0,
                &mut visit,
                0,
            );
        }

        #[cfg(windows)]
        self.interface_layer(resources, motion);
        #[cfg(windows)]
        self.menu_return_layer(motion);

        for draw in &mut self.draws {
            if let DrawTextureKey::Graph(id @ 4064..=4095) = draw.tex {
                let slot=&motion.text_manager.items[(id-4064) as usize];
                if !draw.additive {
                    if let Some(luma)=slot.adaptive_luma() {
                        Self::partition_text(&mut self.vertices,draw,&slot.glyph_cells,luma,self.virtual_size);
                    }
                }
            }
        }
        self.ensure_vb_capacity(resources, self.vertices.len() as u32);
        self.vb.write(&resources.queue, &self.vertices);
    }

    // One batch, six vertices per cell. Interpolate the original quad so clipping,
    // scaling and transforms apply to both the ink and its backdrop sample center.
    fn partition_text(vertices:&mut Vec<PosColTexVertex>,draw:&mut DrawItem,
                      cells:&[[f32;6]],luma:f32,screen:(u32,u32)) {
        let i=draw.vertex_range.start as usize;
        let (tl,bl,tr)=(vertices[i+1],vertices[i],vertices[i+5]);
        let lo=tl.texture_coordinate;
        let hi=vec2(tr.texture_coordinate.x,bl.texture_coordinate.y);
        if cells.is_empty() || hi.x<=lo.x || hi.y<=lo.y {return;}
        let pos=|uv:Vec2| {
            let t=(uv-lo)/(hi-lo);
            tl.position+(tr.position-tl.position)*t.x+(bl.position-tl.position)*t.y
        };
        let start=vertices.len() as u32;
        for &[x,y,u,v,cx,cy] in cells {
            let a=vec2(x,y).max(lo);
            let b=vec2(u,v).min(hi);
            if a.x>=b.x || a.y>=b.y {continue;}
            let center=pos(vec2(cx,cy));
            let color=vec4(luma,center.x/screen.0 as f32,center.y/screen.1 as f32,tl.color.w);
            for uv in [vec2(a.x,b.y),a,b,b,a,vec2(b.x,a.y)] {
                vertices.push(PosColTexVertex{position:pos(uv),color,texture_coordinate:uv});
            }
        }
        if vertices.len() as u32>start {
            draw.vertex_range=start..vertices.len() as u32;
            draw.reading=true;
        }
    }

    // Split at the first text draw of each consecutive run. The sampled texture
    // cannot be the active color attachment. Preserve all prior draws with Load.
    pub fn draw_reading_tree(&mut self,res:&GpuCommonResources,enc:&mut wgpu::CommandEncoder,
        target:&RenderTarget,overlay:bool) {
        let end=self.root0_draw_end.min(self.draws.len());
        let items=if overlay { &self.draws[end..] } else { &self.draws[..end] };
        let proj=target.projection_matrix();
        let mut start=0;
        while start<items.len() {
            let reading=items[start].reading;
            let next=(start+1..items.len()).find(|&j| items[j].reading && !items[j-1].reading).unwrap_or(items.len());
            if reading {
                let (w,h)=target.backing_size();
                let dims=((w/4).max(1),(h/4).max(1));
                let key=match items[start].tex { DrawTextureKey::Graph(id)=>id, _=>0 };
                let now=std::time::Instant::now();
                if self.text_scene.as_ref().map(|(pair,_,_)|pair[0].backing_size())!=Some(dims) {
                    let make=|| RenderTarget::new(res,target.logical_size(),dims,Some("dialogue luminance"));
                    self.text_scene=Some(([make(),make()],now,0));
                }
                let (pair,last,prev)=self.text_scene.as_mut().unwrap();
                let dt=now.duration_since(*last).as_secs_f32();
                // The full-screen quad has z=0. Its unused z scale supplies the
                // temporal weight without extending the shared push constants.
                let mut matrix=proj;
                matrix.z_axis.z=if *prev!=key || dt>0.2 {1.0} else {1.0-(-dt/0.065).exp()};
                *last=now;
                *prev=key;
                pair.swap(0,1);
                let mut pass=pair[0].begin_srgb_render_pass(enc,Some("sample dialogue backdrop"));
                res.pipelines.sprite.composite(&mut pass,target.vertex_source(),target.bind_group(),
                    matrix,false,Some(pair[1].bind_group()),true);
            }
            let mut pass=target.resume_text_pass(enc,Some("reading tree"));
            for item in &items[start..next] {
                let scene=if item.reading { self.text_scene.as_ref().map(|t|t.0[0].bind_group()) } else { None };
                res.pipelines.sprite.composite(&mut pass,self.vb.vertex_source_slice(item.vertex_range.clone()),
                    self.texture_bind_group(item.tex),proj,item.additive,scene,false);
            }
            start=next;
        }
    }

    fn draw_items_with_proj<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        sprite_pipeline: &'a SpritePipeline,
        proj: Mat4,
        items: &'a [DrawItem],
    ) {
        for item in items {
            let src = self.vb.vertex_source_slice(item.vertex_range.clone());
            sprite_pipeline.draw_blended(
                render_pass,
                src,
                self.texture_bind_group(item.tex),
                proj,
                item.additive,
            );
        }
    }

    fn draw_with_proj<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        sprite_pipeline: &'a SpritePipeline,
        proj: Mat4,
    ) {
        self.draw_items_with_proj(render_pass, sprite_pipeline, proj, &self.draws);
    }

    pub fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        sprite_pipeline: &'a SpritePipeline,
    ) {
        let proj = self.virtual_projection();
        self.draw_with_proj(render_pass, sprite_pipeline, proj);
    }

    /// Draw using an externally provided projection matrix (used by app.rs).
    pub fn draw_virtual<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        sprite_pipeline: &'a SpritePipeline,
        projection_matrix: Mat4,
    ) {
        self.draw_with_proj(render_pass, sprite_pipeline, projection_matrix);
    }

    /// Draw only the root=0 prim tree portion.
    ///
    /// This lets the caller insert full-screen overlays (e.g. dissolves) between the scene tree
    /// and the overlay/custom root tree while preserving original engine draw order.
    pub fn draw_virtual_root0<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        sprite_pipeline: &'a SpritePipeline,
        projection_matrix: Mat4,
    ) {
        let end = self.root0_draw_end.min(self.draws.len());
        self.draw_items_with_proj(
            render_pass,
            sprite_pipeline,
            projection_matrix,
            &self.draws[..end],
        );
    }

    /// Draw only the overlay/custom root prim tree portion.
    pub fn draw_virtual_overlay<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        sprite_pipeline: &'a SpritePipeline,
        projection_matrix: Mat4,
    ) {
        let end = self.root0_draw_end.min(self.draws.len());
        if end >= self.draws.len() {
            return;
        }
        self.draw_items_with_proj(
            render_pass,
            sprite_pipeline,
            projection_matrix,
            &self.draws[end..],
        );
    }
}

// Render a white stroke over two fields, then measure the immediate shadow.
#[cfg(all(test,windows))]
fn offscreen_resources(dims:(u32,u32)) -> Arc<GpuCommonResources> {
    use crate::rfvp_render::{BindGroupLayouts,Pipelines};
    use futures::executor::block_on;
    let instance=wgpu::Instance::default();
    let adapter=block_on(instance.request_adapter(&Default::default())).unwrap();
    println!("adapter {:?}",adapter.get_info().name);
    let mut limits=wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    limits.max_push_constant_size=80;
    let (device,q)=block_on(adapter.request_device(&wgpu::DeviceDescriptor{
        label:None,required_features:wgpu::Features::PUSH_CONSTANTS,required_limits:limits
    },None)).unwrap();
    let queue=Arc::new(q);
    let bind_group_layouts=BindGroupLayouts::new(&device);
    let pipelines=Pipelines::new(&device,&queue,&bind_group_layouts,RenderTarget::FORMAT);
    Arc::new(GpuCommonResources{device,queue,bind_group_layouts,pipelines,
        render_buffer_size:std::sync::RwLock::new(dims)})
}

#[cfg(all(test,windows))]
#[test]
fn adaptive_gpu() {
    let dims=(96,32);
    let res=offscreen_resources(dims);
    let target=RenderTarget::new(&res,dims,dims,None);
    let mut renderer=GpuPrimRenderer::new(res.clone(),dims);
    let mut img=image::RgbaImage::new(96,32);
    for (x,_,p) in img.enumerate_pixels_mut() {
        if (20..24).contains(&(x%48)) || (40..44).contains(&x) || (52..56).contains(&x) { *p=image::Rgba([255;4]); }
    }
    renderer.graph_cache.insert(4064,GraphGpuEntry{generation:0,texture:Arc::new(GpuTexture::new(&res,&DynamicImage::ImageRgba8(img),None))});
    for (x,w,col,tex) in [
        (0.,48.,vec4(0.05,0.05,0.05,1.),DrawTextureKey::White),
        (48.,48.,Vec4::ONE,DrawTextureKey::White),
        (0.,96.,Vec4::ONE,DrawTextureKey::Graph(4064))] {
        renderer.emit_sprite_vertices(Mat4::from_translation(vec3(x,0.,0.)),w,32.,Vec2::ZERO,Vec2::ONE,col,tex,false);
    }
    GpuPrimRenderer::partition_text(&mut renderer.vertices,&mut renderer.draws[2],
        &[[0.,0.,0.33,1.,0.23,0.5],[0.33,0.,0.66,1.,0.5,0.5],[0.66,0.,1.,1.,0.73,0.5]],1.,dims);
    assert_eq!(renderer.draws[2].vertex_range.len(),18);
    renderer.root0_draw_end=3;
    renderer.vb.write(&res.queue,&renderer.vertices);
    let mut enc=res.device.create_command_encoder(&Default::default());
    renderer.draw_reading_tree(&res,&mut enc,&target,false);
    let read=target.encode_readback_rgba8(&res.device,&mut enc);
    res.queue.submit(Some(enc.finish()));
    let image=read.map_to_rgba8(&res.device);
    let at=|x:usize|image[4*(96*16+x)];
    println!("dark: {} {} {} bright: {} {} {}",at(12),at(19),at(21),at(60),at(67),at(69));
    assert!(at(21)>250 && at(69)>250 && at(60)>250);
    println!("edge {} {} {} {}",at(65),at(66),at(67),at(68));
    assert!(at(19)<at(12) && at(19)>at(12)*3/4 && at(67)<165);
    assert!(at(65)>at(66) && at(66)>at(67));
    // The middle glyph straddles the background boundary. Its two strokes
    // must attenuate linear light equally even though the backgrounds differ.
    let linear=|v:u8| ((v as f32/255.0+0.055)/1.055).powf(2.4);
    let left=linear(at(39))/linear(at(12));
    let right=linear(at(51))/linear(at(60));
    println!("split glyph transmission: {} {}",left,right);
    assert!((left-right).abs()<0.035);
}

#[cfg(all(test,windows))]
#[test]
#[ignore = "requires the two optional OP files next to the test binary"]
fn sakura_hd_movie_layer() {
    use crate::subsystem::resources::videoplayer::*;
    use crate::subsystem::resources::vfs::Vfs;
    let scene = (1280,720);
    let size = (2560,1440);
    let res = offscreen_resources(size);
    let target = RenderTarget::new(&res,scene,size,None);
    let mut renderer = GpuPrimRenderer::new(res.clone(),scene);
    let mut motion = MotionManager::new();
    let mut player = VideoPlayerManager::new();
    player.set_scene_size(scene);
    let vfs = Vfs::default();
    for n in [1,2] {
        let name = format!("movie/0{n}.wmv");
        player.start(MovieRequest {name:&name, mode:MovieMode::LayerNoAudio,screen_w:scene.0,screen_h:scene.1,vfs:&vfs,audio:None}, &mut motion).unwrap();
        assert!(player.is_playing());
        // Make all four corners distinguishable before the GPU upload.
        let mut image = image::RgbaImage::new(size.0,size.1);
        for (x,y,px) in image.enumerate_pixels_mut() {
            *px=image::Rgba([if x<1280 {255}else{0},if y<720 {255}else{0},0,255]);
        }
        motion.load_texture_from_buff(MOVIE_GRAPH_ID,image.into_raw(),size.0,size.1).unwrap();
        renderer.build(&res,&motion);
        assert!(renderer.root0_draw_end>0);
        let mut enc=res.device.create_command_encoder(&Default::default());
        renderer.draw_reading_tree(&res,&mut enc,&target,false);
        let read=target.encode_readback_rgba8(&res.device,&mut enc);
        res.queue.submit(Some(enc.finish()));
        let pixels=read.map_to_rgba8(&res.device);
        for y in [30usize,1410] {
            for x in [30usize,2530] {
                let offset=4*(2560*y+x);
                assert_eq!(pixels[offset]>127,x<1280);
                assert_eq!(pixels[offset+1]>127,y<720);
            }
        }
        player.tick(&mut motion).unwrap();
        let graph=&motion.graphs()[MOVIE_GRAPH_ID as usize];
        assert_eq!(graph.image_dimensions(),Some(size));
        player.stop(&mut motion);
        assert!(!player.is_loaded() && !player.is_playing());
    }
}
