//! Opens the main window where the user left it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

const FILE: &str = "window.json";
/// Part of the title bar that must be on a screen, so the window can be moved with the mouse.
const GRIP: i32 = 80;

/// Place of the window while it is neither maximized nor in full screen, in pixels of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

/// Position and size of a screen.
type Screen = (PhysicalPosition<i32>, PhysicalSize<u32>);

impl Place {
    /// Whether the top of the window can be reached on one of the screens. They may have changed since.
    fn is_reachable(&self, screens: &[Screen]) -> bool {
        let middle = self.x.saturating_add(self.width as i32 / 2);
        screens.iter().any(|(at, size)| {
            let (right, bottom) = (at.x + size.width as i32, at.y + size.height as i32);
            (at.x..right).contains(&middle) && self.y >= at.y - GRIP / 2 && self.y < bottom - GRIP
        })
    }
}

fn read(file: &Path) -> Option<Place> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Puts the window back in its place and remembers where it goes from now on.
pub fn remember(window: &WebviewWindow, data_dir: &Path) {
    let file = data_dir.join(FILE);
    let stored = read(&file);
    if let Some(place) = stored {
        let screens: Vec<Screen> = window.available_monitors().map_or_else(
            |_| Vec::new(),
            |all| all.iter().map(|m| (*m.position(), *m.size())).collect(),
        );
        if place.is_reachable(&screens) {
            let _ = window.set_position(PhysicalPosition::new(place.x, place.y));
            let _ = window.set_size(PhysicalSize::new(place.width, place.height));
        }
        if place.maximized {
            let _ = window.maximize();
        }
    }
    let place = Mutex::new(stored);
    let this = window.clone();
    window.on_window_event(move |event| {
        let Ok(mut place) = place.lock() else { return };
        match event {
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                if let Some(now) = measure(&this, *place) {
                    *place = Some(now);
                }
            }
            WindowEvent::CloseRequested { .. } => {
                if let Some(place) = measure(&this, *place).or(*place) {
                    save(&file, place);
                }
            }
            _ => {}
        }
    });
}

/// The current place; `None` while the window has none of its own, minimized or in full screen.
fn measure(window: &WebviewWindow, last: Option<Place>) -> Option<Place> {
    if window.is_minimized().ok()? || window.is_fullscreen().ok()? {
        return None;
    }
    if window.is_maximized().ok()? {
        // Keeps the size to go back to.
        return Some(Place {
            maximized: true,
            ..last?
        });
    }
    let (at, size) = (window.outer_position().ok()?, window.inner_size().ok()?);
    Some(Place {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
        maximized: false,
    })
}

fn save(file: &PathBuf, place: Place) {
    let written = serde_json::to_vec(&place)
        .map_err(|e| e.to_string())
        .and_then(|json| std::fs::write(file, json).map_err(|e| e.to_string()));
    if let Err(e) = written {
        tracing::warn!("window place: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_only_returns_to_a_screen_that_is_there() {
        let screen = |x, y| (PhysicalPosition::new(x, y), PhysicalSize::new(1920, 1080));
        let at = |x, y| Place {
            x,
            y,
            width: 1200,
            height: 800,
            maximized: false,
        };
        let two = [screen(0, 0), screen(-1920, 0)];
        assert!(at(100, 50).is_reachable(&two));
        assert!(at(-1500, 50).is_reachable(&two));
        assert!(
            !at(-1500, 50).is_reachable(&two[..1]),
            "the second screen is gone"
        );
        assert!(!at(100, 1060).is_reachable(&two), "below the screen");
        assert!(!at(100, -400).is_reachable(&two), "title bar above the screen");
        assert!(!at(100, 50).is_reachable(&[]));
    }
}
