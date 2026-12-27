//! Pre-render the costly, frequently reloaded menu sheets away from the
//! render loop. The VM can recycle a graph slot without losing the HD copy.
use super::{checksum, GameData, NvsgTexture, Options};
use crate::rfvp_render::{GpuCommonResources, GpuTexture};
use image::DynamicImage;
use std::{
    io::Read,
    sync::{Arc, OnceLock},
};

// Only the known menu sheets and the first thumbnail grid are kept.
// Never cache full CGs, scene backgrounds or arbitrary filenames.
const SHEETS: [&str; 17] = [
    "title_logo1",
    "a_top_s1",
    "a_top_p1",
    "a_top_p2",
    "a_mas_p1",
    "opt_sheet3",
    "opt_m_pts1",
    "opt_m_pts2",
    "opt_o_pts1",
    "opt_o_pts2",
    "opt_s_pts1",
    "opt_s_pts2",
    "opt_v_pts1",
    "opt_v_pts2",
    "a_cg_cp1",
    "a_bu_cp1",
    "bl_char",
];

struct Ready {
    size: (u32, u32),
    crc: u32,
    texture: Arc<GpuTexture>,
}

pub(in crate::rendering::gpu_prim) struct MenuCache {
    resources: Arc<GpuCommonResources>,
    sheets: Arc<[OnceLock<Ready>; SHEETS.len()]>,
}

impl MenuCache {
    pub(in crate::rendering::gpu_prim) fn new(resources: Arc<GpuCommonResources>) -> Self {
        Self {
            resources,
            sheets: Default::default(),
        }
    }

    pub(in crate::rendering::gpu_prim) fn prepare(&mut self, game: &GameData, options: &Options) {
        // Replace the whole generation on a font/style change. A worker
        // finishing late can never install an old caption into a new atlas.
        self.sheets = Default::default();
        let Some(lang) = options.lang else { return };
        let streams: Vec<_> = SHEETS
            .iter()
            .enumerate()
            .filter_map(|(i, name)| {
                let stream = game.vfs.open_stream(&format!("graph/{name}")).ok()?;
                Some((i, stream))
            })
            .collect();
        if streams.is_empty() {
            return;
        }
        let gallery = options.gallery.clone();
        let font = options.font.clone();
        let fixed = options.fixed.clone();
        let applied = options.applied;
        let resources = self.resources.clone();
        let destination = Arc::downgrade(&self.sheets);
        let result = std::thread::Builder::new()
            .name("Sakura menu artwork".into())
            .spawn(move || {
                let mut opts = Options {
                    gallery,
                    font,
                    fixed,
                    applied,
                    lang: Some(lang),
                    ..Default::default()
                };
                for (i, mut stream) in streams {
                    if destination.strong_count() == 0 {
                        break;
                    }
                    let name = SHEETS[i];
                    let mut bytes = Vec::new();
                    if stream.read_to_end(&mut bytes).is_err() {
                        continue;
                    }
                    let mut nvsg = NvsgTexture::new(name);
                    if nvsg.read_texture(&bytes, |_| true).is_err() {
                        continue;
                    }
                    let Ok(image) = nvsg.get_texture(0) else {
                        continue;
                    };
                    let Some(src) = image.as_rgba8() else {
                        continue;
                    };
                    if name == "opt_sheet3" {
                        opts.background = Some(src.clone());
                    }
                    let Some(hd) = opts.render(name, &image) else {
                        continue;
                    };
                    let Some(sheets) = destination.upgrade() else {
                        break;
                    };
                    let texture = GpuTexture::new(&resources, &hd, Some(name));
                    let _ = sheets[i].set(Ready {
                        size: src.dimensions(),
                        crc: checksum(src),
                        texture: Arc::new(texture),
                    });
                }
            });
        if let Err(error) = result {
            log::warn!("Menu preloading unavailable: {error}");
        }
    }

    pub(in crate::rendering::gpu_prim) fn find(
        &self,
        path: &str,
        image: &DynamicImage,
    ) -> Option<Arc<GpuTexture>> {
        let name = path.rsplit(['/', '\\']).next()?;
        let i = SHEETS
            .iter()
            .position(|key| name.eq_ignore_ascii_case(key))?;
        let ready = self.sheets[i].get()?;
        let src = image.as_rgba8()?;
        (src.dimensions() == ready.size && checksum(src) == ready.crc)
            .then(|| ready.texture.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::GpuPrimRenderer;
    use super::*;
    use std::{
        path::PathBuf,
        time::{Duration, Instant},
    };

    #[test]
    #[ignore = "requires local menu fixtures and GPU"]
    fn menu_cache_reuses_only_matching_uploads() {
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let res = super::super::super::offscreen_resources((2560, 1440));
        for dir in [0, 2, 4] {
            let mut game = GameData::default();
            let folder = root.join(dir.to_string());
            for name in SHEETS.into_iter().chain(["title_bg1_a"]) {
                let ext = if name.starts_with("opt_") {
                    "nvsg"
                } else {
                    "art"
                };
                let data = std::fs::read(folder.join(format!("{name}.{ext}"))).unwrap();
                game.vfs.add_loose_file(&format!("graph/{name}"), data);
            }
            let mut renderer = GpuPrimRenderer::new(res.clone(), (1280, 720));
            let started = Instant::now();
            renderer.sync_options_font(&game);
            while !renderer.menu_cache.sheets.iter().all(|s| s.get().is_some()) {
                assert!(
                    started.elapsed() < Duration::from_secs(20),
                    "missing {dir} {:?}",
                    SHEETS
                        .iter()
                        .zip(renderer.menu_cache.sheets.iter())
                        .filter(|(_, s)| s.get().is_none())
                        .map(|(k, _)| k)
                        .collect::<Vec<_>>()
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            println!("profile {dir} preload {:?}", started.elapsed());
            let mut cold = Duration::ZERO;
            let mut hit = Duration::ZERO;
            for (i, name) in SHEETS.iter().enumerate() {
                let path = format!("graph/{name}");
                let data = game.vfs.read_file(&path).unwrap();
                game.motion_manager.load_graph(12, &path, data).unwrap();
                let graph = &game.motion_manager.graphs()[12];
                let src = graph.get_texture().as_ref().unwrap();
                if dir == 0 {
                    let t = Instant::now();
                    let img = renderer.options.render(&path, src).unwrap();
                    cold += t.elapsed();
                    assert_eq!(
                        img.width(),
                        renderer.menu_cache.sheets[i]
                            .get()
                            .unwrap()
                            .texture
                            .size()
                            .0
                    );
                }
                let t = Instant::now();
                renderer.upload_graph_if_needed(&res, 12, graph);
                hit += t.elapsed();
                assert!(
                    Arc::ptr_eq(
                        &renderer.graph_cache[&12].texture,
                        &renderer.menu_cache.sheets[i].get().unwrap().texture
                    ),
                    "{name}"
                );
                renderer.remove_graph_cache(12);
                let mut changed = src.clone().into_rgba8();
                changed[(0, 0)][0] ^= 1;
                assert!(renderer
                    .menu_cache
                    .find(&path, &DynamicImage::ImageRgba8(changed))
                    .is_none());
            }
            let bytes: u64 = renderer
                .menu_cache
                .sheets
                .iter()
                .map(|s| {
                    let (w, h) = s.get().unwrap().texture.size();
                    w as u64 * h as u64 * 4
                })
                .sum();
            assert!(bytes <= 190 * 1024 * 1024);
            println!(
                "profile {dir}: {} MiB, cached uploads {hit:?}",
                bytes / 1024 / 1024
            );
            if dir == 0 {
                println!("uncached CPU {cold:?}");
            }
            let old = Arc::downgrade(&renderer.menu_cache.sheets);
            renderer.options.tab.settings.percent = 120;
            renderer.sync_options_font(&game);
            assert!(old.upgrade().is_none());
        }
    }
}
