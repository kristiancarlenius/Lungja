use std::collections::HashSet;

use glam::Vec2;
use winit::event::{ElementState, MouseButton};
use winit::keyboard::KeyCode;

#[derive(Default)]
pub struct Input {
    held: HashSet<KeyCode>,
    pressed: HashSet<KeyCode>,
    buttons_held: HashSet<MouseButton>,
    buttons_pressed: HashSet<MouseButton>,
    buttons_released: HashSet<MouseButton>,
    pub mouse_delta: Vec2,
    pub scroll: f32,
}

impl Input {
    pub fn held(&self, key: KeyCode) -> bool {
        self.held.contains(&key)
    }

    pub fn pressed(&self, key: KeyCode) -> bool {
        self.pressed.contains(&key)
    }

    pub fn button_held(&self, b: MouseButton) -> bool {
        self.buttons_held.contains(&b)
    }

    pub fn button_pressed(&self, b: MouseButton) -> bool {
        self.buttons_pressed.contains(&b)
    }

    pub fn button_released(&self, b: MouseButton) -> bool {
        self.buttons_released.contains(&b)
    }

    pub(crate) fn key(&mut self, key: KeyCode, state: ElementState, repeat: bool) {
        match state {
            ElementState::Pressed => {
                if !repeat {
                    self.pressed.insert(key);
                }
                self.held.insert(key);
            }
            ElementState::Released => {
                self.held.remove(&key);
            }
        }
    }

    pub(crate) fn button(&mut self, b: MouseButton, state: ElementState) {
        match state {
            ElementState::Pressed => {
                self.buttons_pressed.insert(b);
                self.buttons_held.insert(b);
            }
            ElementState::Released => {
                if self.buttons_held.remove(&b) {
                    self.buttons_released.insert(b);
                }
            }
        }
    }

    pub(crate) fn release_all(&mut self) {
        self.held.clear();
        self.buttons_released.extend(self.buttons_held.drain());
    }

    /// Drops every key and button of this frame and lets go of held ones, while a menu has the keyboard.
    pub fn swallow(&mut self) {
        self.release_all();
        self.end_frame();
    }

    pub(crate) fn end_frame(&mut self) {
        self.pressed.clear();
        self.buttons_pressed.clear();
        self.buttons_released.clear();
        self.mouse_delta = Vec2::ZERO;
        self.scroll = 0.0;
    }
}
