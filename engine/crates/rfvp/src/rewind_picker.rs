//! Native modal menu used by the desktop F7 snapshot picker.
use std::ffi::c_void;
type Handle = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Point { x: i32, y: i32 }

#[link(name = "user32")]
unsafe extern "system" {
    fn CreatePopupMenu() -> Handle;
    fn DestroyMenu(menu: Handle) -> i32;
    fn AppendMenuW(menu: Handle, flags: u32, id: usize, label: *const u16) -> i32;
    fn GetActiveWindow() -> Handle;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn TrackPopupMenu(menu: Handle, flags: u32, x: i32, y: i32, reserved: i32, owner: Handle, rect: Handle) -> i32;
}

fn append(menu: Handle, flags: u32, id: usize, text: &str) -> bool {
    let label: Vec<_> = text.encode_utf16().chain(Some(0)).collect();
    unsafe { AppendMenuW(menu, flags, id, label.as_ptr()) != 0 }
}

pub(super) fn choose(entries: &[(usize, String)]) -> Option<usize> {
    unsafe {
        let owner = GetActiveWindow();
        if owner.is_null() { return None; }
        let menu = CreatePopupMenu();
        if menu.is_null() { return None; }
        if entries.is_empty() { append(menu, 1, 0, "—"); }
        for (page, lines) in entries.chunks(32).enumerate() {
            let first = page * 32 + 1;
            let list = if entries.len() > 32 {
                let sub = CreatePopupMenu();
                if sub.is_null() { break; }
                if !append(menu, 0x10, sub as usize, &format!("{} – {}", first, first + lines.len() - 1)) {
                    DestroyMenu(sub);
                    break;
                }
                sub
            } else { menu };
            for (offset, (_, text)) in lines.iter().enumerate() {
                let excerpt: String = text.chars().filter(|c| !c.is_control()).take(88).collect();
                let label = format!("{}. {}", first + offset, excerpt.replace('&', "&&"));
                append(list, 0, first + offset, &label);
            }
        }
        let mut pos = Point::default();
        GetCursorPos(&mut pos);
        let command = TrackPopupMenu(menu, 0x180, pos.x, pos.y, 0, owner, std::ptr::null_mut());
        DestroyMenu(menu);
        entries.get(usize::try_from(command).ok()?.checked_sub(1)?).map(|entry| entry.0)
    }
}
