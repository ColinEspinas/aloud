//! The key of ElevenLabs, kept by the system: the Credential Manager on
//! Windows, the keychain on macOS.

use crate::words::NAME;

/// What the system knows the key by. The tests never touch the user's.
const SERVICE: &str = if cfg!(test) { "Aloud (test)" } else { NAME };

/// Where the key is kept. A copy for trying keeps it nowhere.
#[derive(Clone, Copy, Debug)]
pub struct Secret {
    pub kept: bool,
}

impl Secret {
    fn entry() -> Option<keyring::Entry> {
        keyring::Entry::new(SERVICE, "elevenlabs")
            .inspect_err(|error| log::warn!("key: the system's keeper can't be reached: {error}"))
            .ok()
    }

    /// The key kept, or nothing.
    pub fn read(self) -> String {
        if !self.kept {
            return String::new();
        }
        match Self::entry().map(|entry| entry.get_password()) {
            Some(Ok(key)) => key,
            Some(Err(keyring::Error::NoEntry)) | None => String::new(),
            Some(Err(error)) => {
                log::warn!("key: it couldn't be read: {error}");
                String::new()
            }
        }
    }

    /// Keeps `key`, or forgets the one kept when it is empty. Whether it
    /// was done.
    pub fn keep(self, key: &str) -> bool {
        if !self.kept {
            return true;
        }
        let Some(entry) = Self::entry() else {
            return false;
        };
        let done = if key.is_empty() {
            match entry.delete_credential() {
                Err(keyring::Error::NoEntry) => Ok(()),
                done => done,
            }
        } else {
            entry.set_password(key)
        };
        done.inspect_err(|error| log::warn!("key: it couldn't be kept: {error}"))
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes to the keychain of the system, and removes what it wrote"]
    fn the_key_is_kept_by_the_system_until_it_is_forgotten() {
        let secret = Secret { kept: true };
        assert!(secret.keep("a key"));
        assert_eq!(secret.read(), "a key");
        assert!(secret.keep(""));
        assert_eq!(secret.read(), "");
        assert!(secret.keep(""));
        // A copy for trying keeps nothing.
        assert!(Secret { kept: false }.keep("a key"));
        assert_eq!(secret.read(), "");
    }
}
