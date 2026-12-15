//! OS isolation, mod inspection and game discovery for ZombieBuddy.

pub mod discover;
pub mod integrity;
pub mod multiplayer;
pub mod play;
pub mod policy;
pub mod probe;
pub mod sandbox;
pub mod scanner;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
