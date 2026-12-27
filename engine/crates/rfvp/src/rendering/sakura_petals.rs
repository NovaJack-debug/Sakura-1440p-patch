//! The title's SetSnow variants are cells of one trimmed NVSG strip.
//! Other effects can still address independent graphs.
use super::*;

pub(super) struct Strip {
    size: Vec2,
    offset: Vec2,
}

impl Strip {
    pub(super) fn identify(g: &GraphBuff, motion: &SnowMotion) -> Option<Self> {
        let name = g.get_texture_path().rsplit(['/', '\\']).next()?;
        let expected = match motion.variant_count {
            10 if name.eq_ignore_ascii_case("snow911") => ((231, 19), (4, 3)),
            5 if name.eq_ignore_ascii_case("particle500")
                || name.eq_ignore_ascii_case("particle501") =>
            {
                ((110, 18), (6, 3))
            }
            _ => return None,
        };
        let dimensions = g.image_dimensions()?;
        let offset = (g.get_offset_x(), g.get_offset_y());
        if (motion.flake_w, motion.flake_h) != (24, 24) || (dimensions, offset) != expected {
            return None;
        }
        Some(Self {
            size: vec2(dimensions.0 as f32, dimensions.1 as f32),
            offset: vec2(offset.0 as f32, offset.1 as f32),
        })
    }

    // Clip in the untrimmed 24x24 coordinate system, keeping the original
    // center of rotation. Sample only texel centers inside this variant.
    pub(super) fn tile(&self, variant: i32) -> (Vec2, Vec2, Vec2, Vec2) {
        let start = vec2(24. * variant as f32, 0.) - self.offset;
        let lo = start.max(Vec2::ZERO);
        let hi = (start + Vec2::splat(24.)).min(self.size);
        (
            lo - start - Vec2::splat(12.),
            hi - lo,
            (lo + Vec2::splat(0.5)) / self.size,
            (hi - Vec2::splat(0.5)) / self.size,
        )
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::script::{Variant, VmSyscall};
    use crate::subsystem::{resources::window::Window, world::GameData};

    fn start_title(game: &mut GameData, full: bool) {
        game.set_window(Window::new((2560, 1600), 1.0));
        let rows = if full {
            [
                [
                    0, 0, 0, 1592, 24, 24, 10, 300, 3000, 110, 25, -20, -40, 10, 0, 150, 350, 255,
                ],
                [
                    1, 0, 0, 1593, 24, 24, 10, 400, 3000, 150, 15, -10, -20, 10, 0, 150, 450, 255,
                ],
            ]
        } else {
            [
                [
                    0, 0, 0, 1592, 24, 24, 5, 1500, 4000, 60, -45, -25, -35, 5, 0, 0, 1600, 220,
                ],
                [
                    1, 0, 0, 1593, 24, 24, 5, 2000, 6000, 1024, -40, -25, -30, 2, 0, 180, 2100, 255,
                ],
            ]
        };
        for row in rows {
            let args = [row[3], row[0], 0, 0].map(Variant::Int);
            game.do_syscall("PrimSetSnow", args.to_vec()).unwrap();
            game.do_syscall("Snow", row.map(Variant::Int).to_vec())
                .unwrap();
            game.do_syscall("SnowStart", vec![Variant::Int(row[0]), Variant::Int(0)])
                .unwrap();
        }
    }

    #[test]
    fn title_script_binds_both_layers_and_keeps_signed_velocity() {
        let mut game = GameData::default();
        for full in [false, true, false] {
            start_title(&mut game, full);
            let manager = &mut game.motion_manager;
            for i in 0..2 {
                let primitive = manager.prim_manager().get_prim_immutable(1592 + i as i16);
                assert_eq!(primitive.get_texture_id(), i as i16);
                let motion = &manager.snow_motions()[i];
                assert!(motion.enabled);
                assert_eq!(
                    (motion.game_w_override, motion.game_h_override),
                    (1280, 720)
                );
                assert_eq!(
                    motion.flake_count,
                    if full { [110, 150] } else { [60, 1024] }[i]
                );
                assert_eq!(
                    motion.base_y_per_period,
                    if full { [25, 15] } else { [-45, -40] }[i]
                );
            }
            for _ in 0..120 {
                manager.update_snow_motions(16, 1920, 1080);
            }
            for motion in &manager.snow_motions()[..2] {
                assert!(motion.flakes[..motion.flake_count as usize]
                    .iter()
                    .all(|f| f.x.is_finite() && f.y.is_finite() && f.period > 0.));
            }
        }
    }

    #[test]
    fn depth_changes_around_the_logical_center() {
        let mut m = SnowMotion::new();
        m.set_snow(
            0, 0, 1592, 24, 24, 10, 300, 3000, 1, 25, -20, -40, 0, 0, 150, 350, 255, 1280, 720,
        );
        m.enabled = true;
        let f = &mut m.flakes[0];
        f.period = 1000.;
        f.x = 640.;
        f.y = 360.;
        m.update_snow(100, 1280, 720);
        let f = m.flakes[0];
        assert_eq!(f.period, 996.);
        assert!((f.y - (360. + 2500. / 996.)).abs() < 0.001);
    }

    #[test]
    fn trimmed_cells_keep_centers_and_do_not_bleed() {
        let strip = Strip {
            size: vec2(231., 19.),
            offset: vec2(4., 3.),
        };
        let (left, first, _, _) = strip.tile(0);
        assert_eq!((left, first), (vec2(-8., -9.), vec2(20., 19.)));
        let (right, last, _, _) = strip.tile(9);
        assert_eq!((right, last), (vec2(-12., -9.), vec2(19., 19.)));
        for index in 1..10 {
            assert!(strip.tile(index - 1).3.x < strip.tile(index).2.x);
        }
    }

    #[test]
    #[ignore = "requires local title strips and GPU"]
    fn title_petals() {
        let root =
            std::path::PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap()).join("0");
        let dims = (1280, 720);
        let gpu = offscreen_resources(dims);
        let mut prim = PrimManager::new();
        prim.prim_init_with_type(1, PrimType::PrimTypeSnow);
        prim.get_prim(1).set_alpha(255);
        prim.get_prim(1).set_texture_id(0);
        for (names, counts, variants) in [
            (["snow911", "snow911"], [110, 150], 10),
            (["particle500", "particle501"], [60, 1024], 5),
        ] {
            let mut renderer = GpuPrimRenderer::new(gpu.clone(), dims);
            let mut graphs: Vec<_> = (0..1604).map(|_| GraphBuff::new()).collect();
            for (layer, name) in names.iter().enumerate() {
                graphs[1592 + layer]
                    .load_texture(
                        &format!("graph/{name}"),
                        std::fs::read(root.join(format!("{name}.art"))).unwrap(),
                    )
                    .unwrap();
            }
            for (layer, count) in counts.into_iter().enumerate() {
                let mut motion = SnowMotion::new();
                motion.enabled = true;
                motion.texture_id = 1592 + layer as i32;
                motion.flake_count = count;
                motion.flake_w = 24;
                motion.flake_h = 24;
                motion.variant_count = variants;
                motion.color_r = 255;
                for j in 0..count as usize {
                    motion.flake_ptrs[j] = j;
                    motion.flakes[j].variant_idx = j as u32 % variants as u32;
                    motion.flakes[j].period = 1000.;
                }
                let graph = motion.texture_id as u16;
                let before = renderer.draws.len();
                renderer.collect_tree(
                    &gpu,
                    &prim,
                    &ColorManager::new(),
                    &graphs,
                    &[motion],
                    0,
                    0,
                    0,
                    1,
                    0.,
                    0.,
                    &mut [0; 4096],
                    0,
                );
                let items = &renderer.draws[before..];
                assert_eq!(items.len(), count as usize);
                assert!(items
                    .iter()
                    .all(|d| matches!(d.tex,DrawTextureKey::Graph(id) if id==graph)));
                for pair in items[..variants as usize].windows(2) {
                    let uv = |d: &DrawItem| {
                        renderer.vertices[d.vertex_range.start as usize]
                            .texture_coordinate
                            .x
                    };
                    assert!(uv(&pair[0]) < uv(&pair[1]));
                }
            }
            println!("{names:?} generated {} quads", renderer.draws.len());
            assert_eq!(renderer.draws.len(), (counts[0] + counts[1]) as usize);
        }
    }
}
