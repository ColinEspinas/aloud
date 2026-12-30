//! Keeping the application up to date, apart from how a version is fetched and
//! what is shown of it. [`release`] reads what a release says of itself, and
//! follows nothing that isn't signed. [`install`] checks and unpacks what was
//! fetched, and puts it in the place of the version installed, when the
//! application starts.
//!
//! It is Navi's (<https://github.com/ColinEspinas/navi>), fitted to Aloud.

pub mod install;
pub mod release;

pub use install::{AFTER_QUIT, Install, NotUpdatable, QUIT_WAIT, Updates};
pub use release::{Digest, Package, Platform, Release, Unreadable, Version};
