//! Lib qui fournit un catalogue typé des snapshots restic (repos `usb` local et
//! `hetzner` offsite, cf. `backups.md`), recherche et plan de restauration.
//!
mod id;

pub use id::{ShortId, SnapshotId, SnapshotIdError};
