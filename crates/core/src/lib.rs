//! Player state shared by every front end: what a track is and what plays next.
//! Nothing here touches the network, the disk or a window, so all of it is unit-tested.

mod catalog;
pub mod csv;
pub mod discover;
pub mod lyrics;
mod queue;
pub mod search;
mod track;
pub mod transfer;

pub use catalog::{Album, AlbumRef, Artist, ArtistRef, Found};
pub use queue::{Queue, Repeat};
pub use track::Track;
