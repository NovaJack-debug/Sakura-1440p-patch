//! View controls for the character layer in Sakura Moyu's standing-art gallery.
use glam::{vec2, vec3, Mat4, Vec2};
use winit::event::{MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, NamedKey};

#[derive(Default)]
pub struct PortraitView {
    active: bool,
    scale: f32,
    offset: Vec2,
    drag_from: Option<Vec2>,
}

impl PortraitView {
    pub fn set_active(&mut self, active: bool) {
        if self.active != active {
            self.active = active;
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.scale = 1.0;
        self.offset = Vec2::ZERO;
        self.drag_from = None;
    }

    pub fn handle_input(&mut self, event: &WindowEvent, cursor: (i32, i32), inside: bool) -> bool {
        if !self.active {
            return false;
        }
        let point = vec2(cursor.0 as f32, cursor.1 as f32);
        match event {
            WindowEvent::MouseWheel { delta, .. } if inside => {
                let ticks = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 100.0,
                };
                let next = (self.scale * 1.18_f32.powf(ticks)).clamp(0.125, 4.0);
                self.offset = point + (self.offset - point) * (next / self.scale);
                self.scale = next;
                true
            }
            WindowEvent::MouseInput { button: MouseButton::Middle, state, .. } => {
                self.drag_from = (state.is_pressed() && inside).then_some(point);
                true
            }
            WindowEvent::CursorMoved { .. } => {
                if let Some(previous) = self.drag_from {
                    self.offset += point - previous;
                    self.drag_from = Some(point);
                }
                false
            }
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                self.drag_from = None;
                false
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.logical_key == Key::Named(NamedKey::Home) => {
                if event.state.is_pressed() {
                    self.reset();
                }
                true
            }
            _ => false,
        }
    }

    pub fn model(&self, path: &str, model: Mat4) -> Mat4 {
        if !self.active || (self.scale == 1.0 && self.offset == Vec2::ZERO)
            || !path.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("graph_bs/")) {
            return model;
        }
        Mat4::from_translation(self.offset.extend(0.0))
            * Mat4::from_scale(vec3(self.scale, self.scale, 1.0)) * model
    }
}
