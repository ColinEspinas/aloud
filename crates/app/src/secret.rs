//! What the system keeps for the application, in the Credential Manager on
//! Windows and in the keychain on macOS: the key of ElevenLabs, and the one
//! that what is known of the user's voice is written with.

use crate::words::NAME;
use conversation::voice::Keeps;

/// What the system knows them by. The tests never touch the user's.
const SERVICE: &str = if cfg!(test) { "Aloud (test)" } else { NAME };

/// A secret, and where it is kept. A copy for trying keeps it nowhere.
#[derive(Clone, Copy, Debug)]
pub struct Secret {
    kept: bool,
    name: &'static str,
}

impl Secret {
    /// The key of ElevenLabs.
    pub fn key(kept: bool) -> Self {
        Self { kept, name: "elevenlabs" }
    }

    /// What the user's voice is written with.
    pub fn voice() -> Self {
        Self { kept: true, name: "voice" }
    }

    fn entry(self) -> Option<keyring::Entry> {
        keyring::Entry::new(SERVICE, self.name)
            .inspect_err(|error| log::warn!("{}: the system's keeper can't be reached: {error}", self.name))
            .ok()
    }

    /// The secret kept, or nothing.
    pub fn read(self) -> String {
        if !self.kept {
            return String::new();
        }
        match self.entry().map(|entry| entry.get_password()) {
            Some(Ok(secret)) => secret,
            Some(Err(keyring::Error::NoEntry)) | None => String::new(),
            Some(Err(error)) => {
                log::warn!("{}: it couldn't be read: {error}", self.name);
                String::new()
            }
        }
    }

    /// Keeps `secret`, or forgets the one kept when it is empty. Whether it
    /// was done.
    pub fn keep(self, secret: &str) -> bool {
        if !self.kept {
            return true;
        }
        let Some(entry) = self.entry() else {
            return false;
        };
        let done = if secret.is_empty() {
            match entry.delete_credential() {
                Err(keyring::Error::NoEntry) => Ok(()),
                done => done,
            }
        } else {
            entry.set_password(secret)
        };
        done.inspect_err(|error| log::warn!("{}: it couldn't be kept: {error}", self.name))
            .is_ok()
    }
}

impl Keeps for Secret {
    fn reads(&self) -> Option<String> {
        Some(self.read()).filter(|secret| !secret.is_empty())
    }

    fn keeps(&self, secret: Option<&str>) -> bool {
        self.keep(secret.unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes to the keychain of the system, and removes what it wrote"]
    fn each_is_kept_by_the_system_until_it_is_forgotten() {
        let (key, voice) = (Secret::key(true), Secret::voice());
        assert!(key.keep("a key") && voice.keeps(Some("another")));
        assert_eq!((key.read().as_str(), voice.reads().as_deref()), ("a key", Some("another")));
        assert!(key.keep(""));
        assert_eq!((key.read().as_str(), voice.reads().as_deref()), ("", Some("another")));
        assert!(voice.keeps(None) && voice.keeps(None));
        assert_eq!(voice.reads(), None);
        // A copy for trying keeps nothing.
        assert!(Secret::key(false).keep("a key"));
        assert_eq!(key.read(), "");
    }
}
