//! Game dimensions are physical pixels. Windows' work area excludes the taskbar.
use super::{PhysicalPosition, PhysicalSize, Window, WindowedRestoreState};
use winit::platform::windows::MonitorHandleExtWindows;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Default)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    fn GetCursorPos(point: *mut [i32; 2]) -> i32;
}

pub(super) fn screen_cursor() -> Option<[i32; 2]> {
    let mut screen = [0i32; 2];
    // POINT consists of two consecutive 32-bit coordinates in screen pixels.
    (unsafe { GetCursorPos(&mut screen) } != 0).then_some(screen)
}

pub(super) fn pointer(window: &Window) -> Option<PhysicalPosition<f64>> {
    let origin = window.inner_position().ok()?;
    let screen = screen_cursor()?;
    Some(PhysicalPosition::new(
        (screen[0] - origin.x) as f64,
        (screen[1] - origin.y) as f64,
    ))
}

fn layout(
    game: (u32, u32),
    work: Rect,
    frame: (u32, u32),
    previous: Option<PhysicalPosition<i32>>,
) -> WindowedRestoreState {
    let width = (work.right - work.left).max(1) as u32;
    let height = (work.bottom - work.top).max(1) as u32;
    let available_w = width.saturating_sub(frame.0).max(1);
    let available_h = height.saturating_sub(frame.1).max(1);
    let scale = (available_w as f64 / game.0.max(1) as f64)
        .min(available_h as f64 / game.1.max(1) as f64)
        .min(1.0);
    let size = PhysicalSize::new(
        (game.0 as f64 * scale).round().max(1.0) as u32,
        (game.1 as f64 * scale).round().max(1.0) as u32,
    );
    let dx = available_w.saturating_sub(size.width) as i32;
    let dy = available_h.saturating_sub(size.height) as i32;
    let mut pos = previous.unwrap_or(PhysicalPosition::new(work.left + dx / 2, work.top + dy / 2));
    pos.x = pos.x.clamp(work.left, work.left + dx);
    pos.y = pos.y.clamp(work.top, work.top + dy);
    WindowedRestoreState {
        size,
        pos: Some(pos),
    }
}

pub(super) fn target(
    window: &Window,
    game: (u32, u32),
    previous: Option<PhysicalPosition<i32>>,
) -> Option<WindowedRestoreState> {
    let monitor = window
        .current_monitor()
        .or_else(|| window.primary_monitor())?;
    let mut info = MonitorInfo {
        size: std::mem::size_of::<MonitorInfo>() as u32,
        ..Default::default()
    };
    // The handle belongs to winit and the API writes only to this MONITORINFO.
    if unsafe { GetMonitorInfoW(monitor.hmonitor(), &mut info) } == 0 {
        return None;
    }
    let inner = window.inner_size();
    let outer = window.outer_size();
    let frame = (
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    );
    Some(layout(game, info.work, frame, previous))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letterbox_blocks_clicks_and_wheel_without_sticking_buttons() {
        use crate::subsystem::{event_handler::update_input_events, world::GameData};
        use winit::event::{
            DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
        };
        let mut game = GameData::default();
        let device_id = DeviceId::dummy();
        for (surface, outside, middle) in [
            ((1280, 540), (159., 270.), (640., 270.)),
            ((1280, 540), (1120., 270.), (640., 270.)),
            ((1024, 768), (512., 95.), (512., 384.)),
            ((1024, 768), (512., 672.), (512., 384.)),
        ] {
            let send = |game: &mut GameData, event| {
                update_input_events(&event, game, surface, (1280, 720))
            };
            let motion = |(x, y)| WindowEvent::CursorMoved {
                device_id,
                position: PhysicalPosition::new(x, y),
            };
            let click = |button, state| WindowEvent::MouseInput {
                device_id,
                button,
                state,
            };
            for button in [MouseButton::Left, MouseButton::Right] {
                game.inputs_manager.set_flash();
                send(&mut game, motion(outside));
                send(&mut game, click(button, ElementState::Pressed));
                send(
                    &mut game,
                    WindowEvent::MouseWheel {
                        device_id,
                        delta: MouseScrollDelta::LineDelta(0., 1.),
                        phase: TouchPhase::Moved,
                    },
                );
                send(&mut game, motion(middle));
                send(&mut game, click(button, ElementState::Released));
                game.inputs_manager.begin_frame();
                let input = &mut game.inputs_manager;
                assert_eq!((input.get_cursor_x(), input.get_cursor_y()), (640, 360));
                assert_eq!(input.get_input_down() | input.get_input_up(), 0);
                assert_eq!(input.get_wheel_value(), 0);
                assert!(input.get_event().is_none());
                send(&mut game, click(button, ElementState::Pressed));
                game.inputs_manager.begin_frame();
                assert_ne!(game.inputs_manager.get_input_down(), 0);
                send(&mut game, motion(outside));
                send(&mut game, click(button, ElementState::Released));
                game.inputs_manager.begin_frame();
                assert_eq!(game.inputs_manager.get_input_state(), 0);
                assert_eq!(game.inputs_manager.get_input_up(), 0);
            }
        }
    }

    #[test]
    fn window_fit_respects_taskbar_frame_and_negative_monitor_origin() {
        for (width, height, frame) in [
            (2560, 1528, (24, 58)),
            (1920, 1032, (16, 39)),
            (1366, 720, (20, 49)),
            (1280, 672, (32, 78)),
        ] {
            let work = Rect {
                left: -width,
                top: 40,
                right: 0,
                bottom: height + 40,
            };
            for pos in [None, Some(PhysicalPosition::new(4000, -300))] {
                let fit = layout((1280, 720), work, frame, pos);
                let p = fit.pos.unwrap();
                assert!(p.x >= work.left && p.y >= work.top);
                assert!(p.x + (fit.size.width + frame.0) as i32 <= work.right);
                assert!(p.y + (fit.size.height + frame.1) as i32 <= work.bottom);
                assert!((fit.size.width as i32 * 9 - fit.size.height as i32 * 16).abs() <= 8);
                if width == 2560 {
                    assert_eq!(fit.size, PhysicalSize::new(1280, 720));
                }
            }
        }
    }
}
