//! Sakura 1440p launcher. Original files are read in place and each edition owns its saves.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};
use flate2::{bufread::ZlibDecoder, Crc};

use crate::app::AppBuilder;
use crate::host_api::std_fs::StdDir;
use crate::script::parser::{
    sakura::{self, Layout},
    Nls, Parser, Syscall,
};
use crate::subsystem::resources::vfs::Vfs;
use crate::utils::file::{set_base_path, set_hcb_root_path};

pub(crate) const VERSION: &str = include_str!("../SAKURA_VERSION").trim_ascii();

#[path = "sakura_cloud.rs"]
mod cloud;
#[path = "sakura_compat.rs"]
mod compat;
#[path = "sakura_jump_delta.rs"]
mod jump_delta;
#[path = "sakura_op_pack.rs"]
mod op_pack;
#[path = "sakura_startup.rs"]
pub(crate) mod startup;

const ORIGINAL_CODE_END: usize = 0x4c4e4e;
const ORIGINAL_LENGTH: usize = 5_002_852;
const V020_CODE_END: usize = 0x4c4d2c;
const WARNING_LENGTH: usize = 40;
const CAMERA_ROUTINES: &[u8] = &[
    // Camera step, without the previous image.
    0x01, 0x0d, 0x00, 0x10, 0xf2, 0x10, 0xf3, 0x10, 0xf4, 0x10, 0xf5, 0x10, 0xf6, 0x10, 0xf7, 0x10,
    0xf8, 0x10, 0xf9, 0x10, 0xfa, 0x10, 0xfb, 0x10, 0xfc, 0x10, 0xfd, 0x0c, 0x00, 0x02, 0xfc, 0x19,
    0x05, 0x00, 0x04, 0x04, // Camera reset, without the previous image.
    0x01, 0x0c, 0x00, 0x10, 0xf3, 0x10, 0xf4, 0x10, 0xf5, 0x10, 0xf6, 0x10, 0xf7, 0x10, 0xf8, 0x10,
    0xf9, 0x10, 0xfa, 0x10, 0xfb, 0x10, 0xfc, 0x10, 0xfd, 0x10, 0xfe, 0x0c, 0x00, 0x02, 0xfc, 0x19,
    0x05, 0x00, 0x04, 0x04, // Only keep the previous image for pans at the same depth.
    0x01, 0x02, 0x00, 0x10, 0xfd, 0x08, 0x23, 0x10, 0xfd, 0x0f, 0xa6, 0x00, 0x23, 0x20, 0x07, 0xb0,
    0x4e, 0x4c, 0x00, 0x0c, 0x00, 0x06, 0xb2, 0x4e, 0x4c, 0x00, 0x0c, 0x01, 0x08, 0x02, 0x11, 0x7f,
    0x03, 0x00, 0x04, 0x04,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edition {
    Japanese,
    Chinese,
    Steam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScriptRevision {
    Original,
    Chinese020,
    Steam,
    Steam118,
}

impl ScriptRevision {
    fn code_end(self) -> usize {
        match self {
            Self::Original => ORIGINAL_CODE_END,
            Self::Chinese020 => V020_CODE_END,
            Self::Steam => 0x3e6577,
            Self::Steam118 => 0x42afc1,
        }
    }
}

pub struct SakuraPatch {
    edition: Edition,
    revision: ScriptRevision,
    original: Vec<u8>,
    compatibility: compat::Report,
    root: PathBuf,
    data: PathBuf,
}

pub(crate) struct Resources {
    vfs: Vfs,
    font: Option<PathBuf>,
    save_nls: Nls,
    cloud: bool,
}

fn edition_for(exe: &Path) -> Option<Edition> {
    let name = exe.file_stem()?.to_str()?;
    [
        ("Sakura1440-JP", Edition::Japanese),
        ("Sakura1440-CN", Edition::Chinese),
        ("Sakura1440-Steam", Edition::Steam),
    ]
    .into_iter()
    .find(|(stem, _)| name.eq_ignore_ascii_case(stem))
    .map(|(_, e)| e)
}

impl SakuraPatch {
    pub fn detect(project_dir: Option<&str>) -> Result<Option<Self>> {
        let exe = std::env::current_exe()?;
        let Some(edition) = edition_for(&exe) else {
            return Ok(None);
        };
        startup::note(&format!("begin edition={edition:?} version={VERSION}"));
        let exe_dir = exe.parent().context("无法定位补丁目录")?;
        let root = if let Some(path) = project_dir {
            PathBuf::from(path)
        } else {
            exe_dir
                .ancestors()
                .take(3)
                .find(|dir| dir.join("Sakura.hcb").is_file())
                .context("E201 找不到 Sakura.hcb。请把解压后的补丁文件夹放进游戏目录。")?
                .to_path_buf()
        };
        let (original, revision, compatibility) = Self::original_script(&root, edition)?;
        let data = exe_dir.join(match (edition, revision) {
            (_, ScriptRevision::Steam118) => "Steam-CN-118",
            (Edition::Steam, _) | (_, ScriptRevision::Steam) => "Steam-CN",
            (Edition::Japanese, _) => "Japanese",
            (Edition::Chinese, ScriptRevision::Original) => "Chinese",
            (Edition::Chinese, ScriptRevision::Chinese020) => "Chinese-v020",
        });
        Ok(Some(Self {
            edition,
            revision,
            original,
            compatibility,
            root,
            data,
        }))
    }

    pub fn load_script(&self) -> Result<Parser> {
        let report = self.compatibility;
        startup::note(&format!(
            "script={:?} rewind compatibility={} hooks={} ignored_metadata={}",
            self.revision, report.strategy, report.hooks, report.ignored_metadata
        ));
        let code_end = self.revision.code_end();
        if matches!(self.edition, Edition::Steam) {
            return steam_parser(&self.root, &self.original, code_end);
        }
        let layout = sakura::resolve(&self.original)?;
        let mut script = apply_camera_fix(&self.original, code_end, &layout)?;
        let checksum = match self.revision {
            ScriptRevision::Original => 0x4089d1b8,
            ScriptRevision::Chinese020 => 0x079dbcb4,
            _ => bail!("官中不使用萌译补丁"),
        };
        ensure!(crc32(&script) == checksum, "缩放修复校验失败");
        let translations = if matches!(self.edition, Edition::Chinese) {
            let (size, checksum) = match self.revision {
                ScriptRevision::Original => (1_337_320, 0x833013c8),
                ScriptRevision::Steam | ScriptRevision::Steam118 => bail!("官中不使用萌译补丁"),
                ScriptRevision::Chinese020 => (1_420_843, 0xdbea209b),
            };
            let dictionary = verified_file(&self.root, "patch.dat", size, checksum)?;
            let translations = chinese_strings(&dictionary, &self.original, self.revision)?;
            add_localized_warning(&mut script, code_end);
            Some(Arc::new(translations))
        } else {
            let end = code_end + CAMERA_ROUTINES.len();
            script.splice(end..end, [0; WARNING_LENGTH]);
            None
        };
        apply_text_jump(&mut script, code_end);
        let mut parser = bind_script(&self.root, script, layout)?;
        parser.translated_strings = translations;
        Ok(parser)
    }

    fn original_script(
        root: &Path,
        edition: Edition,
    ) -> Result<(Vec<u8>, ScriptRevision, compat::Report)> {
        let (raw, revision, report) = compat::read(root)?;
        match (edition, revision) {
            (Edition::Steam, ScriptRevision::Steam118) => {
                ensure!(
                    fs::metadata(root.join("patch.bin")).map(|m| m.len()).ok() == Some(1403274909),
                    "E203 Steam v1.18.2 需要配套的 patch.bin"
                );
            }
            (Edition::Steam, ScriptRevision::Steam)
            | (Edition::Chinese, ScriptRevision::Original | ScriptRevision::Chinese020)
            | (Edition::Japanese, ScriptRevision::Original) => {}
            _ => bail!("E202 Sakura.hcb 与启动器版本不匹配，请核对日文、萌译或 Steam 官中入口。"),
        }
        Ok((raw, revision, report))
    }

    pub(crate) fn resources(&self, steam_launch: Option<&Path>, check: bool) -> Result<Resources> {
        if let Some(original) = steam_launch {
            ensure!(
                matches!(self.edition, Edition::Steam)
                    && original
                        .canonicalize()
                        .context("E214 Steam 原版入口不可用")?
                        == self
                            .root
                            .join("Sakura.exe")
                            .canonicalize()
                            .context("E214 缺少 Sakura.exe")?
                    && std::env::var("SteamAppId").as_deref() == Ok("2899760"),
                "E214 请从 Steam 库中的樱花萌放启动高清补丁。"
            );
        }
        let storage = Arc::new(StdDir::new(&self.root));
        let official = matches!(self.revision, ScriptRevision::Steam118);
        let mut vfs = Vfs::from_dir_ignoring_pack(
            Nls::ShiftJIS,
            storage,
            (!official).then_some("patch.bin"),
        )?;
        if official {
            ensure!(
                vfs.files
                    .get("patch")
                    .is_some_and(|pack| pack.file_count == 1780 && pack.entries.len() == 1780),
                "E302 官中补丁包索引不完整"
            );
        }
        for name in [
            "bgm",
            "graph",
            "graph_bg",
            "graph_bs",
            "graph_sd",
            "graph_vis",
            "graph_vish",
            "se",
            "se_env",
            "se_sys",
            "voice",
        ] {
            if name == "graph_vish" && matches!(self.edition, Edition::Steam) {
                continue;
            }
            ensure!(
                vfs.files.get(name).is_some_and(
                    |pack| pack.file_count != 0 && pack.entries.len() as u64 == pack.file_count
                ),
                "E302 缺少游戏资源或索引不完整 {name}.bin"
            );
        }

        let (font, save_nls) = if matches!(self.edition, Edition::Steam) {
            (Some(self.root.join("NotoSansCJKsc-Regular.otf")), Nls::UTF8)
        } else if matches!(self.edition, Edition::Chinese) {
            let (size, checksum, count) = match self.revision {
                ScriptRevision::Original => (31_634_830, 0x100e3cd1, 71),
                ScriptRevision::Steam | ScriptRevision::Steam118 => bail!("官中不使用萌译补丁"),
                ScriptRevision::Chinese020 => (29_961_828, 0x83930fe6, 69),
            };
            let patch_pack = verified_file(&self.root, "patch.bin", size, checksum)?;
            vfs.add_pack_bytes("patch", patch_pack)?;
            let assets = &vfs.files["patch"].entries;
            ensure!(assets.len() == count, "E302 汉化图片索引不完整");
            let aliases: Vec<_> = assets
                .keys()
                .map(|name| {
                    let folder = if name.starts_with("ETC_") {
                        "graph_vis"
                    } else {
                        "graph"
                    };
                    (format!("{folder}/{name}"), format!("patch/{name}"))
                })
                .collect();
            for (path, source) in aliases {
                vfs.alias_pack_entry(&path, &source);
            }
            let font = self.root.join("subtitle/fonts/HanaMinA.ttf");
            (Some(font), Nls::UTF8)
        } else {
            (None, Nls::ShiftJIS)
        };
        if let Some(file) = font.as_deref().filter(|p| !p.is_file()) {
            startup::note(&format!(
                "warning optional font missing: {:?}",
                file.file_name().unwrap_or_default()
            ));
        }
        if check {
            startup::writable(&self.data).context("E401 无法写入设置目录")?;
            startup::writable(&self.data.join("save")).context("E401 无法写入存档目录")?;
            startup::writable(&self.data.join("rewind-history"))
                .context("E402 无法写入回跳历史目录")?;
            if steam_launch.is_some() {
                startup::writable(&self.root.join("save"))
                    .context("E403 无法写入 Steam 云存档目录")?;
            }
        }
        if let Some(dir) = self.data.parent() {
            op_pack::prepare(dir, &self.root, self.edition == Edition::Steam, check);
        }
        startup::note(&format!(
            "resources ok packs={} storage={}",
            vfs.files.len(),
            if steam_launch.is_some() {
                "steam"
            } else {
                "local"
            }
        ));
        Ok(Resources {
            vfs,
            font,
            save_nls,
            cloud: steam_launch.is_some(),
        })
    }

    pub(crate) fn configure(self, app: AppBuilder, resources: Resources) -> Result<AppBuilder> {
        let Resources {
            vfs,
            font,
            save_nls,
            cloud,
        } = resources;
        let _ = crate::subsystem::resources::text_manager::READING_FILE
            .set(self.data.join("reading.txt"));
        fs::create_dir_all(&self.data)
            .with_context(|| format!("E401 无法创建存档目录 {}", self.data.display()))?;
        let saves: Arc<dyn crate::host_api::RfvpStorage> = if cloud {
            let official = matches!(self.revision, ScriptRevision::Steam118);
            Arc::new(
                cloud::SteamSaves::new(&self.root, &self.data, official)
                    .context("E403 无法准备 Steam 云存档")?,
            )
        } else {
            Arc::new(StdDir::new(&self.data))
        };
        #[cfg(all(feature = "native-video", feature = "audio"))]
        let app = if matches!(self.edition, Edition::Chinese) {
            app.with_sakura_subtitles(
                self.root,
                matches!(self.revision, ScriptRevision::Chinese020),
            )
        } else {
            app
        };
        Ok(app.with_patch_files(vfs, saves, self.data.join("rewind-history"), save_nls, font))
    }
}

fn verified_file(root: &Path, name: &str, size: usize, checksum: u32) -> Result<Vec<u8>> {
    let path = root.join(name);
    let input = File::open(&path).with_context(|| format!("E301 找不到 {}", path.display()))?;
    let mut bytes = Vec::new();
    input.take(size as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() == size && crc32(&bytes) == checksum,
        "E301 {name} 版本不匹配，请核对游戏版本和补丁入口。"
    );
    Ok(bytes)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(bytes);
    crc.sum()
}

// All sites refer to the script before we add any compatibility code.
// Keep the appended routines at their historical offsets for old saves.
fn apply_camera_fix(original: &[u8], code_end: usize, layout: &Layout) -> Result<Vec<u8>> {
    let sites = layout.camera.as_ref().context("E208 镜头指令不匹配")?;
    ensure!(
        code_end == u32::from_le_bytes(original[..4].try_into()?) as usize,
        "E208 脚本长度不匹配"
    );
    let mut routines = CAMERA_ROUTINES.to_vec();
    for (offset, target) in [
        (0x1e, sites.move_fn),
        (0x42, sites.move_fn),
        (0x57, code_end + 0x62),
        (0x5e, code_end + 0x64),
        (CAMERA_ROUTINES.len() - 6, sites.previous_fn),
    ] {
        routines[offset..offset + 4].copy_from_slice(&(target as u32).to_le_bytes());
    }
    routines[0x52..0x54].copy_from_slice(&sites.depth.to_le_bytes());
    let mut script = Vec::with_capacity(original.len() + routines.len());
    script.extend_from_slice(&original[..code_end]);
    script.extend_from_slice(&routines);
    script.extend_from_slice(&original[code_end..]);
    script[..4].copy_from_slice(&((code_end + routines.len()) as u32).to_le_bytes());
    for (list, offset) in [
        (sites.steps.as_slice(), 0),
        (sites.resets.as_slice(), 0x24),
        (std::slice::from_ref(&sites.auto), 0x48),
    ] {
        for &pc in list {
            script[pc + 1..pc + 5].copy_from_slice(&((code_end + offset) as u32).to_le_bytes());
        }
    }
    script[sites.auto - 3..sites.auto - 1].copy_from_slice(&[0x10, 0xf4]);
    Ok(script)
}

fn bind_script(root: &Path, mut script: Vec<u8>, layout: Layout) -> Result<Parser> {
    let sites = layout.font.context("E208 字体选择指令不匹配")?;
    for (pc, id) in sites.into_iter().zip([0x8000u16, 0x8000, 0x8001]) {
        ensure!(
            script.get(pc..pc + 3) == Some(&[3, 123, 0]),
            "E208 字体选择脚本不匹配"
        );
        script[pc + 1..pc + 3].copy_from_slice(&id.to_le_bytes());
    }
    let base = root.to_str().context("无法打开游戏目录")?;
    set_base_path(base);
    set_hcb_root_path(base);
    let mut parser = Parser::from_bytes(script, Nls::ShiftJIS)?;
    for (id, name) in [
        (0x8000, "SakuraCurrentFontLabel"),
        (0x8001, "SakuraFontChoiceLabel"),
    ] {
        ensure!(
            parser
                .syscalls
                .insert(
                    id,
                    Syscall {
                        args: 2,
                        name: name.into()
                    }
                )
                .is_none(),
            "字体指令冲突"
        );
    }
    let route = match &layout.rewind {
        Some(sites) if sites.log.is_some() => "LOG+F7",
        Some(_) => "F7",
        None => "disabled",
    };
    startup::note(&format!(
        "rewind={route} font=dynamic camera=dynamic checkpoint={}",
        layout.checkpoint.is_some()
    ));
    parser.sakura = layout;
    Ok(parser)
}

// Old saves can still resume in the original compatibility tail. Only
// references inside that tail move between the two retail script versions.
fn relocate_appended_targets(code: &mut [u8], operands: &[usize], code_end: usize) {
    let displacement = (ORIGINAL_CODE_END - code_end) as u32;
    for &offset in operands {
        let bytes = &mut code[offset..offset + 4];
        let target = u32::from_le_bytes(bytes.try_into().unwrap());
        bytes.copy_from_slice(&(target - displacement).to_le_bytes());
    }
}

fn apply_text_jump(script: &mut Vec<u8>, code_end: usize) {
    let end = code_end + CAMERA_ROUTINES.len() + WARNING_LENGTH;
    // Keep old appended addresses readable for existing save files.
    let mut extra = jump_delta::EXTRA.to_vec();
    relocate_appended_targets(&mut extra, jump_delta::EXTRA_TARGETS, code_end);
    script.splice(end..end, extra);
    script[..4].copy_from_slice(&((end + jump_delta::EXTRA.len()) as u32).to_le_bytes());
}

fn chinese_strings(
    dictionary: &[u8],
    original: &[u8],
    revision: ScriptRevision,
) -> Result<HashMap<usize, String>> {
    let (expanded_size, count) = match revision {
        ScriptRevision::Original => (2_551_376, 57_053),
        ScriptRevision::Steam | ScriptRevision::Steam118 => bail!("官中不使用萌译补丁"),
        ScriptRevision::Chinese020 => (2_659_567, 57_172),
    };
    let mut bytes = Vec::with_capacity(expanded_size);
    let mut decoder = ZlibDecoder::new(&dictionary[16..]).take(expanded_size as u64 + 1);
    decoder.read_to_end(&mut bytes)?;
    let mut records = bytes.as_slice();
    ensure!(
        bytes.len() == expanded_size && read_u32(&mut records)? as usize == count,
        "汉化字典记录数量不匹配"
    );
    let mut translations = HashMap::with_capacity(count);
    for _ in 0..count {
        let address = read_u32(&mut records)? as usize;
        let length = u16::from_le_bytes(take(&mut records, 2)?.try_into()?) as usize;
        let data = take(&mut records, length)?;
        let original_length = original.get(address.wrapping_sub(1)).copied().unwrap_or(0) as usize;
        ensure!(
            original.get(address.wrapping_sub(2)) == Some(&0x0e)
                && original_length > 0
                && address < revision.code_end() - original_length
                && original[address + original_length - 1] == 0,
            "汉化字典与脚本的文本位置不匹配（{address:#x}）"
        );
        let Some((&0, encoded)) = data.split_last() else {
            bail!("汉化字典记录缺少结尾");
        };
        let (decoded, invalid) = encoding_rs::GBK.decode_without_bom_handling(encoded);
        ensure!(!invalid && !decoded.contains('\0'), "汉化字典包含无效字符");
        ensure!(
            translations.insert(address, decoded.into_owned()).is_none(),
            "汉化字典包含重复记录"
        );
    }
    ensure!(records.is_empty(), "汉化字典包含多余数据");
    Ok(translations)
}

fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Result<&'a [u8]> {
    let (head, tail) = bytes
        .split_at_checked(count)
        .context("汉化字典数据不完整")?;
    *bytes = tail;
    Ok(head)
}

fn read_u32(bytes: &mut &[u8]) -> Result<u32> {
    Ok(u32::from_le_bytes(take(bytes, 4)?.try_into()?))
}

// Preserve the translated warning screen from the v0.1.8+HS installation.
// The call site and warning flow are documented by ShinkiEMU's fvp-sakura-cn recipe.
fn add_localized_warning(script: &mut Vec<u8>, code_end: usize) {
    const SITE: usize = 0x74daa;
    let finish = code_end + CAMERA_ROUTINES.len();
    let mut tail = vec![0x02, 0x50, 0x7e, 0x03, 0x00, 0x0b, 0xfa, 0x00, 0x0e, 0x08];
    tail.extend_from_slice(b"warning\0");
    tail.extend_from_slice(&[
        0x0c, 0x05, 0x08, 0x02, 0xa5, 0x73, 0x03, 0x00, 0x0b, 0xb8, 0x0b, 0x03, 0x89, 0x00, 0x03,
        0x85, 0x00, 0x06,
    ]);
    tail.extend_from_slice(&((SITE + 5) as u32).to_le_bytes());
    script[SITE] = 0x06;
    script[SITE + 1..SITE + 5].copy_from_slice(&(finish as u32).to_le_bytes());
    script[..4].copy_from_slice(&((finish + tail.len()) as u32).to_le_bytes());
    script.splice(finish..finish, tail);
}

pub fn show_startup_error(error: &anyhow::Error) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(window: isize, message: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let message: Vec<u16> = format!("{error:#}").encode_utf16().chain([0]).collect();
    let caption: Vec<u16> = "Sakura 1440p".encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(0, message.as_ptr(), caption.as_ptr(), 0x10) };
}

fn steam_parser(root: &Path, bytes: &[u8], end: usize) -> Result<Parser> {
    let dll = verified_file(root, "Sakura.dll", 334336, 0x28279a4b)?;
    let mut map = HashMap::new();
    for pair in dll[0x47960..0x48c38].chunks_exact(4) {
        let ch = |i| {
            char::from_u32(u16::from_le_bytes([pair[i], pair[i + 1]]) as u32)
                .context("官中字符表无效")
        };
        ensure!(map.insert(ch(0)?, ch(2)?).is_none(), "官中字符表重复");
    }
    let layout = sakura::resolve(bytes)?;
    let script = apply_camera_fix(bytes, end, &layout)?;
    crate::script::parser::STEAM_MAP
        .set(map)
        .map_err(|_| anyhow::anyhow!("重复加载官中脚本"))?;
    bind_script(root, script, layout)
}

#[cfg(test)]
#[test]
fn steam_script_and_camera() {
    let Some(dir) = std::env::var_os("SAKURA_STEAM_TEST") else {
        return;
    };
    let root = Path::new(&dir);
    let (source, rev, _) = SakuraPatch::original_script(root, Edition::Steam).unwrap();
    let parser = steam_parser(root, &source, rev.code_end()).unwrap();
    assert!(parser.get_title().starts_with("樱花，萌放。"));
    assert_eq!(parser.get_screen_size(), (1280, 720));
    assert_eq!(
        crate::script::parser::localize("徼戍諍弗".into()),
        "这你说么"
    );
    let (site, target) = if matches!(rev, ScriptRevision::Steam118) {
        (0x48dee, 0x51e3a)
    } else {
        (0x48d50, 0x51d9c)
    };
    assert_eq!(parser.read_u32(site).unwrap(), rev.code_end() as u32);
    assert_eq!(parser.read_u32(rev.code_end() + 0x1e).unwrap(), target);
}

#[cfg(test)]
#[test]
fn sakura_native_edition_scripts() {
    let Some(roots) = std::env::var_os("SAKURA_SCRIPT_ROOTS") else {
        return;
    };
    for root in std::env::split_paths(&roots) {
        let source = fs::read(root.join("Sakura.hcb")).unwrap();
        let end = u32::from_le_bytes(source[..4].try_into().unwrap()) as usize;
        let layout = sakura::resolve(&source).unwrap();
        let camera = layout.camera.as_ref().unwrap();
        let patched = apply_camera_fix(&source, end, &layout).unwrap();
        for (&site, offset) in camera
            .steps
            .iter()
            .map(|pc| (pc, 0))
            .chain(camera.resets.iter().map(|pc| (pc, 0x24)))
            .chain([(&camera.auto, 0x48)])
        {
            assert_eq!(sakura::target(&patched, site), end + offset);
        }
        for pc in [end + 0x1d, end + 0x41] {
            assert_eq!(sakura::target(&patched, pc), camera.move_fn);
        }
        if source.len() < 5_000_000 {
            continue;
        }
        for edition in [Edition::Japanese, Edition::Chinese] {
            if source.len() != ORIGINAL_LENGTH && matches!(edition, Edition::Japanese) {
                continue;
            }
            let (original, revision, compatibility) =
                SakuraPatch::original_script(&root, edition).unwrap();
            let parser = SakuraPatch {
                edition,
                revision,
                original,
                compatibility,
                root: root.clone(),
                data: PathBuf::new(),
            }
            .load_script()
            .unwrap();
            for (pc, id) in layout
                .font
                .unwrap()
                .into_iter()
                .zip([0x8000, 0x8000, 0x8001])
            {
                assert_eq!(parser.read_u16(pc + 1).unwrap(), id);
            }
            assert_eq!(parser.sakura.rewind, layout.rewind);
        }
    }
}
