//! pim-core: everything in pim that must behave the same on every platform.
//! See `docs/DESIGN.md`.

pub mod clip;
pub mod crypto;
pub mod dates;
pub mod disk;
pub mod error;
pub mod export;
pub mod folders;
pub mod habits;
pub mod hex;
pub mod html;
pub mod import;
pub mod journal;
pub mod links;
pub mod markdown;
pub mod model;
pub mod password;
pub mod recovery;
pub mod rotate;
pub mod store;
pub mod sync;
pub mod tasks;

pub use error::{Error, Result};
pub use model::{Block, Fields, Hlc, Item, RichDoc, Section, Span};
pub use store::Vault;
