//! View controls for the character layer in Sakura Moyu's standing-art gallery.
use glam::{vec2, vec3, Mat4, Vec2};
use winit::event::{MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, NamedKey, KeyCode, PhysicalKey};

#[derive(Default)]
pub struct PortraitView {
    active: bool,
    scale: f32,
    steps: i32,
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
        self.steps = 0;
        self.offset = Vec2::ZERO;
        self.drag_from = None;
    }

    // The gallery uses screen coordinates, where positive Z rotation is clockwise.
    fn rotate(&mut self, pivot: Vec2, delta: i32) {
        self.steps = (self.steps + delta).rem_euclid(72);
        let rotation = Vec2::from_angle((delta as f32 * 5.0).to_radians());
        self.offset = pivot + rotation.rotate(self.offset - pivot);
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
                if !inside {
                    self.drag_from = None;
                } else if let Some(previous) = self.drag_from {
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
                if matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyQ | KeyCode::KeyE)) => {
                if inside && event.state.is_pressed() {
                    let clockwise = event.physical_key == PhysicalKey::Code(KeyCode::KeyE);
                    self.rotate(point, if clockwise { 1 } else { -1 });
                }
                true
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
        if !self.active || (self.steps == 0 && self.scale == 1.0 && self.offset == Vec2::ZERO)
            || !path.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("graph_bs/")) {
            return model;
        }
        Mat4::from_translation(self.offset.extend(0.0))
            * Mat4::from_rotation_z((self.steps as f32 * 5.0).to_radians())
            * Mat4::from_scale(vec3(self.scale, self.scale, 1.0)) * model
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_view_rotation() {
        let mut v = PortraitView::default();
        v.set_active(true);
        v.scale = 2.0;
        v.offset = vec2(30., 40.);
        let pivot = vec2(430., 440.);
        let matrix = |v: &PortraitView| v.model("graph_bs/body", Mat4::IDENTITY);
        let initial = matrix(&v);
        for _ in 0..18 { v.rotate(pivot, 1); }
        let point = |x| matrix(&v).transform_point3(vec3(x, 200., 0.)).truncate();
        assert!(point(200.).distance(pivot) < 0.01);
        assert!(point(250.).distance(pivot + vec2(0., 100.)) < 0.01);
        assert_eq!(v.model("graph/menu", Mat4::IDENTITY), Mat4::IDENTITY);
        for _ in 0..18 { v.rotate(pivot, -1); }
        assert!(matrix(&v).abs_diff_eq(initial, 0.01));
        v.rotate(pivot, -1);
        v.reset();
        assert_eq!(matrix(&v), Mat4::IDENTITY);
        v.rotate(pivot, 1);
        v.set_active(false);
        v.set_active(true);
        assert_eq!(matrix(&v), Mat4::IDENTITY);
    }
}
