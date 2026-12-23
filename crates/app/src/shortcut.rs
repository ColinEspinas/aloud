//! The keys that work from any program: those of the microphone, and those
//! that change between answers aloud and in writing.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// Opens and closes the microphone.
    Microphone,
    /// Answers in writing, or aloud again.
    Writing,
}

impl Does {
    pub const ALL: [Self; 2] = [Self::Microphone, Self::Writing];

    /// The shortcuts offered. An empty one is none.
    pub const fn offered(self) -> [&'static str; 5] {
        match self {
            Self::Microphone => [
                "ctrl+shift+space",
                "ctrl+alt+space",
                "alt+shift+space",
                "ctrl+shift+m",
                "",
            ],
            Self::Writing => [
                "alt+shift+t",
                "ctrl+alt+t",
                "ctrl+shift+e",
                "alt+shift+w",
                "",
            ],
        }
    }
}

/// Why a shortcut chosen isn't used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Another program has it.
    Taken,
    /// The other shortcut is the same.
    Same,
}

/// Whether two shortcuts are the same keys, however they are written.
pub fn same(one: &str, other: &str) -> bool {
    match (one.parse::<HotKey>(), other.parse::<HotKey>()) {
        (Ok(one), Ok(other)) => one.id() == other.id(),
        _ => false,
    }
}

/// The shortcuts in use.
pub struct Shortcuts {
    manager: Option<GlobalHotKeyManager>,
    used: [Option<HotKey>; 2],
}

impl Shortcuts {
    /// Listens to the system, on the thread of the windows: the number of
    /// what is pressed is told to the receiver.
    pub fn new() -> (Self, UnboundedReceiver<u32>) {
        let (pressed, presses) = unbounded();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state() == HotKeyState::Pressed {
                let _ = pressed.unbounded_send(event.id());
            }
        }));
        let manager = GlobalHotKeyManager::new()
            .inspect_err(|error| log::warn!("shortcut: none can be used: {error}"))
            .ok();
        (
            Self {
                manager,
                used: [None; 2],
            },
            presses,
        )
    }

    /// What the keys of that number do.
    pub fn does(&self, number: u32) -> Option<Does> {
        Does::ALL
            .into_iter()
            .find(|does| self.used[*does as usize].is_some_and(|used| used.id() == number))
    }

    /// Uses `keys` for that from now on.
    pub fn set(&mut self, does: Does, keys: &str) -> Result<(), Refused> {
        let Some(manager) = &self.manager else {
            return if keys.is_empty() {
                Ok(())
            } else {
                Err(Refused::Taken)
            };
        };
        if let Some(used) = self.used[does as usize].take() {
            let _ = manager.unregister(used);
        }
        if keys.is_empty() {
            return Ok(());
        }
        let key = keys.parse::<HotKey>().map_err(|_| Refused::Taken)?;
        if self.used.iter().flatten().any(|used| used.id() == key.id()) {
            return Err(Refused::Same);
        }
        manager.register(key).map_err(|_| Refused::Taken)?;
        self.used[does as usize] = Some(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_offered_is_one() {
        for keys in Does::ALL.iter().flat_map(|does| does.offered()) {
            assert!(keys.is_empty() || keys.parse::<HotKey>().is_ok(), "{keys}");
        }
    }

    #[test]
    fn none_is_offered_for_both() {
        for keys in Does::Microphone.offered() {
            assert!(
                !Does::Writing
                    .offered()
                    .iter()
                    .any(|other| same(keys, other)),
                "{keys}"
            );
        }
        assert!(same("alt+shift+t", "shift+alt+T") && !same("", ""));
    }
}
