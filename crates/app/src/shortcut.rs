//! The keys that open and close the microphone from any program.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};

/// The shortcuts offered. An empty one is none.
pub const OFFERED: [&str; 5] = [
    "ctrl+shift+space",
    "ctrl+alt+space",
    "alt+shift+space",
    "ctrl+shift+m",
    "",
];

/// The shortcut in use.
pub struct Shortcut {
    manager: Option<GlobalHotKeyManager>,
    used: Option<HotKey>,
}

impl Shortcut {
    /// Listens to the system, on the thread of the windows: each press is
    /// told to the receiver.
    pub fn new() -> (Self, UnboundedReceiver<()>) {
        let (pressed, presses) = unbounded();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state() == HotKeyState::Pressed {
                let _ = pressed.unbounded_send(());
            }
        }));
        let manager = GlobalHotKeyManager::new()
            .inspect_err(|error| log::warn!("shortcut: none can be used: {error}"))
            .ok();
        (
            Self {
                manager,
                used: None,
            },
            presses,
        )
    }

    /// Uses `keys` from now on. `false` when another program has them.
    pub fn set(&mut self, keys: &str) -> bool {
        let Some(manager) = &self.manager else {
            return keys.is_empty();
        };
        if let Some(used) = self.used.take() {
            let _ = manager.unregister(used);
        }
        if keys.is_empty() {
            return true;
        }
        let Ok(key) = keys.parse::<HotKey>() else {
            return false;
        };
        let done = manager.register(key).is_ok();
        if done {
            self.used = Some(key);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_offered_is_one() {
        for keys in OFFERED.iter().filter(|keys| !keys.is_empty()) {
            assert!(keys.parse::<HotKey>().is_ok(), "{keys}");
        }
    }
}
