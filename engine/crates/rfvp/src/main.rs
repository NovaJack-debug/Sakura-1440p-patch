#![cfg_attr(all(windows, feature = "gpu-render"), windows_subsystem = "windows")]

extern crate alloc;

#[cfg(feature = "no_std")]
fn main() {
    eprintln!("rfvp `no_std` is a library-only core surface; link the rfvp library from a platform SDK host.");
}

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod app;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod audio_player;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod boot;
#[cfg(all(windows, not(feature = "no_std"), feature = "gpu-render", not(feature = "old_school")))]
mod sakura_patch;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod config;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod debug_ui;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod exit_confirm_ui;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod font;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod legacy_save_load_ui;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod host_api;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod rendering;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod rfvp_audio;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod rfvp_render;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod script;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod subsystem;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod text_codec;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod perf;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod trace;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod utils;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod vm_runner;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod vm_worker;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
mod window;

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
pub(crate) mod platform_random;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
pub(crate) mod platform_time;

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
use script::parser::Nls;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
use subsystem::{anzu_scene::AnzuScene, resources::thread_manager::ThreadManager};

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
use crate::app::App;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
use crate::utils::file::set_base_path;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
use anyhow::Result;
#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
use boot::{app_config, load_script};

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
use clap::Parser;

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
fn parse_cli_nls(value: &str) -> core::result::Result<Nls, String> {
    value.parse().map_err(|e: anyhow::Error| e.to_string())
}

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
#[derive(Debug, Parser)]
#[cfg_attr(all(windows, not(feature = "old_school")), command(name = "Sakura1440", version = sakura_patch::VERSION, about))]
#[cfg_attr(not(all(windows, not(feature = "old_school"))), command(name = "rfvp", version, about))]
struct CliArgs {
    /// Validate this Sakura installation and exit before opening the game.
    #[cfg(all(windows, not(feature = "old_school")))]
    #[arg(long)]
    check: bool,
    /// Original command supplied by Steam via %command%. Never execute it.
    #[arg(long, hide = true)]
    steam_launch: Option<std::path::PathBuf>,
    /// Set the game project directory before loading the script.
    #[arg(long, value_name = "PATH")]
    project_dir: Option<String>,

    /// Select script text encoding. Valid values: sjis, gbk, utf8.
    #[arg(long, default_value = "sjis", value_parser = parse_cli_nls)]
    nls: Nls,

    /// Scan system-wide CJK fallback fonts.
    #[arg(long)]
    system_font: bool,

    /// Rasterize text at the platform HiDPI scale. Set to false to use a 1.0 text backing scale.
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    text_hidpi: bool,
}

/// The allocator of the desktop app (this binary compiles its own copy of the modules, so it
/// declares it like lib.rs does for the mobile libraries): see `ALLOCATOR` in lib.rs.
#[cfg(all(feature = "mimalloc", not(feature = "no_std"), not(target_arch = "wasm32"), not(target_os = "uefi")))]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

// use dhat;

// #[global_allocator]
// static ALLOC: dhat::Alloc = dhat::Alloc;

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
fn main() -> Result<()> {
    let args = CliArgs::parse();
    let result = run_desktop(&args);
    #[cfg(all(windows, not(feature = "old_school")))]
    if let Err(error) = &result {
        sakura_patch::startup::note(&format!("failed {error:#}"));
        if !args.check {
            sakura_patch::show_startup_error(error);
        }
    }
    result
}

#[cfg(all(not(feature = "no_std"), feature = "gpu-render"))]
fn run_desktop(args: &CliArgs) -> Result<()> {
    // let _profiler = dhat::Profiler::new_heap();
    // env_logger::init();

    if let Some(project_dir) = args.project_dir.as_deref() {
        set_base_path(project_dir);
    }
    let nls = args.nls;
    #[cfg(all(windows, not(feature = "old_school")))]
    let patch = sakura_patch::SakuraPatch::detect(args.project_dir.as_deref())?;
    #[cfg(all(windows, not(feature = "old_school")))]
    let (parser, patch) = match patch {
        Some(patch) => {
            let parser = patch.load_script()?;
            let resources = patch.resources(args.steam_launch.as_deref(), args.check)?;
            if args.check {
                sakura_patch::startup::note("check ok");
                return Ok(());
            }
            (parser, Some((patch, resources)))
        }
        None if args.check => anyhow::bail!(
            "E100 请使用 Sakura1440-CN、Sakura1440-JP 或 Sakura1440-Steam 启动检查。"
        ),
        None => (load_script(nls)?, None),
    };
    #[cfg(not(all(windows, not(feature = "old_school"))))]
    let parser = load_script(nls)?;
    let title = parser.get_title();
    let size = parser.get_screen_size();
    let script_engine = ThreadManager::new();

    let app = App::app_with_config(app_config(&title, size))
        .with_scene::<AnzuScene>()
        .with_script_engine(script_engine)
        .with_window_title(&title)
        .with_window_size(size)
        .with_parser(parser)
        .with_text_hidpi_enabled(args.text_hidpi);
    #[cfg(all(windows, not(feature = "old_school")))]
    if let Some((patch, resources)) = patch {
        let app = patch.configure(app.with_system_font(true), resources)?.build()?;
        sakura_patch::startup::note("launch ok");
        (*app).run();
        return Ok(());
    }
    app.with_vfs(nls)?.with_system_font(args.system_font).run();

    // handle.shutdown();

    Ok(())
}

#[cfg(all(
    not(feature = "no_std"),
    not(feature = "gpu-render"),
    feature = "rfvp-os"
))]
fn main() -> anyhow::Result<()> {
    rfvp::rfvp_os_host::run_from_args()
}

#[cfg(all(
    not(feature = "no_std"),
    not(feature = "gpu-render"),
    not(feature = "rfvp-os"),
    feature = "soft-render-desktop"
))]
fn main() -> anyhow::Result<()> {
    rfvp::soft_host::run_from_args()
}

#[cfg(all(
    not(feature = "no_std"),
    not(feature = "gpu-render"),
    not(feature = "rfvp-os"),
    feature = "soft-render-core",
    not(feature = "soft-render-desktop")
))]
fn main() -> anyhow::Result<()> {
    let renderer =
        rfvp::soft_render::create_soft_renderer(320, 240, rfvp::soft_render::PixelFormat::Rgba8)?;
    let fb = renderer.framebuffer();
    println!(
        "rfvp soft-render-core initialized: {}x{} stride={} format={:?} bytes={}",
        fb.width(),
        fb.height(),
        fb.stride(),
        fb.format(),
        fb.pixels().len()
    );
    println!("No platform presentation loop is wired for soft-render-core. Use soft-render/soft-render-desktop or rfvp-os.");
    Ok(())
}

#[cfg(all(
    not(feature = "no_std"),
    not(feature = "gpu-render"),
    not(feature = "soft-render"),
    not(feature = "soft-render-core"),
    feature = "no-audio"
))]
fn main() -> anyhow::Result<()> {
    println!("rfvp no-audio feature check path initialized; enable gpu-render, soft-render-desktop, or rfvp-os to run an engine host.");
    Ok(())
}

#[cfg(all(
    not(feature = "no_std"),
    not(feature = "gpu-render"),
    not(feature = "soft-render"),
    not(feature = "soft-render-core"),
    not(feature = "no-audio")
))]
compile_error!("rfvp binary requires `gpu-render`, `soft-render`, `soft-render-core`, or `no-audio` for feature-check builds.");

// test
#[cfg(all(test, feature = "gpu-render", feature = "audio"))]
mod tests {
    use super::*;
    use crate::subsystem::world::GameData;
    use std::{thread::sleep, time::Duration};

    #[test]
    fn test_audio_system() {
        std::env::set_var("FVP_TEST", "1");
        let mut world = GameData::default();
        let vfs = crate::utils::file::desktop_vfs(Nls::ShiftJIS).unwrap();
        let buff = vfs.read_file("bgm/001").unwrap();
        // is oggs?
        assert!(
            &buff[0..4] == [0x4fu8, 0x67u8, 0x67u8, 0x53u8].as_slice(),
            "BGM file is not OGG format"
        );
        crate::trace::vm(format_args!("BGM data size: {}", buff.len()));
        world.bgm_player_mut().load(0, buff).unwrap();
        let mut fade_in = crate::rfvp_audio::Tween {
            duration: Duration::from_secs(0),
            ..Default::default()
        };
        fade_in.duration = Duration::from_secs(0);
        world
            .bgm_player_mut()
            .play(0, true, 1.0, 0.5, fade_in, &vfs)
            .unwrap();
        sleep(Duration::from_secs(20));
    }

    #[test]
    fn test_audio_system_mix() {
        std::env::set_var("FVP_TEST", "1");
        let mut world = GameData::default();
        let vfs = crate::utils::file::desktop_vfs(Nls::ShiftJIS).unwrap();
        let buff = vfs.read_file("bgm/001").unwrap();
        let buff2 = vfs.read_file("bgm/002").unwrap();
        // is oggs?
        assert!(
            &buff[0..4] == [0x4fu8, 0x67u8, 0x67u8, 0x53u8].as_slice(),
            "BGM file is not OGG format"
        );
        assert!(
            &buff2[0..4] == [0x4fu8, 0x67u8, 0x67u8, 0x53u8].as_slice(),
            "BGM file is not OGG format"
        );
        crate::trace::vm(format_args!("BGM data size: {}", buff.len()));
        world.bgm_player_mut().load(0, buff).unwrap();
        let mut fade_in = crate::rfvp_audio::Tween {
            duration: Duration::from_secs(0),
            ..Default::default()
        };
        world.bgm_player_mut().load(1, buff2).unwrap();
        fade_in.duration = Duration::from_secs(0);
        world
            .bgm_player_mut()
            .play(0, true, 1.0, 0.5, fade_in, &vfs)
            .unwrap();
        world
            .bgm_player_mut()
            .play(1, true, 1.0, 0.5, fade_in, &vfs)
            .unwrap();
        sleep(Duration::from_secs(20));
    }
}
