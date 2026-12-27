//! A fourth OPTION page owned by the renderer. The VM retains its original
//! page, selection and graph slots while this layer handles input.
use super::super::{DrawTextureKey, GpuPrimRenderer, MotionManager};
use super::*;
use crate::rfvp_render::{GpuCommonResources, GpuTexture, RenderTarget};
use crate::subsystem::resources::text_manager::{reading, READING_FILE};
use glam::{vec2, Mat4, Vec3, Vec4};
use std::path::PathBuf;
use winit::event::{MouseButton, WindowEvent};
use winit::keyboard::{Key, NamedKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Settings {
    pub follow_font: bool,
    pub follow_size: bool,
    pub percent: u8,
    pub fit: bool,
    pub fallback: bool,
    pub keep_art: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            follow_font: true,
            follow_size: false,
            percent: 100,
            fit: true,
            fallback: true,
            keep_art: true,
        }
    }
}

impl Settings {
    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.trim().split_once('=') else {
                continue;
            };
            match key {
                "follow_font" => s.follow_font = value.parse().unwrap_or(s.follow_font),
                "follow_size" => s.follow_size = value.parse().unwrap_or(s.follow_size),
                "percent" => {
                    if let Ok(n @ 70..=150) = value.parse::<u8>() {
                        if n % 5 == 0 {
                            s.percent = n;
                        }
                    }
                }
                "fit" => s.fit = value.parse().unwrap_or(s.fit),
                "fallback" => s.fallback = value.parse().unwrap_or(s.fallback),
                "keep_art" => s.keep_art = value.parse().unwrap_or(s.keep_art),
                _ => {}
            }
        }
        s
    }

    fn encode(self) -> String {
        format!(
            "follow_font={}\nfollow_size={}\npercent={}\nfit={}\nfallback={}\nkeep_art={}\n",
            self.follow_font,
            self.follow_size,
            self.percent,
            self.fit,
            self.fallback,
            self.keep_art
        )
    }

    pub(super) fn effective(mut self) -> Self {
        if self.follow_size {
            self.percent = reading().0;
        }
        self
    }
    // Keep the way back to these settings readable with a Latin-only
    // font, even if the user disables fitting and fallback for the game.
    fn controls(self) -> Self {
        Self {
            percent: self.percent.clamp(90, 112),
            fit: true,
            fallback: true,
            ..self
        }
    }

    fn change(&mut self, action: Action) {
        match action {
            Action::Reset => *self = Self::default(),
            Action::Choice(0, v) => self.follow_font = v,
            Action::Choice(1, v) => self.follow_size = v,
            Action::Choice(2, v) if !self.follow_size => {
                self.percent = if v {
                    (self.percent + 5).min(150)
                } else {
                    (self.percent - 5).max(70)
                };
            }
            Action::Choice(3, v) => self.fit = v,
            Action::Choice(4, v) => self.fallback = v,
            Action::Choice(5, v) => self.keep_art = v,
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect(i32, i32, i32, i32);
impl Rect {
    fn has(self, p: (i32, i32)) -> bool {
        (self.0..self.0 + self.2).contains(&p.0) && (self.1..self.1 + self.3).contains(&p.1)
    }
}

// The script reserves x=705..785 between the third tab and SAVE.
const TAB: Rect = Rect(710, 20, 70, 20);
const RESET: Rect = Rect(1105, 57, 150, 28);
const BACK: Rect = Rect(1105, 613, 150, 28);
const NATIVE: [Rect; 6] = [
    Rect(70, 20, 205, 20),
    Rect(285, 20, 205, 20),
    Rect(500, 20, 205, 20),
    Rect(785, 20, 150, 20),
    Rect(945, 20, 150, 20),
    Rect(1105, 20, 150, 20),
];
// Four equal columns: font, size, read-only samples, menu style.
// The settings keep their original IDs for preference and HELP lookup.
const WIDTH: i32 = 255;
const fn column(index: usize) -> i32 {
    90 + 295 * index as i32
}
const fn setting_x(i: usize) -> i32 {
    column([0, 1, 1, 3, 0, 3][i])
}
const ROWS: [i32; 3] = [115, 265, 415];
const fn row(i: usize) -> i32 {
    ROWS[[0, 0, 1, 0, 1, 1][i]]
}
const fn pair(x: i32, y: i32, right: bool, w: i32) -> Rect {
    Rect(x + if right { WIDTH - w } else { 0 }, y + 20, w, 30)
}
fn choice(i: usize, on: bool) -> Rect {
    // Yes on the left; the size stepper increases to the right.
    if i == 2 {
        pair(setting_x(i), row(i), on, 60)
    } else {
        pair(setting_x(i), row(i), !on, 125)
    }
}
const PREVIEW: Rect = Rect(column(2), 465, WIDTH, 75);
const PREVIEW_COLUMN: Rect = Rect(column(2) - 20, 105, 295, 445);
fn disabled(s: Settings, i: usize, on: bool) -> bool {
    i == 2
        && (s.follow_size
            || if on {
                s.percent >= 150
            } else {
                s.percent <= 70
            })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Tab,
    Native,
    Back,
    Reset,
    Answer(bool),
    Choice(usize, bool),
}

fn hit(p: (i32, i32), open: bool) -> Option<Action> {
    if TAB.has(p) {
        return Some(Action::Tab);
    }
    if !open {
        return None;
    }
    if NATIVE.iter().any(|r| r.has(p)) {
        return Some(Action::Native);
    }
    if BACK.has(p) {
        return Some(Action::Back);
    }
    if RESET.has(p) {
        return Some(Action::Reset);
    }
    for i in 0..6 {
        for on in [false, true] {
            if choice(i, on).has(p) {
                return Some(Action::Choice(i, on));
            }
        }
    }
    None
}

// Sakura expands the native menu around (640, 360) over 130 ms.
const RESET_MS: u64 = 130;
const PANEL: Rect = Rect(430, 299, 420, 122);
const PANEL_UV: i32 = 1166;
fn answer_rect(yes: bool) -> Rect {
    Rect(if yes { 487 } else { 648 }, 350, 146, 35)
}
#[derive(Default)]
struct ResetDialog {
    pending: bool,
    elapsed: u64,
}
impl ResetDialog {
    fn advance(&mut self, ms: u64) {
        self.elapsed = if self.pending {
            self.elapsed.saturating_add(ms).min(RESET_MS)
        } else {
            self.elapsed.saturating_sub(ms)
        };
    }
    fn active(&self) -> bool {
        self.pending || self.elapsed != 0
    }
    fn transform(&self) -> (f32, f32) {
        let alpha = self.elapsed as f32 / RESET_MS as f32;
        (alpha, 1. - 0.9 * (1. - alpha).powi(2))
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Exit {
    #[default]
    Idle,
    Requested,
    Script,
    Cancelling,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cue {
    Click,
    Confirm,
    Cancel,
}
impl Cue {
    fn path(self) -> &'static str {
        match self {
            Self::Click => "se_sys/003",
            Self::Confirm => "se_sys/002",
            Self::Cancel => "se_sys/005",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReturnPage {
    Gallery,
    GallerySection(usize),
    Picture,
    Options,
    Interface,
}

// A native right-click may just dismiss a nested control. Wait for the
// actual page change before displaying the last presented frame. Keep
// the pre-click image across intervening script fades and loading frames.
#[derive(Default)]
struct MenuReturn {
    current: Option<ReturnPage>,
    armed_ms: Option<u64>,
    elapsed: Option<u64>,
    frame: Option<RenderTarget>,
}

impl MenuReturn {
    const DURATION: u64 = 300;

    fn arm(&mut self) {
        if self.current.is_some() {
            self.elapsed = None;
            self.frame = None;
            self.armed_ms = Some(0);
        }
    }

    fn tick(&mut self, ms: u64) {
        self.armed_ms = self
            .armed_ms
            .map(|t| t.saturating_add(ms.min(50)))
            .filter(|&t| t < 750);
        self.elapsed = self
            .elapsed
            .map(|t| t.saturating_add(ms.min(50)))
            .filter(|&t| t < Self::DURATION);
        if self.elapsed.is_none() && self.armed_ms.is_none() {
            self.frame = None;
        }
    }

    fn observe(&mut self, page: Option<ReturnPage>, blocked: bool) -> Option<f32> {
        if blocked {
            *self = Self::default();
            return None;
        }
        if self.current != page {
            if self.armed_ms.take().is_some() {
                self.elapsed = Some(0);
            }
            self.current = page;
        }
        self.elapsed.map(|ms| {
            let t = ms as f32 / Self::DURATION as f32;
            1. - t * t * (3. - 2. * t)
        })
    }
}

#[derive(Default)]
pub(in crate::rendering::gpu_prim) struct Tab {
    returning: MenuReturn,
    pub(super) settings: Settings,
    path: Option<PathBuf>,
    visible: bool,
    modal: bool,
    exit: Exit,
    reset: ResetDialog,
    panel: Option<RgbaImage>,
    cue: Option<Cue>,
    open: bool,
    cursor: Option<(i32, i32)>,
    held: Vec<MouseButton>,
    escape: bool,
    save_error: bool,
    parts: Option<RgbaImage>,
    name_field: Option<RgbaImage>,
    header: Vec<Label>,
    page: Option<RgbaImage>,
    atlas: Option<GpuTexture>,
    full: bool,
    percent: u8,
}
impl Tab {
    pub(super) fn init(&mut self, game: &GameData) {
        // Use the installed edition's own sprites, including the borders,
        // translucency and flower pattern. Keep only the rows we sample.
        if let Some(mut parts) =
            load_picture(game, "graph/opt_parts").filter(|p| p.dimensions() == (1230, 744))
        {
            if let Some(lang) = labels::buttons(checksum(&parts)) {
                buttons(&mut parts, lang, &mut self.header);
                self.header.retain(|label| label.y < 40);
                self.name_field =
                    Some(image::imageops::crop_imm(&parts, 0, 534, 280, 30).to_image());
                self.parts = Some(image::imageops::crop_imm(&parts, 0, 0, 1230, 208).to_image());
            }
        }
        self.path = READING_FILE
            .get()
            .map(|p| p.with_file_name("interface.txt"));
        self.panel = load_picture(game, "graph/menu_bg")
            .and_then(|src| dialog::clean_panel(&src, true).map(|(base, _)| base));
        if let Some(data) = self
            .path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
        {
            self.settings = Settings::parse(&data);
        }
    }
    // Prepare the static sheet once, on first opening. Row markers are
    // rendered at display resolution once the background is in the atlas.
    pub(super) fn prepare_page(
        &mut self,
        game: &GameData,
        donor: Option<&RgbaImage>,
        lang: Option<Language>,
    ) {
        if self.page.is_some() {
            return;
        }
        let (Some(donor), Some(lang)) = (donor, lang) else {
            return;
        };
        let Some(page) = load_picture(game, "graph/opt_sheet1").filter(|p| {
            p.dimensions() == (1280, 720) && labels::sheet(1, checksum(p)) == Some(lang)
        }) else {
            return;
        };
        let Some(audio) = load_picture(game, "graph/opt_sheet2").filter(|p| {
            p.dimensions() == (1280, 720) && labels::sheet(2, checksum(p)) == Some(lang)
        }) else {
            return;
        };
        // All three sheets share the same scenery. The system and audio
        // pages have clean lower corners on opposite sides, except for
        // their last row. Use the voice page between those two bands.
        let mut base = donor.clone();
        sheet(&mut base, None, 3, lang, &mut Vec::new());
        for (x, source) in [(75, &page), (865, &audio)] {
            for y in (450..480).chain(501..555) {
                for i in x..x + 390 {
                    base[(i, y)] = source[(i, y)];
                }
            }
        }
        // Bridge the single-pixel border and R label of the voice slider.
        for x in 75..=415 {
            for y in 480..501 {
                if x <= 95 || x == 414 {
                    base[(x, y)] = Rgba(std::array::from_fn(|c| {
                        ((base[(x, 479)][c] as u32 * (501 - y)
                            + base[(x, 501)][c] as u32 * (y - 479))
                            / 22) as u8
                    }));
                } else if y == 485 || y == 499 {
                    base[(x, y)] = Rgba(std::array::from_fn(|c| {
                        ((base[(x, y - 1)][c] as u16 + base[(x, y + 1)][c] as u16) / 2) as u8
                    }));
                }
            }
        }
        // Move the voice page's landscape sample into the third column.
        // The system page has only a single label at its old position.
        let original = image::imageops::crop_imm(&page, 470, 465, 385, 75);
        image::imageops::replace(&mut base, &*original, 470, 465);
        // The old caption spans the transition from the railing to the
        // plain path. Fade into the clean path below over four scanlines.
        for x in 470..680 {
            for y in 479..502 {
                let t = (y - 478).min(4);
                base[(x, y)] = Rgba(std::array::from_fn(|c| {
                    let a = page[(x, 478)][c] as u32;
                    let b = page[(x, y + 23)][c] as u32;
                    ((a * (4 - t) + b * t) / 4) as u8
                }));
            }
        }
        let Rect(px, py, pw, ph) = PREVIEW;
        // Crop the center to keep the original scenery at native scale.
        for y in 0..ph {
            for x in 0..pw {
                let edge = x == 0 || y == 0 || x == pw - 1 || y == ph - 1;
                let mut p = donor[((470 + (385 - pw) / 2 + x) as u32, (465 + y) as u32)];
                if edge {
                    p = WHITE
                } else {
                    for c in 0..3 {
                        p[c] = (p[c] as u16 * 2 / 5) as u8;
                    }
                }
                base[((px + x) as u32, (py + y) as u32)] = p;
            }
        }
        // Fine rules like the frame around the native OPTION sheet.
        for col in 1..4 {
            for y in 106..547 {
                let p = &mut base[((column(col) - 20) as u32, y)];
                for c in 0..3 {
                    p[c] = ((p[c] as u16 + 2 * 255) / 3) as u8;
                }
            }
        }
        self.page = Some(base);
    }
    pub(super) fn invalidate(&mut self) {
        self.atlas = None;
    }
    pub(super) fn open(&self) -> bool {
        self.open
    }
    pub(in crate::rendering::gpu_prim) fn texture(&self) -> &GpuTexture {
        self.atlas
            .as_ref()
            .expect("interface draw requires its atlas")
    }
    fn request_exit(&mut self) -> bool {
        if !self.open {
            return true;
        }
        if self.exit != Exit::Idle {
            return false;
        }
        self.exit = Exit::Requested;
        self.reset = ResetDialog::default();
        self.cursor = None;
        self.escape = false;
        self.cue = None;
        true
    }
    fn pauses_vm(&self) -> bool {
        self.open && self.exit == Exit::Idle
    }

    fn sync_exit(&mut self, locked: bool) {
        // ExitMode(0) can be consumed several frames before ExitMode(3).
        // Only "No" unlocks with ExitMode(4), before the fade-out finishes.
        self.exit = match (self.exit, locked) {
            (Exit::Requested, true) => Exit::Script,
            (Exit::Script, false) => Exit::Cancelling,
            (state, _) => state,
        };
    }
    fn set_modal(&mut self, active: bool) {
        self.modal = active;
        if active {
            self.open &= self.exit != Exit::Idle;
            self.reset = ResetDialog::default();
            self.cursor = None;
            self.escape = false;
        } else if self.exit == Exit::Cancelling {
            self.exit = Exit::Idle;
        }
    }

    fn hover(&self) -> Option<Action> {
        if self.modal || self.exit != Exit::Idle {
            return None;
        }
        let p = self.cursor?;
        if self.reset.active() {
            return [true, false]
                .into_iter()
                .find(|&yes| self.reset.pending && answer_rect(yes).has(p))
                .map(Action::Answer);
        }
        hit(p, self.open)
    }
    fn apply(&mut self, action: Action) {
        let old = self.settings;
        self.settings.change(action);
        if self.settings != old || self.save_error {
            self.invalidate();
            if let Some(path) = &self.path {
                self.save_error = std::fs::write(path, self.settings.encode()).is_err();
            }
        }
    }
    fn answer_reset(&mut self, yes: bool) {
        self.reset.pending = false;
        self.cue = Some(if yes { Cue::Confirm } else { Cue::Cancel });
        if yes {
            self.apply(Action::Reset);
        }
    }
    fn back(&mut self) {
        if self.reset.pending {
            self.answer_reset(false);
        } else {
            self.returning.arm();
            self.open = false;
            self.cue = Some(Cue::Cancel);
        }
    }
    fn press(&mut self, button: MouseButton) -> bool {
        if !self.visible || self.modal {
            return false;
        }
        let action = self.hover();
        if !self.open && !(button == MouseButton::Left && action == Some(Action::Tab)) {
            return false;
        }
        if button == MouseButton::Left && action == Some(Action::Native) {
            self.open = false;
            return false;
        }
        if !self.held.contains(&button) {
            self.held.push(button)
        }
        if self.exit != Exit::Idle || (self.reset.active() && !self.reset.pending) {
            return true;
        }
        match (button, action) {
            (MouseButton::Left, Some(Action::Tab)) if !self.open => {
                self.open = true;
                self.cue = Some(Cue::Click);
            }
            (MouseButton::Right, _) | (MouseButton::Left, Some(Action::Back)) => self.back(),
            (MouseButton::Left, Some(Action::Reset)) => {
                self.reset.pending = true;
                self.cue = Some(Cue::Click);
            }
            (MouseButton::Left, Some(Action::Answer(yes))) => self.answer_reset(yes),
            (MouseButton::Left, Some(a @ Action::Choice(i, on)))
                if !disabled(self.settings, i, on) =>
            {
                self.cue = Some(Cue::Click);
                self.apply(a);
            }
            (MouseButton::Left, None)
                if !self.reset.pending
                    && self.cursor.is_some_and(|p| {
                        ROWS[..2].iter().any(|&row| {
                            [false, true]
                                .into_iter()
                                .any(|right| pair(column(2), row, right, 125).has(p))
                        })
                    }) =>
            {
                self.cue = Some(Cue::Click)
            }
            _ => {}
        }
        true
    }

    fn key(&mut self, key: &Key, pressed: bool, repeat: bool) -> bool {
        // Ctrl must reach the native input manager on both edges, including
        // before the dialog appears and after it has been removed.
        if self.modal || matches!(key, Key::Named(NamedKey::Control)) {
            return false;
        }
        let escape = matches!(key, Key::Named(NamedKey::Escape));
        if escape && !pressed && self.escape {
            self.escape = false;
            return true;
        }
        if !self.open {
            return false;
        }
        if self.exit != Exit::Idle || (self.reset.active() && !self.reset.pending) {
            return pressed;
        }
        if escape && pressed && !repeat {
            self.escape = true;
            self.back();
        } else if self.reset.pending
            && pressed
            && !repeat
            && matches!(key, Key::Named(NamedKey::Enter))
        {
            self.answer_reset(true);
        }
        pressed
    }
    fn input(&mut self, event: &WindowEvent, pos: (i32, i32), inside: bool) -> bool {
        self.cursor = inside.then_some(pos);
        match event {
            WindowEvent::Focused(false) => {
                self.held.clear();
                self.escape = false;
                self.cursor = None;
                false
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                false
            }
            WindowEvent::MouseInput { button, state, .. } if !state.is_pressed() => {
                if let Some(i) = self.held.iter().position(|b| b == button) {
                    self.held.swap_remove(i);
                    return true;
                }
                false
            }
            WindowEvent::MouseInput { button, .. } if inside => self.press(*button),
            WindowEvent::KeyboardInput { event, .. } => {
                self.key(&event.logical_key, event.state.is_pressed(), event.repeat)
            }
            WindowEvent::MouseWheel { .. } => self.open && !self.modal,
            _ => false,
        }
    }
}

const LABELS: [[&str; 6]; 2] = [
    [
        "界面字体跟随正文",
        "界面字号跟随正文",
        "独立界面字号",
        "自动适应按钮宽度",
        "缺字自动回退",
        "保留标题菜单艺术字",
    ],
    [
        "本文と同じフォント",
        "本文と同じ文字サイズ",
        "画面の文字サイズ",
        "ボタン幅に合わせる",
        "代替フォントを使う",
        "タイトルの飾り文字",
    ],
];
const HEADINGS: [[&str; 4]; 2] = [
    ["字体设置", "字号设置", "效果预览", "菜单样式"],
    ["フォント", "文字サイズ", "プレビュー", "表示形式"],
];
const NOTES: [[[&str; 2]; 6]; 2] = [
    [
        ["更换正文字体时，菜单和按钮", "也使用相同的字体。"],
        ["开启后随正文一起缩放。", "关闭后恢复独立设置的字号。"],
        ["每次调整 5%。", "可选范围为 70%～150%。"],
        ["文字过长时自动缩小字号，", "使文字完整显示在按钮内。"],
        ["当前字体缺少汉字时，", "用备用字体补齐。"],
        ["保留英文艺术字，下方小字", "使用当前界面字体。"],
    ],
    [
        [
            "本文のフォントを変更すると、",
            "メニューやボタンにも反映します。",
        ],
        [
            "本文と同じ倍率で表示します。",
            "オフで個別の設定に戻ります。",
        ],
        ["5% ずつ変更できます。", "設定範囲は 70%～150% です。"],
        ["文字が長いときは縮小して、", "ボタンの幅に収めます。"],
        ["表示できない文字を", "別のフォントで補います。"],
        ["タイトルの英字を残し、", "下の文字に設定を反映します。"],
    ],
];
const HELP:[[&str;8];2]=[
    ["在音量与文本设置中更换正文字体，界面也会更新。关闭后使用固定字体。",
     "开启后，界面字号随 Alt + ↑ / ↓ 调整。关闭后恢复独立字号。",
     "关闭字号跟随后，每次可调整 5%，范围为 70% 至 150%。控件高度会限制实际字号。",
     "对比「效果预览」里的长按钮。关闭自动适应后，超出按钮的文字会被裁切。",
     "当前字体不含某个字时，尝试其他字体。本页的操作文字始终保留缺字回退。",
     "开启时保留英文艺术字，下方中文跟随界面字体和字号。关闭后只显示中文。",
     "设置自动保存。按 Esc 或单击右键返回原设置页。恢复默认只重置本页。","这里只预览按钮和文字的显示效果。点击不会存档、读档或切换画面。"],
    ["音量・メッセージの設定で選んだフォントを使います。オフにすると固定フォントを使います。",
     "オンにすると Alt + ↑ / ↓ で本文と一緒に変更できます。オフで個別設定に戻ります。",
     "本文との連動をオフにすると、70% から 150% まで 5% ずつ変更できます。",
     "プレビューの長いボタンで確認できます。オフでは文字が切れることがあります。",
     "表示できない文字を別のフォントで補います。このページの操作項目には常に適用されます。",
     "英字の下の文字にフォントとサイズを反映します。オフにすると日本語のみで表示します。",
     "設定は自動保存されます。Esc または右クリックで戻ります。初期化はこのページのみに適用されます。","表示例です。クリックしてもセーブ、ロード、画面の切り替えは行われません。"]
];

#[derive(Clone, Copy)]
struct Controls<'a> {
    fonts: &'a FontFallbackSet,
    style: Settings,
}
impl Controls<'_> {
    // A small dark edge keeps the notes legible over the sunlit petals.
    fn caption(self, img: &mut RgbaImage, x: i32, y: i32, width: i32, text: &str, size: i32) {
        for (offset, ink) in [(1, DARK), (0, WHITE)] {
            Label::new("", x + offset, y + offset, width, size, ink, false)
                .within_height(size + 4)
                .styled(self.fonts, img, self.style, text);
        }
    }
    fn word(self, img: &mut RgbaImage, r: Rect, text: &str, size: i32, color: Rgba<u8>) {
        Label::new("", r.0 + 3, r.1 + r.3 / 2, r.2 - 6, size, color, true)
            .within_height(r.3 - 4)
            .styled(self.fonts, img, self.style, text);
    }
}
// OPTION button columns: normal, hovered (tan), selected (white).
// Hover sprites share a strip below the visible page and need no rasterization
// on pointer movement.
const HOT_Y: i32 = 750;
const HELP_WIDTH: i32 = 880;
fn hover_uv(r: Rect) -> (i32, i32) {
    match r {
        RESET => (230, 720),
        BACK => (390, 720),
        _ => (r.0, HOT_Y + if r.1 == row(4) + 20 { 30 } else { 0 }),
    }
}
fn draw_button(
    img: &mut RgbaImage,
    parts: &RgbaImage,
    controls: Controls<'_>,
    r: Rect,
    text: &str,
    selected: bool,
    disabled: bool,
) {
    let Rect(x, y, w, h) = r;
    let (src_w, v) = match w {
        150 => (150, 60),
        125 => (125, 88),
        60 => (93, 178),
        _ => unreachable!(),
    };
    let (u, v_hot) = hover_uv(r);
    let resting = if selected { 2 } else { 0 };
    for (state, x, top) in [(resting, x, y), (1, u, v_hot)] {
        let tile =
            image::imageops::crop_imm(parts, (state * src_w) as u32, v, src_w as u32, h as u32);
        let sprite = image::imageops::resize(
            &*tile,
            (2 * w) as u32,
            (2 * h) as u32,
            image::imageops::FilterType::Nearest,
        );
        image::imageops::overlay(img, &sprite, (x * 2).into(), (top * 2).into());
        let ink = if disabled {
            Rgba([176, 169, 164, 255])
        } else if state == 0 {
            WHITE
        } else {
            DARK
        };
        controls.word(img, Rect(x, top, w, h), text, 16, ink);
    }
}

fn draw_tab(img: &mut RgbaImage, parts: &RgbaImage, controls: Controls<'_>, text: &str, y: i32) {
    // Preserve both rounded ends of the original 205px tab. The gap in
    // Sakura's bar fits its caption but not an additional full-sized icon.
    for state in 0..3 {
        let x = state * TAB.2;
        for j in 0..TAB.3 * 2 {
            for i in 0..TAB.2 * 2 {
                let col = i / 2;
                let u = if col < 3 {
                    col
                } else if col >= TAB.2 - 3 {
                    205 - TAB.2 + col
                } else {
                    5
                };
                img[((x * 2 + i) as u32, (y * 2 + j) as u32)] =
                    parts[((state * 205 + u) as u32, (j / 2) as u32)];
            }
        }
        controls.word(
            img,
            Rect(x, y, TAB.2, TAB.3),
            text,
            14,
            if state == 0 { WHITE } else { DARK },
        );
    }
}

fn atlas(options: &Options, open: bool) -> Option<DynamicImage> {
    let lang = options.lang?;
    let jp = lang == Language::Japanese;
    let t = jp as usize;
    let s = options.tab.settings.effective();
    let faces = options.faces(s)?;
    let controls = Controls {
        fonts: faces,
        style: s.controls(),
    };
    let parts = options.tab.parts.as_ref()?;
    let tab = if jp { "表示設定" } else { "界面设置" };
    if !open {
        let mut img = RgbaImage::new(420, 40);
        draw_tab(&mut img, parts, controls, tab, 0);
        return Some(DynamicImage::ImageRgba8(img));
    }
    let mut img = RgbaImage::new(2560, 2580);
    let bg = image::imageops::resize(
        options.tab.page.as_ref()?,
        2560,
        1440,
        image::imageops::FilterType::Nearest,
    );
    image::imageops::replace(&mut img, &bg, 0, 0);
    fixed::options(options.tab.page.as_ref()?, &mut img, false);
    for y in ROWS {
        for col in 0..4 {
            symbols::blossom(&mut img, (column(col) + 10) as u32, y as u32);
        }
    }
    // The page quad begins at y=50. Reuse the unused top rows for the
    // original tab sprites, so their labels preview changes before close.
    let strip = image::imageops::crop_imm(parts, 0, 0, 1230, 40);
    let header = image::imageops::resize(&*strip, 2460, 80, image::imageops::FilterType::Nearest);
    image::imageops::replace(&mut img, &header, 0, 0);
    symbols::paint_header(&mut img, true);
    for label in &options.tab.header {
        label.paint(faces, &mut img, controls.style);
    }
    paint_subtitle(&mut img, lang, faces, controls.style);
    controls.word(&mut img, Rect(78, 577, 54, 26), "HELP", 13, DARK);
    for (col, heading) in HEADINGS[t].iter().enumerate() {
        controls.caption(
            &mut img,
            column(col) - 6,
            73,
            if col == 3 { 130 } else { WIDTH },
            heading,
            19,
        );
    }
    draw_tab(&mut img, parts, controls, tab, 720);
    draw_button(&mut img, parts, controls, RESET, lang.reset(), false, false);
    draw_button(
        &mut img,
        parts,
        controls,
        BACK,
        if jp { "戻る" } else { "返回" },
        false,
        false,
    );
    let on = [
        s.follow_font,
        s.follow_size,
        false,
        s.fit,
        s.fallback,
        s.keep_art,
    ];
    for i in 0..6 {
        let x = setting_x(i);
        controls.caption(&mut img, x + 20, row(i), WIDTH - 20, LABELS[t][i], 16);
        for (line, note) in NOTES[t][i].iter().enumerate() {
            controls.caption(&mut img, x, row(i) + 75 + line as i32 * 21, WIDTH, note, 14);
        }
        for yes in [false, true] {
            let value = if i == 2 {
                ["−", "＋"]
            } else if jp {
                ["いいえ", "はい"]
            } else {
                ["否", "是"]
            };
            draw_button(
                &mut img,
                parts,
                controls,
                choice(i, yes),
                value[yes as usize],
                i != 2 && on[i] == yes,
                disabled(s, i, yes),
            );
        }
    }
    let Rect(x, y, w, h) = choice(2, false);
    controls.word(
        &mut img,
        Rect(x + w, y, WIDTH - 2 * w, h),
        &format!("{}%", s.percent),
        17,
        WHITE,
    );

    let captions = if jp {
        [
            "現在のフォント",
            "文字サイズの例",
            "文章の例",
            "タイトルの例",
        ]
    } else {
        ["当前字体", "字号预览", "文字预览", "标题预览"]
    };
    for (i, text) in captions.into_iter().enumerate() {
        controls.caption(&mut img, column(i) + 20, ROWS[2], WIDTH - 20, text, 16);
    }
    let name = if s.follow_font {
        options.font.as_ref()?.1.as_str()
    } else {
        options.fixed_name.as_str()
    };
    let mut field = image::imageops::resize(
        options.tab.name_field.as_ref()?,
        (WIDTH * 2) as u32,
        60,
        image::imageops::FilterType::Nearest,
    );
    for (x, y, p) in field.enumerate_pixels_mut() {
        if x == 0 || x == (WIDTH * 2 - 1) as u32 || y == 0 || y == 59 {
            *p = WHITE;
        }
    }
    image::imageops::overlay(&mut img, &field, (2 * column(0)) as i64, 870);
    controls.caption(&mut img, column(0) + 6, 450, WIDTH - 12, name, 15);
    let location = if jp {
        format!("「{}」で", lang.tabs()[1])
    } else {
        format!("在「{}」中", lang.tabs()[1])
    };
    controls.caption(&mut img, column(0), 495, WIDTH, &location, 14);
    controls.caption(
        &mut img,
        column(0),
        516,
        WIDTH,
        if jp {
            "本文のフォントを変更できます。"
        } else {
            "更换正文字体。"
        },
        14,
    );
    let sample = if jp {
        "さくら  Aa  123"
    } else {
        "樱花  Aa  123"
    };
    Label::new(sample, column(1), 482, WIDTH, 25, WHITE, true)
        .within_height(65)
        .paint(faces, &mut img, s);

    // Reference buttons are painted into the sheet. They never register
    // as actions or use the hover atlas of the interactive controls.
    let samples = if jp {
        [
            ("ボタンの例", ["セーブ", "ロード"]),
            ("長い文字の例", ["前の選択肢に戻る", "タイトルに戻る"]),
        ]
    } else {
        [
            ("按钮文字", ["保存存档", "读取存档"]),
            ("长文字预览", ["返回上一个选项", "返回标题画面"]),
        ]
    };
    for (line, (caption, buttons)) in samples.into_iter().enumerate() {
        let x = column(2);
        let y = ROWS[line];
        controls.caption(&mut img, x + 20, y, WIDTH - 20, caption, 16);
        for (index, text) in buttons.into_iter().enumerate() {
            let Rect(bx, by, bw, bh) = pair(x, y, index == 1, 125);
            let selected = index != line;
            let tile =
                image::imageops::crop_imm(parts, if selected { 250 } else { 0 }, 88, 125, 30);
            let sprite =
                image::imageops::resize(&*tile, 250, 60, image::imageops::FilterType::Nearest);
            image::imageops::overlay(&mut img, &sprite, (bx * 2).into(), (by * 2).into());
            Label::new(
                text,
                bx + 5,
                by + bh / 2,
                bw - 10,
                16,
                if selected { DARK } else { WHITE },
                true,
            )
            .within_height(24)
            .paint(faces, &mut img, s);
        }
    }
    controls.caption(
        &mut img,
        column(2),
        445,
        WIDTH,
        if jp {
            "選択中のフォントとサイズで表示します。"
        } else {
            "界面文字将使用当前字体和字号。"
        },
        14,
    );
    let lines = if jp {
        ["桜の花びらが舞う。", "見上げれば、満天の星。"]
    } else {
        ["樱花纷落，夜色渐深。", "抬头望去，繁星满天。"]
    };
    for (line, text) in lines.into_iter().enumerate() {
        Label::new(
            text,
            PREVIEW.0 + 7,
            PREVIEW.1 + 21 + line as i32 * 32,
            WIDTH - 14,
            17,
            WHITE,
            false,
        )
        .within_height(29)
        .paint(faces, &mut img, s);
    }
    if let Some(art) = options
        .title
        .as_ref()
        .and_then(|src| title::Page::Main(1, 0).render(src, lang, faces, s))
    {
        image::imageops::overlay(
            &mut img,
            &art,
            (column(3) * 2 + WIDTH) as i64 - art.width() as i64 / 2,
            965 - art.height() as i64 / 2,
        );
    } else {
        Label::new(
            if jp { "続きから" } else { "继续游戏" },
            column(3),
            482,
            WIDTH,
            26,
            WHITE,
            true,
        )
        .within_height(65)
        .paint(faces, &mut img, s);
    }
    // Match the two-line HELP layout: heading alongside the badge, then
    // its explanation. Hints are selected by UV just like the buttons.
    for (i, hint) in HELP[t].iter().enumerate() {
        let y = 810 + i as i32 * 44;
        let caption = if options.tab.save_error {
            if jp {
                "設定を保存できませんでした"
            } else {
                "界面设置未能写入文件"
            }
        } else {
            if i == 7 {
                HEADINGS[t][2]
            } else {
                LABELS[t].get(i).copied().unwrap_or(tab)
            }
        };
        Label::new(caption, 0, y + 10, HELP_WIDTH, 17, WHITE, false)
            .within_height(20)
            .paint(faces, &mut img, controls.style);
        Label::new(hint, 0, y + 32, HELP_WIDTH, 16, WHITE, false)
            .within_height(20)
            .paint(faces, &mut img, controls.style);
    }
    // Pack the reset dialog once with the page. Animation and hover only
    // change vertices, so no texture is rebuilt for individual frames.
    let mut panel = if let Some(bg) = &options.tab.panel {
        let panel = fixed::panel(bg);
        if panel.dimensions() == (840, 244) {
            panel
        } else {
            image::imageops::resize(&panel, 840, 244, image::imageops::FilterType::CatmullRom)
        }
    } else {
        RgbaImage::from_pixel(840, 244, Rgba([41, 24, 16, 220]))
    };
    let (question, scope) = if jp {
        (
            "表示設定を初期化しますか？",
            "このページの設定のみ初期化します。",
        )
    } else {
        ("要恢复默认设置吗？", "仅恢复本页的界面设置")
    };
    Label::new(question, 10, 26, 400, 22, WHITE, true)
        .within_height(30)
        .paint(faces, &mut panel, controls.style);
    Label::new(scope, 10, 106, 400, 12, WHITE, true)
        .within_height(18)
        .paint(faces, &mut panel, controls.style);
    image::imageops::replace(&mut img, &panel, 0, i64::from(PANEL_UV * 2));
    for yes in [true, false] {
        for hot in [true, false] {
            let mut answer = RgbaImage::new(292, 70);
            dialog::draw_answer(&mut answer, yes, hot, lang, faces, controls.style);
            image::imageops::replace(
                &mut img,
                &answer,
                i64::from(answer_uv(yes, hot) * 2),
                i64::from(PANEL_UV * 2),
            );
        }
    }
    Some(DynamicImage::ImageRgba8(img))
}

fn answer_uv(yes: bool, hot: bool) -> i32 {
    430 + 150 * (i32::from(yes) * 2 + i32::from(hot))
}

impl GpuPrimRenderer {
    pub(crate) fn request_interface_exit(&mut self) -> bool {
        self.options.tab.request_exit()
    }
    pub(crate) fn advance_interface(&mut self, ms: u64) -> bool {
        let tab = &mut self.options.tab;
        tab.returning.tick(ms);
        tab.reset.advance(ms);
        tab.pauses_vm()
    }
    pub(crate) fn sync_interface_state(&mut self, game: &mut GameData) {
        let tab = &mut self.options.tab;
        tab.sync_exit(game.get_lock_scripter());
        if let Some(cue) = tab.cue.take() {
            if let Err(e) = game.se_player.play_system_cue(cue.path(), &game.vfs) {
                log::warn!("Interface sound failed: {e}");
            }
        }
    }
    pub(crate) fn interface_open(&self) -> bool {
        self.options.tab.open
    }
    pub(crate) fn interface_input(
        &mut self,
        e: &WindowEvent,
        pos: (i32, i32),
        inside: bool,
    ) -> bool {
        let tab = &mut self.options.tab;
        if inside
            && !tab.open
            && !tab.modal
            && tab.exit == Exit::Idle
            && matches!(
                e,
                WindowEvent::MouseInput {
                    button: MouseButton::Right,
                    state: winit::event::ElementState::Pressed,
                    ..
                }
            )
        {
            tab.returning.arm();
        }
        if matches!(e, WindowEvent::Focused(false)) {
            tab.returning.armed_ms = None;
        }
        tab.input(e, pos, inside)
    }

    pub(in crate::rendering::gpu_prim) fn menu_return_layer(&mut self, motion: &MotionManager) {
        let tab = &mut self.options.tab;
        let page = if tab.open {
            Some(ReturnPage::Interface)
        } else if tab.visible {
            Some(ReturnPage::Options)
        } else {
            // Use the visible layer, not a loaded slot. The main album
            // can stay behind a section. BUSTSHOT is only 1262 px wide.
            let from_cg = matches!(
                tab.returning.current,
                Some(ReturnPage::GallerySection(0) | ReturnPage::Picture)
            );
            self.draws.iter().rev().find_map(|draw| {
                let DrawTextureKey::Graph(id) = draw.tex else {
                    return None;
                };
                let g = &motion.graphs()[id as usize];
                if g.get_width() < 1000
                    || g.get_height() < 700
                    || self.vertices[draw.vertex_range.start as usize].color.w <= 0.
                {
                    return None;
                }
                let path = g.get_texture_path();
                let name = path.rsplit(['/', '\\']).next()?;
                if from_cg
                    && path.split(['/', '\\']).any(|dir| {
                        dir.eq_ignore_ascii_case("graph_vis")
                            || dir.eq_ignore_ascii_case("graph_vish")
                    })
                {
                    return Some(ReturnPage::Picture);
                }
                if name.eq_ignore_ascii_case("a_top_s1") {
                    return Some(ReturnPage::Gallery);
                }
                if let Some(menus::Menu::Page(index)) = menus::Menu::identify(name) {
                    return Some(ReturnPage::GallerySection(index));
                }
                None
            })
        };
        let blocked = tab.modal || tab.exit != Exit::Idle || tab.reset.active();
        if let Some(alpha) = tab.returning.observe(page, blocked) {
            self.emit_sprite_vertices(
                Mat4::IDENTITY,
                1280.,
                720.,
                glam::Vec2::ZERO,
                glam::Vec2::ONE,
                Vec4::new(1., 1., 1., alpha),
                DrawTextureKey::MenuReturn,
                false,
            );
        }
    }

    pub(in crate::rendering::gpu_prim) fn capture_menu_return(
        &mut self,
        res: &GpuCommonResources,
        encoder: &mut wgpu::CommandEncoder,
        target: &RenderTarget,
    ) {
        let fade = &mut self.options.tab.returning;
        if (fade.armed_ms.is_some() || fade.elapsed.is_some()) && fade.frame.is_none() {
            let frame = RenderTarget::new(
                res,
                target.logical_size(),
                target.backing_size(),
                Some("Sakura return"),
            );
            target.encode_copy_to(encoder, &frame);
            fade.frame = Some(frame);
        }
    }

    pub(in crate::rendering::gpu_prim) fn menu_return_frame(&self) -> &RenderTarget {
        self.options
            .tab
            .returning
            .frame
            .as_ref()
            .expect("return captured before drawing")
    }

    // Recognize the drawn sheets, not graph slots that stay loaded during
    // transitions. Check all three native anchors so an unrelated overlay
    // cannot acquire a fourth tab just by loading opt_parts.
    fn option_header(
        &self,
        motion: &MotionManager,
    ) -> Option<([usize; NATIVE.len()], Option<usize>, Option<usize>)> {
        if self.options.lang.is_none() || self.virtual_size != (1280, 720) {
            return None;
        }
        let mut sheet = false;
        let mut anchors = [usize::MAX; NATIVE.len()];
        let mut modal = None;
        let mut exit_layer = None;
        for (n, draw) in self.draws.iter().enumerate() {
            // The original script stacks a full-screen tile, menu_byebye_bg,
            // and two copies of menu_byebye above the OPTION scene.
            if sheet && matches!(draw.tex, DrawTextureKey::White) && !draw.additive {
                let start = draw.vertex_range.start as usize;
                let a = self.vertices[start + 1].position;
                let b = self.vertices[start + 2].position;
                if a.x <= 0. && a.y <= 0. && b.x >= 1280. && b.y >= 720. {
                    exit_layer.get_or_insert(n);
                }
            }
            let DrawTextureKey::Graph(id) = draw.tex else {
                continue;
            };
            let graph = &motion.graphs()[id as usize];
            if !sheet && graph.get_width() != 1280 {
                continue;
            }
            let key = graph.get_texture_path().rsplit(['/', '\\']).next()?;
            let first = draw.vertex_range.start as usize;
            let a = self.vertices[first + 1];
            let b = self.vertices[first + 2];
            if ["opt_sheet1", "opt_sheet2", "opt_sheet3"]
                .iter()
                .any(|s| key.eq_ignore_ascii_case(s))
            {
                sheet = a.color.w >= 0.95 && graph.get_width() == 1280 && graph.get_height() == 720;
                anchors.fill(usize::MAX);
                modal = None;
                exit_layer = None;
            } else if sheet {
                if ["slf_load_bg", "slf_save_bg", "sys_bg"]
                    .iter()
                    .any(|s| key.eq_ignore_ascii_case(s))
                {
                    return None;
                }
                if ["menu_byebye", "menu_byebye_bg"]
                    .iter()
                    .any(|k| key.eq_ignore_ascii_case(k))
                {
                    exit_layer.get_or_insert(n);
                } else if matches!(
                    dialog::Sprite::identify(key),
                    Some(
                        dialog::Sprite::Panel
                            | dialog::Sprite::Question(..)
                            | dialog::Sprite::Answer(..)
                    )
                ) {
                    modal.get_or_insert(n);
                }
                if !key.eq_ignore_ascii_case("opt_parts")
                    || graph.get_width() != 1230
                    || graph.get_height() != 744
                    || a.color.w < 0.95
                {
                    continue;
                }
                let r = Rect(
                    a.position.x.round() as i32,
                    a.position.y.round() as i32,
                    (b.position.x - a.position.x).round() as i32,
                    (b.position.y - a.position.y).round() as i32,
                );
                if let Some(i) = NATIVE.iter().position(|&x| x == r) {
                    anchors[i] = n;
                }
            }
        }
        (!anchors[..3].contains(&usize::MAX)).then_some((anchors, modal, exit_layer))
    }

    // CONTINUE shares its controls with the in-game file screen. Only
    // switch to the matching hover cell in the current frame. Selected
    // banks, edit modes, clicks and the hit mask stay with the script.
    fn file_hover(&mut self, motion: &MotionManager) {
        let Some(cursor) = self.options.tab.cursor else {
            return;
        };
        if self.options.lang.is_none() || self.virtual_size != (1280, 720) {
            return;
        }
        let mut target = None;
        for draw in self.draws.iter().rev() {
            let DrawTextureKey::Graph(id) = draw.tex else {
                continue;
            };
            let graph = &motion.graphs()[id as usize];
            if !matches!(graph.get_width(), 900 | 1280 | 420 | 419) {
                continue;
            }
            let path = graph.get_texture_path();
            let key = path.rsplit(['/', '\\']).next().unwrap_or_default();
            if key.eq_ignore_ascii_case("menu_bg")
                || key.eq_ignore_ascii_case("sys_bg")
                || key
                    .get(..9)
                    .is_some_and(|k| k.eq_ignore_ascii_case("opt_sheet"))
            {
                return;
            }
            if key.eq_ignore_ascii_case("slf_load_bg") || key.eq_ignore_ascii_case("slf_save_bg") {
                if let Some((start, offset)) = target {
                    for vertex in &mut self.vertices[start..start + 6] {
                        vertex.texture_coordinate += offset / vec2(900., 712.);
                    }
                }
                return;
            }
            if target.is_some()
                || graph.get_width() != 900
                || graph.get_height() != 712
                || !key.eq_ignore_ascii_case("slf_prt_sheet")
                // Only the verified sheet is uploaded at double size.
                || self.graph_cache.get(&id).map(|g| g.texture.size()) != Some((1800, 1424))
                || draw.additive
            {
                continue;
            }
            let start = draw.vertex_range.start as usize;
            let a = self.vertices[start + 1];
            let b = self.vertices[start + 2];
            if a.color.w < 0.95 {
                continue;
            }
            let rect = Rect(
                a.position.x.round() as i32,
                a.position.y.round() as i32,
                (b.position.x - a.position.x).round() as i32,
                (b.position.y - a.position.y).round() as i32,
            );
            if !rect.has(cursor) {
                continue;
            }
            let origin = (a.texture_coordinate * vec2(900., 712.)).round();
            let offset = match (origin.x as i32, origin.y as i32, rect.2, rect.3) {
                (x, 432, 30, 25) if x < 720 && x % 30 == 0 => vec2(0., 50.),
                (x, 457, 30, 25) if x < 630 && x % 30 == 0 => vec2(0., 50.),
                (630, 457, 100, 25) => vec2(0., 50.),
                // Both normal and armed edit buttons have a white hover
                // cell. The armed set keeps its red, green or gold ink.
                (0 | 350, 612 | 632 | 652, 175, 20) => vec2(175., 0.),
                (0 | 450, 672 | 692, 150, 20) => vec2(150., 0.),
                _ => return,
            };
            target = Some((start, offset));
        }
    }

    fn interface_piece(&mut self, dst: Rect, u: i32, v: i32) {
        let (w, h) = self.options.tab.texture().size();
        let uv = |x: i32, y: i32| vec2(x as f32 * 2. / w as f32, y as f32 * 2. / h as f32);
        self.emit_sprite_vertices(
            Mat4::from_translation(Vec3::new(dst.0 as f32, dst.1 as f32, 0.)),
            dst.2 as f32,
            dst.3 as f32,
            uv(u, v),
            uv(u + dst.2, v + dst.3),
            Vec4::ONE,
            DrawTextureKey::Interface,
            false,
        );
    }

    fn draw_reset(&mut self, hover: Option<Action>) {
        let (alpha, scale) = self.options.tab.reset.transform();
        self.emit_sprite_vertices(
            Mat4::IDENTITY,
            1280.,
            720.,
            vec2(0.5, 0.5),
            vec2(0.5, 0.5),
            Vec4::new(0., 0., 0., 0.32 * alpha),
            DrawTextureKey::White,
            false,
        );
        let first = self.vertices.len();
        self.interface_piece(PANEL, 0, PANEL_UV);
        for yes in [true, false] {
            self.interface_piece(
                answer_rect(yes),
                answer_uv(yes, hover == Some(Action::Answer(yes))),
                PANEL_UV,
            );
        }
        for v in &mut self.vertices[first..] {
            v.position.y = 360. + (v.position.y - 360.) * scale;
            v.color.w *= alpha;
        }
    }

    pub(in crate::rendering::gpu_prim) fn interface_layer(
        &mut self,
        res: &GpuCommonResources,
        motion: &MotionManager,
    ) {
        let Some((anchors, modal, exit_layer)) = self.option_header(motion) else {
            self.file_hover(motion);
            let tab = &mut self.options.tab;
            tab.visible = false;
            tab.open = false;
            tab.modal = false;
            tab.exit = Exit::Idle;
            tab.reset = ResetDialog::default();
            tab.invalidate();
            return;
        };
        let tab = &mut self.options.tab;
        tab.set_modal(modal.is_some());
        let open = tab.open;
        let percent = tab.settings.effective().percent;
        if tab.atlas.is_none() || tab.full != open || tab.percent != percent {
            let Some(img) = atlas(&self.options, open) else {
                self.options.tab.open = false;
                self.options.tab.visible = false;
                return;
            };
            let tab = &mut self.options.tab;
            tab.atlas = Some(GpuTexture::new(res, &img, Some("Sakura interface")));
            tab.percent = percent;
            tab.full = open;
        }
        self.options.tab.visible = true;
        let before = self.draws.len();
        let hover = self.options.tab.hover();
        if open {
            // Keep the original positions and hit areas. Sample the draft
            // header in place of the last committed native OPTION texture.
            let (w, h) = self.options.tab.texture().size();
            let scale = vec2(2. / w as f32, 2. / h as f32);
            for (i, draw) in anchors.into_iter().enumerate() {
                if draw == usize::MAX {
                    continue;
                }
                let start = self.draws[draw].vertex_range.start as usize;
                let vertices = &mut self.vertices[start..start + 6];
                let hot = hover == Some(Action::Native)
                    && self.options.tab.cursor.is_some_and(|p| NATIVE[i].has(p));
                let (x, y, stride, _, _) = symbols::HEADER[i];
                let origin = vertices[1].texture_coordinate;
                let cell = vec2((x + if hot { stride } else { 0 }) as f32, y as f32);
                // The paused script cannot update SAVE/LOAD/EXIT. Keep
                // their own atlas, including the original localized icons.
                let scale = if i < 3 {
                    self.draws[draw].tex = DrawTextureKey::Interface;
                    scale
                } else {
                    vec2(1. / 1230., 1. / 744.)
                };
                for v in vertices {
                    let offset = (v.texture_coordinate - origin) * vec2(1230., 744.);
                    v.texture_coordinate = (cell + offset) * scale;
                }
            }
            self.interface_piece(Rect(0, 50, 1280, 670), 0, 50);
            let hint = match hover {
                Some(Action::Choice(i, _)) => i as i32,
                _ if !self.options.tab.reset.active()
                    && self
                        .options
                        .tab
                        .cursor
                        .is_some_and(|p| PREVIEW_COLUMN.has(p)) =>
                {
                    7
                }
                _ => 6,
            };
            self.interface_piece(Rect(148, 580, HELP_WIDTH, 44), 0, 810 + hint * 44);
            let highlight = match hover {
                Some(Action::Back) => Some(BACK),
                Some(Action::Reset) => Some(RESET),
                Some(Action::Choice(i, on))
                    if !disabled(self.options.tab.settings.effective(), i, on) =>
                {
                    Some(choice(i, on))
                }
                _ => None,
            };
            if let Some(r) = highlight {
                let (u, v) = hover_uv(r);
                self.interface_piece(r, u, v);
            }
        }
        self.interface_piece(
            TAB,
            if open {
                140
            } else if hover == Some(Action::Tab) {
                70
            } else {
                0
            },
            if open { 720 } else { 0 },
        );
        if open && self.options.tab.reset.elapsed != 0 {
            self.draw_reset(hover);
        }
        // Insert the entire extra page (not only the header tab) below the
        // script's dialog and the first fade frame, preserving draw order.
        let index = modal.unwrap_or(before).min(exit_layer.unwrap_or(before));
        if index < before {
            let added = self.draws.len() - before;
            self.draws[index..].rotate_right(added);
            if index < self.root0_draw_end {
                self.root0_draw_end += added;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn right_click_waits_for_navigation_and_never_fades_dialogs() {
        for src in [
            ReturnPage::Gallery,
            ReturnPage::GallerySection(0),
            ReturnPage::GallerySection(1),
            ReturnPage::GallerySection(2),
            ReturnPage::GallerySection(3),
            ReturnPage::GallerySection(4),
            ReturnPage::Picture,
            ReturnPage::Options,
            ReturnPage::Interface,
        ] {
            let mut fade = MenuReturn::default();
            assert_eq!(fade.observe(Some(src), false), None);
            fade.arm();
            fade.tick(16);
            assert_eq!(fade.observe(Some(src), false), None);
            let to = match src {
                ReturnPage::Interface => Some(ReturnPage::Options),
                ReturnPage::GallerySection(_) => Some(ReturnPage::Gallery),
                ReturnPage::Picture => Some(ReturnPage::GallerySection(0)),
                _ => None,
            };
            assert_eq!(fade.observe(to, false), Some(1.));
            for _ in 0..3 {
                fade.tick(50);
            }
            assert_eq!(fade.observe(to, false), Some(0.5));
            for _ in 0..3 {
                fade.tick(50);
            }
            assert_eq!(fade.observe(to, false), None);
            fade.observe(Some(src), false);
            fade.arm();
            assert_eq!(fade.observe(None, true), None);
            assert_eq!(fade.observe(None, false), None);
            fade.observe(Some(src), false);
            fade.arm();
            for _ in 0..16 {
                fade.tick(50);
            }
            assert_eq!(fade.observe(None, false), None);
        }
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn menu_return_gpu() {
        let dims = (1280, 720);
        let res = super::super::super::offscreen_resources(dims);
        let mut renderer = GpuPrimRenderer::new(res.clone(), dims);
        let target = RenderTarget::new(&res, dims, dims, None);
        let game = GameData::default();
        let draw = |renderer: &mut GpuPrimRenderer, bright: f32| {
            renderer.vertices.clear();
            renderer.draws.clear();
            renderer.emit_sprite_vertices(
                Mat4::IDENTITY,
                1280.,
                720.,
                glam::Vec2::ZERO,
                glam::Vec2::ONE,
                Vec4::new(bright, bright, bright, 1.),
                DrawTextureKey::White,
                false,
            );
            renderer.root0_draw_end = 1;
            renderer.menu_return_layer(&game.motion_manager);
            renderer.vb.write(&res.queue, &renderer.vertices);
            let mut enc = res.device.create_command_encoder(&Default::default());
            renderer.capture_prev_frame(&res, &mut enc, &target);
            for overlay in [false, true] {
                renderer.draw_reading_tree(&res, &mut enc, &target, overlay);
            }
            let read = target.encode_readback_rgba8(&res.device, &mut enc);
            res.queue.submit(Some(enc.finish()));
            read.map_to_rgba8(&res.device)[4 * (360 * 1280 + 640)]
        };
        renderer.options.tab.visible = true;
        renderer.options.tab.open = true;
        assert_eq!(draw(&mut renderer, 1.), 255);
        let right = WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            button: MouseButton::Right,
            state: winit::event::ElementState::Pressed,
        };
        assert!(renderer.interface_input(&right, (100, 100), true));
        assert!(!renderer.advance_interface(16));
        let mut pixels = vec![draw(&mut renderer, 0.)];
        for _ in 0..6 {
            assert!(!renderer.advance_interface(50));
            pixels.push(draw(&mut renderer, 0.));
        }
        println!("menu return samples {pixels:?}");
        assert_eq!((pixels[0], pixels[6]), (255, 0));
        assert!(pixels.windows(2).all(|pair| pair[0] > pair[1]));
        assert!(renderer.options.tab.returning.frame.is_none());
        // A script may first clear the old menu, then replace the sheet.
        // The fade must use the last frame before the click, even after
        // a long frame and a dark intermediate draw.
        assert_eq!(draw(&mut renderer, 1.), 255);
        assert!(!renderer.interface_input(&right, (100, 100), true));
        renderer.advance_interface(900);
        assert_eq!(draw(&mut renderer, 0.), 0);
        renderer.advance_interface(16);
        renderer.options.tab.visible = false;
        assert_eq!(draw(&mut renderer, 0.), 255);
        renderer.advance_interface(900);
        let next = draw(&mut renderer, 0.);
        assert!(next > 0 && next < 255);
    }

    #[test]
    fn reset_is_local_animated_and_cancellable() {
        let mut tab = Tab {
            visible: true,
            open: true,
            ..Default::default()
        };
        tab.settings.percent = 145;
        let previous = tab.settings;
        for cancel in 0..3 {
            tab.cursor = Some((RESET.0 + 3, RESET.1 + 3));
            assert!(tab.press(MouseButton::Left));
            assert_eq!(tab.cue.take(), Some(Cue::Click));
            assert!(tab.reset.pending && tab.pauses_vm());
            assert_eq!(tab.settings, previous);
            tab.reset.advance(65);
            let (a, s) = tab.reset.transform();
            assert_eq!(a, 0.5);
            assert!((s - 0.775).abs() < 0.001);
            tab.cursor = Some((300, 25));
            assert!(tab.press(MouseButton::Left));
            assert!(tab.reset.pending);
            match cancel {
                0 => assert!(tab.press(MouseButton::Right)),
                1 => {
                    assert!(tab.key(&Key::Named(NamedKey::Escape), true, false));
                    assert!(tab.key(&Key::Named(NamedKey::Escape), false, false));
                }
                _ => {
                    tab.cursor = Some((700, 365));
                    assert!(tab.press(MouseButton::Left));
                }
            }
            assert_eq!(tab.cue.take(), Some(Cue::Cancel));
            assert!(!tab.reset.pending);
            tab.reset.advance(32);
            assert!(tab.reset.active());
            assert!(tab.press(MouseButton::Right));
            assert!(tab.open);
            tab.reset.advance(33);
            assert!(!tab.reset.active());
            assert_eq!(tab.settings, previous);
        }
        tab.cursor = Some((RESET.0 + 3, RESET.1 + 3));
        tab.press(MouseButton::Left);
        tab.reset.advance(500);
        assert_eq!(tab.reset.transform(), (1., 1.));
        tab.cursor = Some((550, 365));
        tab.press(MouseButton::Left);
        assert_eq!(tab.cue.take(), Some(Cue::Confirm));
        assert_eq!(tab.settings, Settings::default());
        assert!(tab.open);
    }

    #[test]
    fn exit_keeps_running_until_native_cancellation_finishes() {
        let mut tab = Tab {
            visible: true,
            open: true,
            ..Default::default()
        };
        let ctrl = Key::Named(NamedKey::Control);
        let check_ctrl = |t: &mut Tab| {
            for (pressed, repeat) in [(true, false), (true, true), (false, false)] {
                assert!(!t.key(&ctrl, pressed, repeat));
            }
        };
        check_ctrl(&mut tab);
        tab.reset.pending = true;
        tab.reset.advance(80);
        assert!(tab.request_exit());
        assert!(!tab.request_exit());
        assert!(!tab.reset.active());
        for _ in 0..3 {
            tab.sync_exit(false);
            assert!(!tab.pauses_vm());
        }
        check_ctrl(&mut tab);
        tab.sync_exit(true);
        tab.set_modal(true);
        assert!(tab.open && !tab.pauses_vm());
        assert!(!tab.press(MouseButton::Left));
        assert!(!tab.key(&Key::Named(NamedKey::Escape), true, false));
        check_ctrl(&mut tab);
        tab.sync_exit(false);
        tab.set_modal(true);
        assert!(tab.open && !tab.pauses_vm());
        tab.set_modal(false);
        assert!(tab.pauses_vm());
        assert!(tab.request_exit());
        tab.sync_exit(true);
        tab.set_modal(true);
        tab.set_modal(false);
        for _ in 0..5 {
            tab.sync_exit(true);
            assert!(!tab.pauses_vm());
            check_ctrl(&mut tab);
            assert!(tab.press(MouseButton::Right));
            assert!(tab.open);
        }
    }

    #[test]
    fn interface_uses_loaded_system_sounds_and_game_volume() {
        use crate::host_api::{AudioParams, AudioStreamId};
        use crate::rfvp_audio::{AudioBackend, AudioManager, SoundSource, Tween};
        use crate::subsystem::resources::vfs::Vfs;
        use std::sync::{Arc, Mutex};
        #[derive(Default)]
        struct Probe(Arc<Mutex<Vec<(u32, f32)>>>);
        impl AudioBackend for Probe {
            fn load(&self, _: AudioStreamId, _: &SoundSource, _: &Vfs) -> anyhow::Result<()> {
                Ok(())
            }
            fn unload(&self, _: AudioStreamId) {}
            fn play(
                &self,
                id: AudioStreamId,
                params: AudioParams,
                _: Tween,
                _: &Vfs,
            ) -> anyhow::Result<()> {
                self.0.lock().unwrap().push((id.0, params.volume));
                Ok(())
            }
            fn set_params(&self, _: AudioStreamId, _: AudioParams, _: Tween) {}
            fn stop(&self, _: AudioStreamId, _: Tween) {}
            fn is_playing(&self, _: AudioStreamId) -> bool {
                false
            }
            fn set_master_volume(&self, _: f32) {}
        }
        let probe = Probe::default();
        let played = probe.0.clone();
        let audio = AudioManager::with_backend(Box::new(probe));
        let mut se = crate::audio_player::SePlayer::new(Arc::new(audio));
        let vfs = Vfs::default();
        se.load_named(52, "voice/123", &vfs).unwrap();
        se.play_system_cue(Cue::Click.path(), &vfs).unwrap();
        assert!(played.lock().unwrap().is_empty());
        for (slot, path) in [(34, "se_sys/003"), (30, "se_sys/002"), (27, "se_sys/005")] {
            se.load_named(slot, path, &vfs).unwrap();
        }
        for (cue, volume) in [(Cue::Click, 0.5), (Cue::Confirm, 0.25), (Cue::Cancel, 0.)] {
            se.set_type_volume(4, volume, Tween::default());
            se.play_system_cue(cue.path(), &vfs).unwrap();
        }
        se.unload(34, Tween::default());
        se.play_system_cue(Cue::Click.path(), &vfs).unwrap();
        let result = played.lock().unwrap();
        assert_eq!(result.len(), 3);
        assert_eq!(result[0].0, result[1].0 + 4);
        assert_eq!(result[1].0, result[2].0 + 3);
        assert_eq!([result[0].1, result[1].1, result[2].1], [0.5, 0.25, 0.]);
    }

    #[test]
    fn scale_and_serialization() {
        let mut s = Settings::parse(
            "percent=135\nfit=false\nfallback=false\nkeep_art=false\nfollow_font=false",
        );
        s.change(Action::Choice(1, true));
        s.change(Action::Choice(2, false));
        assert_eq!(s.percent, 135);
        assert_eq!(s.effective().percent, reading().0);
        assert_eq!(Settings::parse(&s.encode()), s);
        s.change(Action::Choice(1, false));
        assert_eq!(s.effective().percent, 135);
        for (inc, bound) in [(true, 150), (false, 70)] {
            for _ in 0..20 {
                s.change(Action::Choice(2, inc));
            }
            assert_eq!(s.percent, bound);
        }
        s.change(Action::Reset);
        assert_eq!(s, Settings::default());
        assert_eq!(Settings::parse("percent=255\nfollow_font=bad"), s);
    }

    #[test]
    fn controls_remain_readable_without_changing_stored_preferences() {
        for (percent, expected) in [(70, 90), (95, 95), (150, 112)] {
            let s = Settings {
                percent,
                fit: false,
                fallback: false,
                ..Settings::default()
            };
            let controls = s.controls();
            assert!(controls.fit && controls.fallback);
            assert_eq!(controls.percent, expected);
            assert_eq!(s.effective(), s);
            assert_eq!(Settings::parse(&s.encode()), s);
        }
    }

    #[test]
    fn tab_does_not_steal_script_clicks() {
        let mut tab = Tab {
            visible: true,
            ..Default::default()
        };
        tab.cursor = Some((715, 25));
        tab.modal = true;
        assert!(!tab.press(MouseButton::Left));
        tab.modal = false;
        assert!(tab.press(MouseButton::Left));
        assert!(tab.open);
        for i in 0..6 {
            for on in [false, true] {
                let Rect(x, y, w, h) = choice(i, on);
                assert_eq!(
                    hit((x + w / 2, y + h / 2), true),
                    Some(Action::Choice(i, on))
                );
            }
        }
        for row in &ROWS[..2] {
            for right in [false, true] {
                let Rect(x, y, ..) = pair(column(2), *row, right, 125);
                let point = (x + 60, y + 15);
                assert!(PREVIEW_COLUMN.has(point));
                assert_eq!(hit(point, true), None);
                tab.cursor = Some(point);
                assert!(tab.press(MouseButton::Left));
                assert!(tab.open);
                assert_eq!(tab.settings, Settings::default());
            }
        }
        tab.cursor = Some((200, 460));
        assert!(tab.press(MouseButton::Left));
        assert_eq!(tab.settings, Settings::default());
        tab.cursor = Some((300, 25));
        assert!(!tab.press(MouseButton::Left));
        assert!(!tab.open);
        tab.cursor = None;
        assert!(!tab.press(MouseButton::Left));
        tab.open = true;
        assert!(tab.press(MouseButton::Right));
        assert!(!tab.open);
        for r in NATIVE {
            assert!(!r.has((TAB.0, TAB.1)) && !r.has((TAB.0 + TAB.2 - 1, TAB.1)));
        }
    }

    #[test]
    fn titles_match_only_known_frames() {
        assert_eq!(
            title::Page::identify("graph\\TITLE_OPTION15"),
            Some(title::Page::Main(3, 15))
        );
        for path in [
            "graph/title_logo1",
            "graph/title_option16",
            "graph/title_option01",
            "graph/slf_prt_sheet",
            "graph/a_top_s1",
            "graph/other",
            "graph/title_bg1_A",
        ] {
            assert!(title::Page::identify(path).is_none());
        }
    }

    #[test]
    #[ignore = "requires local OPTION fixtures and GPU"]
    fn interface_gpu() {
        let root = PathBuf::from(std::env::var_os("SAKURA_OPTION_FIXTURES").unwrap());
        let dims = (1280, 720);
        let res = super::super::super::offscreen_resources((2560, 1440));
        let mut game = GameData::default();
        let windir = PathBuf::from(std::env::var_os("WINDIR").unwrap());
        for filename in ["msyh.ttc", "simkai.ttf"] {
            let id = game
                .fontface_manager
                .add_font_file(&windir.join("Fonts").join(filename))
                .unwrap();
            let name = game.fontface_manager.get_font_name(id).unwrap();
            game.fontface_manager.set_current_font_name(&name);
            game.fontface_manager.set_system_fontface_id(id);
        }
        for dir in std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
        {
            if !dir.path().join("opt_sheet3.nvsg").exists() {
                continue;
            }
            let mut renderer = GpuPrimRenderer::new(res.clone(), dims);
            for (id, key) in [
                "opt_sheet1",
                "opt_parts",
                "opt_sheet3",
                "menu_init_mes",
                "opt_sheet2",
            ]
            .iter()
            .enumerate()
            {
                let name = if id == 3 { "opt_parts" } else { key };
                let data = std::fs::read(dir.path().join(format!("{name}.nvsg"))).unwrap();
                let path = format!("graph/{key}");
                game.vfs.add_loose_file(&path, data.clone());
                game.motion_manager
                    .load_graph(id as u16, &path, data)
                    .unwrap();
            }
            if let Ok(bytes) = std::fs::read(dir.path().join("title_continue.art")) {
                game.vfs.add_loose_file("graph/title_continue", bytes);
            }
            for (slot, key) in [(5, "menu_bg"), (6, "menu_byebye_bg"), (7, "menu_byebye")] {
                let bytes = std::fs::read(dir.path().join(format!("{key}.art"))).unwrap();
                let path = format!("graph/{key}");
                game.vfs.add_loose_file(&path, bytes.clone());
                game.motion_manager.load_graph(slot, &path, bytes).unwrap();
            }
            let album = std::fs::read(dir.path().join("a_top_s1.art")).ok();
            if let Some(buf) = album.as_ref() {
                game.motion_manager
                    .load_graph(8, "graph/a_top_s1", buf.clone())
                    .unwrap();
                for (i, key) in ["a_cg_s1", "a_mem_s1", "a_mov_s1", "a_snd_s1", "a_bus_s1"]
                    .iter()
                    .enumerate()
                {
                    let bytes = std::fs::read(dir.path().join(format!("{key}.art"))).unwrap();
                    game.motion_manager
                        .load_graph(11 + i as u16, &format!("graph/{key}"), bytes)
                        .unwrap();
                }
            }
            renderer.sync_options_font(&game);
            assert!(renderer.options.tab.panel.is_some());
            for (id, key) in [(9, "slf_load_bg"), (10, "slf_prt_sheet")] {
                let data = std::fs::read(dir.path().join(format!("{key}.art"))).unwrap();
                game.motion_manager
                    .load_graph(id, &format!("graph/{key}"), data)
                    .unwrap();
            }
            for id in [0, 1, 5, 6, 7, 9, 10] {
                renderer.upload_graph_if_needed(
                    &res,
                    id,
                    &game.motion_manager.graphs()[id as usize],
                );
            }
            let build_frame = |renderer: &mut GpuPrimRenderer, modal: bool, farewell: bool| {
                renderer.vertices.clear();
                renderer.draws.clear();
                let mut draw = |id, u: i32, v: i32, rect: Rect| {
                    let (w, h) = if id == 1 {
                        (1230., 744.)
                    } else {
                        (1280., 720.)
                    };
                    let uv = |x: i32, y: i32| vec2(x as f32 / w, y as f32 / h);
                    renderer.emit_sprite_vertices(
                        Mat4::from_translation(Vec3::new(rect.0 as f32, rect.1 as f32, 0.)),
                        rect.2 as f32,
                        rect.3 as f32,
                        uv(u, v),
                        uv(u + rect.2, v + rect.3),
                        Vec4::ONE,
                        DrawTextureKey::Graph(id),
                        false,
                    );
                };
                draw(0, 0, 0, Rect(0, 0, 1280, 720));
                for (i, (u, v)) in [(410, 0), (615, 0), (0, 20), (615, 20), (0, 40), (450, 40)]
                    .into_iter()
                    .enumerate()
                {
                    draw(1, u, v, NATIVE[i]);
                }
                if modal {
                    draw(3, 0, 0, Rect(0, 0, 1280, 720));
                }
                renderer.root0_draw_end = renderer.draws.len();
                if farewell {
                    renderer.emit_sprite_vertices(
                        Mat4::IDENTITY,
                        1280.,
                        720.,
                        vec2(0.5, 0.5),
                        vec2(0.5, 0.5),
                        Vec4::new(0., 0., 0., 1.),
                        DrawTextureKey::White,
                        false,
                    );
                    for (slot, r) in [(6, Rect(0, 0, 1280, 720)), (7, Rect(419, 322, 444, 81))] {
                        renderer.emit_sprite_vertices(
                            Mat4::from_translation(Vec3::new(r.0 as f32, r.1 as f32, 0.)),
                            r.2 as f32,
                            r.3 as f32,
                            vec2(0., 0.),
                            vec2(1., 1.),
                            Vec4::ONE,
                            DrawTextureKey::Graph(slot),
                            false,
                        );
                    }
                }
                renderer.interface_layer(&res, &game.motion_manager);
            };
            let build = |renderer: &mut GpuPrimRenderer, modal| build_frame(renderer, modal, false);
            let right = WindowEvent::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                button: MouseButton::Right,
                state: winit::event::ElementState::Pressed,
            };
            for page in [ReturnPage::Options, ReturnPage::Gallery] {
                if page == ReturnPage::Gallery && album.is_none() {
                    continue;
                }
                if page == ReturnPage::Options {
                    build(&mut renderer, false);
                } else {
                    renderer.draws.clear();
                    renderer.vertices.clear();
                    renderer.emit_sprite_vertices(
                        Mat4::IDENTITY,
                        1280.,
                        720.,
                        glam::Vec2::ZERO,
                        glam::Vec2::ONE,
                        Vec4::ONE,
                        DrawTextureKey::Graph(8),
                        false,
                    );
                    renderer.interface_layer(&res, &game.motion_manager);
                }
                renderer.menu_return_layer(&game.motion_manager);
                assert!(renderer.options.tab.returning.current == Some(page));
                assert!(!renderer.interface_input(&right, (100, 100), false));
                assert!(renderer.options.tab.returning.armed_ms.is_none());
                assert!(!renderer.interface_input(&right, (100, 100), true));
                renderer.draws.clear();
                renderer.vertices.clear();
                renderer.interface_layer(&res, &game.motion_manager);
                renderer.menu_return_layer(&game.motion_manager);
                assert!(matches!(
                    renderer.draws.last().unwrap().tex,
                    DrawTextureKey::MenuReturn
                ));
                renderer.options.tab.returning = MenuReturn::default();
            }
            if album.is_some() {
                for index in 0..5 {
                    let section = |renderer: &mut GpuPrimRenderer, layers: &[u16]| {
                        renderer.draws.clear();
                        renderer.vertices.clear();
                        for &id in layers {
                            let g = &game.motion_manager.graphs()[id as usize];
                            renderer.emit_sprite_vertices(
                                Mat4::IDENTITY,
                                g.get_width() as f32,
                                g.get_height() as f32,
                                glam::Vec2::ZERO,
                                glam::Vec2::ONE,
                                Vec4::ONE,
                                DrawTextureKey::Graph(id),
                                false,
                            );
                        }
                        renderer.interface_layer(&res, &game.motion_manager);
                        renderer.menu_return_layer(&game.motion_manager);
                    };
                    section(&mut renderer, &[8, 11 + index as u16]);
                    assert!(
                        renderer.options.tab.returning.current
                            == Some(ReturnPage::GallerySection(index))
                    );
                    assert!(!renderer.interface_input(&right, (800, 400), true));
                    renderer.advance_interface(900);
                    section(&mut renderer, &[8, 11 + index as u16]);
                    assert_eq!(renderer.draws.len(), 2);
                    section(&mut renderer, &[8]);
                    assert!(matches!(
                        renderer.draws.last().unwrap().tex,
                        DrawTextureKey::MenuReturn
                    ));
                    assert_eq!(renderer.vertices.last().unwrap().color.w, 1.);
                    renderer.advance_interface(40);
                    section(&mut renderer, &[8]);
                    assert!((0.01..0.999).contains(&renderer.vertices.last().unwrap().color.w));
                    renderer.options.tab.returning = MenuReturn::default();
                }
            }
            build(&mut renderer, false);
            assert!(renderer.options.tab.visible);
            renderer.options.tab.path = None;
            renderer.options.tab.cursor = Some((744, 27));
            assert!(renderer.options.tab.press(MouseButton::Left));
            renderer.sync_options_font(&game);
            build(&mut renderer, false);
            assert!(renderer.interface_open());
            use crate::rfvp_render::RenderTarget;
            let capture = |renderer: &mut GpuPrimRenderer, name: &str| {
                let target = RenderTarget::new(&res, dims, (2560, 1440), None);
                renderer.vb.write(&res.queue, &renderer.vertices);
                let mut enc = res.device.create_command_encoder(&Default::default());
                for overlay in [false, true] {
                    renderer.draw_reading_tree(&res, &mut enc, &target, overlay);
                }
                let read = target.encode_readback_rgba8(&res.device, &mut enc);
                res.queue.submit(Some(enc.finish()));
                let raw = read.map_to_rgba8(&res.device);
                let frame = RgbaImage::from_raw(2560, 1440, raw.to_vec()).unwrap();
                if let Some(output) = std::env::var_os("SAKURA_OPTION_PREVIEW") {
                    let file = format!("{name}-{}.png", dir.file_name().to_string_lossy());
                    frame.save(PathBuf::from(output).join(file)).unwrap();
                }
                frame
            };
            let actual = capture(&mut renderer, "page");
            for i in 3..6 {
                let Rect(x, y, ..) = NATIVE[i];
                renderer.options.tab.cursor = Some((x + 8, y + 8));
                build(&mut renderer, false);
                let hot = capture(&mut renderer, &format!("header{i}"));
                let point = (x as u32 * 2 + 12, y as u32 * 2 + 12);
                assert_ne!(actual[point], WHITE);
                assert_eq!(hot[point], WHITE);
            }
            renderer.options.tab.cursor = None;
            build(&mut renderer, false);
            assert_eq!(
                checksum(&actual),
                checksum(&capture(&mut renderer, "leave"))
            );
            let tab = &mut renderer.options.tab;
            tab.cursor = Some((RESET.0 + 6, RESET.1 + 3));
            assert!(tab.press(MouseButton::Left));
            tab.cursor = None;
            assert!(renderer.advance_interface(65));
            build(&mut renderer, false);
            let midway = capture(&mut renderer, "resetOpening");
            assert!(renderer.advance_interface(65));
            build(&mut renderer, false);
            let shown = capture(&mut renderer, "resetOpen");
            assert_ne!(checksum(&actual), checksum(&shown));
            assert_ne!(checksum(&midway), checksum(&shown));
            assert!(renderer.options.tab.press(MouseButton::Right));
            assert!(renderer.advance_interface(65));
            build(&mut renderer, false);
            assert_eq!(
                checksum(&midway),
                checksum(&capture(&mut renderer, "resetClosing"))
            );
            assert!(renderer.advance_interface(65));
            assert!(renderer.request_interface_exit());
            renderer.options.tab.sync_exit(true);
            build(&mut renderer, true);
            assert!(renderer.interface_open() && !renderer.advance_interface(16));
            assert!(matches!(
                renderer.draws.last().unwrap().tex,
                DrawTextureKey::Graph(3)
            ));
            build_frame(&mut renderer, false, true);
            assert!(matches!(
                renderer.draws[renderer.draws.len() - 3].tex,
                DrawTextureKey::White
            ));
            assert!(!renderer.options.tab.modal && !renderer.advance_interface(16));
            let farewell = capture(&mut renderer, "exitInterface");
            renderer.options.tab.exit = Exit::Idle;
            renderer.options.tab.open = false;
            build_frame(&mut renderer, false, true);
            let native = capture(&mut renderer, "exitNative");
            assert_eq!(checksum(&native), checksum(&farewell));
            let files = |renderer: &mut GpuPrimRenderer, cursor, modal| {
                renderer.draws.clear();
                renderer.vertices.clear();
                renderer.options.tab.cursor = cursor;
                for (id, u, v, Rect(x, y, w, h)) in [
                    (9, 0, 0, Rect(0, 0, 1280, 720)),
                    (10, 0, 532, Rect(70, 80, 30, 25)),
                    (10, 30, 432, Rect(70, 110, 30, 25)),
                    (10, 600, 457, Rect(140, 500, 30, 25)),
                    (10, 630, 457, Rect(70, 530, 100, 25)),
                    (10, 0, 612, Rect(195, 20, 175, 20)),
                    (10, 0, 632, Rect(380, 20, 175, 20)),
                    (10, 0, 652, Rect(565, 20, 175, 20)),
                    (10, 0, 672, NATIVE[4]),
                    (10, 0, 692, NATIVE[5]),
                ] {
                    let size = if id == 9 {
                        vec2(1280., 720.)
                    } else {
                        vec2(900., 712.)
                    };
                    renderer.emit_sprite_vertices(
                        Mat4::from_translation(Vec3::new(x as f32, y as f32, 0.)),
                        w as f32,
                        h as f32,
                        vec2(u as f32, v as f32) / size,
                        vec2((u + w) as f32, (v + h) as f32) / size,
                        Vec4::ONE,
                        DrawTextureKey::Graph(id),
                        false,
                    );
                }
                if modal {
                    renderer.emit_sprite_vertices(
                        Mat4::from_translation(Vec3::new(430., 299., 0.)),
                        420.,
                        122.,
                        vec2(0., 0.),
                        vec2(1., 1.),
                        Vec4::ONE,
                        DrawTextureKey::Graph(5),
                        false,
                    );
                }
                renderer.root0_draw_end = renderer.draws.len();
                renderer.interface_layer(&res, &game.motion_manager);
            };
            files(&mut renderer, None, false);
            let idle = capture(&mut renderer, "fileIdle");
            for (x, y) in [
                (75, 115),
                (145, 505),
                (75, 535),
                (200, 25),
                (385, 25),
                (570, 25),
                (950, 25),
                (1110, 25),
            ] {
                files(&mut renderer, Some((x, y)), false);
                let hot = capture(&mut renderer, &format!("file{x}_{y}"));
                let point = (x as u32 * 2, y as u32 * 2);
                assert_ne!(idle[point], WHITE);
                assert_eq!(hot[point], WHITE);
                assert_eq!(hot[(150, 170)], WHITE);
            }
            files(&mut renderer, Some((75, 115)), true);
            assert_eq!(
                capture(&mut renderer, "fileModal")[(150, 230)],
                idle[(150, 230)]
            );
            files(&mut renderer, None, false);
            assert_eq!(
                checksum(&capture(&mut renderer, "fileLeave")),
                checksum(&idle)
            );
            renderer.options.tab.open = true;
            build(&mut renderer, false);
            let baseline = atlas(&renderer.options, true).unwrap().into_rgba8();
            // Compare against each installed atlas. The flowers have
            // different opacity in Steam and retail editions.
            let parts = renderer.options.tab.parts.as_ref().unwrap();
            for (x, y, u, v) in [
                (221, 135, 1, 88),
                (91, 138, 251, 91),
                (386, 285, 1, 178),
                (1106, 57, 1, 60),
            ] {
                assert_eq!(baseline[(2 * x, 2 * y)], parts[(u, v)]);
            }
            // Verify colors independently of the source column indices.
            for (i, selected) in [(0, true), (1, false), (3, true), (4, true), (5, true)] {
                let Rect(x, y, ..) = choice(i, selected);
                assert_eq!(actual[(x as u32 * 2 + 8, y as u32 * 2 + 8)], WHITE);
            }
            for r in [
                choice(0, false),
                choice(0, true),
                choice(2, true),
                RESET,
                BACK,
            ] {
                let (u, v) = hover_uv(r);
                assert_eq!(baseline[(u as u32 * 2 + 8, v as u32 * 2 + 8)], PEACH);
            }
            // Active tab, first option and native sample frame are opaque.
            for (x, y) in [(1424, 44), (550, 290), (950, 945)] {
                assert_eq!(actual[(x, y)][3], 255);
            }
            // Hovering No must leave the current Yes selection white.
            renderer.options.tab.cursor = Some((280, 150));
            build(&mut renderer, false);
            let hovered = capture(&mut renderer, "hover");
            assert_eq!(hovered[(448, 278)], PEACH);
            assert_eq!(hovered[(188, 278)], WHITE);
            // Exercise the real plus/minus actions, including deferred
            // native uploads and immediate preview at both extremes.
            let body = reading();
            for (increase, count, expected, name) in
                [(false, 6, 70, "small"), (true, 16, 150, "large")]
            {
                let tab = &mut renderer.options.tab;
                let Rect(x, y, ..) = choice(2, increase);
                tab.cursor = Some((x + 5, y + 5));
                for _ in 0..count {
                    assert!(tab.press(MouseButton::Left));
                }
                tab.cursor = None;
                assert_eq!(tab.settings.percent, expected);
                assert!(!renderer.options.sync(&game));
                build(&mut renderer, false);
                let frame = capture(&mut renderer, name);
                for (x, y, w, h) in [
                    (70, 20, 205, 20),
                    (90, 135, 125, 30),
                    (385, 445, 255, 75),
                    (680, 465, 255, 75),
                ] {
                    let region = |img: &RgbaImage| {
                        image::imageops::crop_imm(img, 2 * x, 2 * y, 2 * w, 2 * h).to_image()
                    };
                    assert!(region(&actual) != region(&frame), "{name} at {x},{y}");
                }
                assert_eq!(body, reading());
            }
            // At 150% the long label must shrink visibly when fitting is
            // enabled. Both samples remain visible away from the toggle.
            let mut samples = Vec::new();
            for (fit, name) in [(false, "clipped"), (true, "fitted")] {
                let tab = &mut renderer.options.tab;
                let Rect(x, y, ..) = choice(3, fit);
                tab.cursor = Some((x + 5, y + 5));
                assert!(tab.press(MouseButton::Left));
                assert_eq!(tab.settings.fit, fit);
                assert!(!renderer.options.sync(&game));
                build(&mut renderer, false);
                let frame = capture(&mut renderer, name);
                samples.push(image::imageops::crop_imm(&frame, 1360, 570, 250, 60).to_image());
            }
            assert!(samples[0] != samples[1]);
            renderer.options.tab.cursor = None;
            build(&mut renderer, false);
            let still = capture(&mut renderer, "preview");
            assert!(image::imageops::crop_imm(&still, 1360, 570, 250, 60).to_image() == samples[1]);
            let s = &mut renderer.options.tab.settings;
            s.follow_font = false;
            s.keep_art = false;
            assert!(!renderer.options.sync(&game));
            let preview = atlas(&renderer.options, true).unwrap().into_rgba8();
            assert_ne!(checksum(&baseline), checksum(&preview));
            assert!(renderer.options.tab.press(MouseButton::Right));
            assert!(renderer.options.sync(&game));
            let src = DynamicImage::ImageRgba8(renderer.options.title.clone().unwrap());
            assert!(renderer
                .options
                .render("graph/title_continue", &src)
                .unwrap()
                .as_rgba8()
                .unwrap()
                .pixels()
                .any(|p| p[3] > 0));
            build(&mut renderer, true);
            assert!(renderer.options.tab.modal);
            assert!(!renderer.options.tab.press(MouseButton::Left));
        }
        res.device.poll(wgpu::Maintain::Wait);
    }
}
