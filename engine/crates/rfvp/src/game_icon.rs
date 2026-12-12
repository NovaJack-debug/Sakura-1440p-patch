//! Load the original game's first icon group without executing the game.
use std::{os::windows::ffi::OsStrExt, path::PathBuf};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;
use windows::core::PROPVARIANT;
use windows::Win32::{
    Foundation::HWND,
    Storage::EnhancedStorage::{
        PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
        PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
    },
    System::{Com::StructuredStorage::{PropVariantChangeType, PVCHF_DEFAULT}, Variant::VT_LPWSTR},
    UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
};

#[link(name = "shell32")]
unsafe extern "system" {
    fn ExtractIconExW(path: *const u16, index: i32, large: *mut isize, small: *mut isize, count: u32) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SendMessageW(hwnd: isize, message: u32, param: usize, value: isize) -> isize;
    fn DestroyIcon(icon: isize) -> i32;
}

pub(super) struct GameIcons {
    path: PathBuf,
    id: String,
    large: isize,
    small: isize,
}

impl GameIcons {
    pub(super) fn load() -> Option<Self> {
        let path = crate::utils::file::hcb_root_path()?.join("Sakura.exe").canonicalize().ok()?;
        let launcher = std::env::current_exe().ok()?;
        let name = launcher.file_stem()?.to_str()?;
        // Keep the JP and CN taskbar groups separate.
        let id = format!("Sakura.RFVP.{name}");
        let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut icons = Self { path, id, large: 0, small: 0 };
        // The path is NUL terminated. Each output has room for one HICON.
        unsafe {
            ExtractIconExW(file.as_ptr(), 0, &mut icons.large, &mut icons.small, 1);
        }
        (icons.large != 0 || icons.small != 0).then_some(icons)
    }

    fn taskbar(&self, hwnd: HWND, title: &str) -> anyhow::Result<()> {
        let launcher = std::env::current_exe()?;
        let command = format!("\"{}\"", launcher.display());
        let path = self.path.to_string_lossy();
        let resource = format!("{},0", path.strip_prefix(r"\\?\").unwrap_or(&path));
        // Explorer reads the relaunch properties when the window receives its AppID.
        // Set the identity last, before the window becomes visible.
        unsafe {
            let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd)?;
            for (key, value) in [
                (PKEY_AppUserModel_RelaunchCommand, command.as_str()),
                (PKEY_AppUserModel_RelaunchDisplayNameResource, title),
                (PKEY_AppUserModel_RelaunchIconResource, resource.as_str()),
                (PKEY_AppUserModel_ID, self.id.as_str()),
            ] {
                let mut text = PROPVARIANT::default();
                PropVariantChangeType(&mut text, &PROPVARIANT::from(value), PVCHF_DEFAULT, VT_LPWSTR)?;
                store.SetValue(&key, &text)?;
            }
        }
        Ok(())
    }

    pub(super) fn apply(&self, window: &Window) {
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return };
        if let Err(error) = self.taskbar(HWND(raw.hwnd.get()), &window.title()) {
            log::warn!("Could not set game taskbar properties: {error}");
        }
        const WM_SETICON: u32 = 0x80;
        let small = if self.small != 0 { self.small } else { self.large };
        let large = if self.large != 0 { self.large } else { self.small };
        // WM_SETICON borrows both icons for the lifetime of the main window.
        unsafe {
            SendMessageW(raw.hwnd.get(), WM_SETICON, 0, small);
            SendMessageW(raw.hwnd.get(), WM_SETICON, 1, large);
        }
    }
}

impl Drop for GameIcons {
    fn drop(&mut self) {
        // ExtractIconExW transfers ownership of the returned handles to us.
        unsafe {
            if self.small != 0 { DestroyIcon(self.small); }
            if self.large != 0 && self.large != self.small { DestroyIcon(self.large); }
        }
    }
}
