//! Lib qui fournit un catalogue typé des snapshots restic (repos `usb` local et
//! `hetzner` offsite, cf. `backups.md`), recherche et plan de restauration.
//!
mod id;
mod snapshot;
mod timestamp;

pub use id::{ShortId, SnapshotId, SnapshotIdError};
pub use snapshot::{ParseError, Snapshot, SnapshotError, snapshots_from_str};
pub use timestamp::{Timestamp, TimestampError};
