//! Windows system and per-user font picker. The menu owns metadata only until
//! a family is actually used for rendering. TTC indices stay in the original file.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

pub(super) struct Face {
    pub name: String,
    path: PathBuf,
    index: u32,
    rank: u16,
    loaded: OnceLock<Option<Font>>,
}

impl Face {
    pub fn font(&self) -> Option<Font> {
        self.loaded.get_or_init(|| {
            Font::collection_face(fs::read(&self.path).ok()?, self.index).ok()
        }).clone()
    }
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(root: isize, sub: *const u16, flags: u32, access: u32, out: *mut isize) -> i32;
    fn RegEnumValueW(key: isize, i: u32, name: *mut u16, len: *mut u32, reserved: *mut u32,
                     kind: *mut u32, data: *mut u8, size: *mut u32) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}

fn registered_paths(paths: &mut BTreeSet<PathBuf>) {
    use std::os::windows::ffi::OsStringExt;
    let key_name: Vec<u16> = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts"
        .encode_utf16().chain(Some(0)).collect();
    let mut name = vec![0u16; 16384];
    let mut data = vec![0u16; 32768];
    for root in [0x80000002u32, 0x80000001] {
        let mut key = 0;
        // KEY_QUERY_VALUE only. RegEnumValueW returns the data length in bytes.
        if unsafe { RegOpenKeyExW(root as i32 as isize, key_name.as_ptr(), 0, 1, &mut key) } != 0 { continue; }
        for i in 0..65536 {
            let mut len = name.len() as u32;
            let mut bytes = data.len() as u32 * 2;
            let mut kind = 0;
            let rc = unsafe { RegEnumValueW(key, i, name.as_mut_ptr(), &mut len, std::ptr::null_mut(),
                &mut kind, data.as_mut_ptr().cast(), &mut bytes) };
            if rc == 234 { continue; }
            if rc != 0 { break; }
            if kind != 1 && kind != 2 { continue; }
            let value = &data[..bytes as usize / 2];
            let path = PathBuf::from(std::ffi::OsString::from_wide(value.strip_suffix(&[0]).unwrap_or(value)));
            if path.is_absolute() && is_font_file(&path) { paths.insert(path); }
        }
        unsafe { RegCloseKey(key); }
    }
}

pub(super) fn scan(existing: &[LoadedFont]) -> Vec<Face> {
    let mut dirs = system_font_dirs();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join(r"Microsoft\Windows\Fonts"));
    }
    let mut paths = BTreeSet::new();
    for dir in dirs {
        if let Ok(files) = fs::read_dir(dir) {
            paths.extend(files.flatten().map(|f| f.path()).filter(|p| is_font_file(p)));
        }
    }
    registered_paths(&mut paths);
    let mut families = BTreeMap::<String, Face>::new();
    let mut seen = BTreeSet::new();
    for path in paths {
        if !seen.insert(path.to_string_lossy().to_lowercase()) { continue; }
        let Ok(data) = fs::read(&path) else { continue };
        let collection = data.starts_with(b"ttcf");
        let count = if collection { read_be_u32(&data, 8).unwrap_or(0).min(1024) } else { 1 };
        for index in 0..count {
            let offset = if collection {
                let Some(off) = read_be_u32(&data, 12 + 4 * index as usize) else { break };
                off as usize
            } else { 0 };
            let Some(name) = extract_family(&data, offset) else { continue };
            if name.is_empty() || name.starts_with('@') || existing.iter().any(|f| f.name.eq_ignore_ascii_case(&name)) { continue; }
            let rank = find_sfnt_table(&data, offset, b"OS/2").and_then(|(off, len)| {
                if len < 64 { return None; }
                let weight = read_be_u16(&data, off + 4)?;
                let italic = read_be_u16(&data, off + 62)? & 1;
                Some(weight.abs_diff(400).saturating_add(italic * 1000))
            }).unwrap_or(2000);
            let key = name.to_lowercase();
            if families.get(&key).is_some_and(|old| old.rank <= rank) { continue; }
            if ab_glyph::FontRef::try_from_slice_and_index(&data, index).is_err() { continue; }
            families.insert(key, Face { name, path: path.clone(), index, rank, loaded: OnceLock::new() });
        }
    }
    families.into_values().collect()
}

#[test]
fn sakura_menu_faces() {
    let mut fonts = FontEnumerator::new();
    fonts.set_current_font_name("MS Gothic");
    let default = std::env::var_os("SAKURA_MENU_DEFAULT").map(PathBuf::from);
    let start = std::time::Instant::now();
    fonts.load_sakura_font_choices(default.as_deref());
    let count = fonts.get_font_count();
    let users = fonts.menu_faces.iter().filter(|f| f.path.starts_with(std::env::var_os("LOCALAPPDATA").unwrap())).count();
    let extra = fonts.menu_faces.iter().filter(|f| f.index != 0).count();
    println!("menu={count} user={users} ttc_extra={extra} elapsed={:?} default={}",start.elapsed(),fonts.get_current_font_name());
    assert!(count > 6);
    assert!(fonts.menu_faces.iter().all(|f| f.loaded.get().is_none()));
    let mut names = BTreeSet::new();
    for i in 0..count {
        assert!(fonts.is_valid_fontface_id(i));
        let name = fonts.get_font_name(i).unwrap();
        assert!(names.insert(name.to_lowercase()), "duplicate {name}");
    }
    assert!(!fonts.is_valid_fontface_id(count));
    let index = fonts.menu_faces.iter().position(|f| f.index != 0).unwrap();
    let id = index as i32 + fonts.fonts.len() as i32;
    let name = fonts.get_font_name(id).unwrap();
    assert!(fonts.menu_faces[index].font().is_some());
    fonts.set_system_fontface_id(id);
    fonts.set_current_font_name(&name);
    fonts.load_sakura_font_choices(default.as_deref());
    assert_eq!(fonts.get_system_fontface_id(), id);
    assert_eq!(fonts.get_current_font_name(), name);
    let latin = fonts.menu_faces.iter().position(|f| f.name == "Arial").unwrap();
    let set = fonts.get_font_fallback_set((fonts.fonts.len()+latin) as i32);
    assert!(!set.primary.has_glyph('春'));
    assert!(set.for_char('春').has_glyph('春'));
    let mut game = crate::subsystem::world::GameData::default();
    let last = fonts.get_font_name(count - 1).unwrap();
    game.fontface_manager = fonts;
    crate::subsystem::components::syscalls::text::text_font_set(
        &mut game, &crate::script::Variant::Int(count - 1)).unwrap();
    let fonts = &game.fontface_manager;
    assert_eq!(fonts.get_current_font_name(), last);
    assert_eq!(fonts.get_system_fontface_id(), count - 1);
    let _ = fonts.get_font(FONTFACE_CURRENT);
    assert!(fonts.menu_faces.last().unwrap().loaded.get().is_some());
    println!("last menu id={} name={last}",count - 1);
    for f in &fonts.menu_faces {
        assert!(f.font().is_some(), "failed {}", f.name);
    }
}
