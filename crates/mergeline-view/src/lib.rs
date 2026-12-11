//! What the interface draws, computed without any interface toolkit: diff rows
//! and their syntax highlighting. Keeping this apart from the application
//! crate lets it build and test on machines with no window system.

pub mod highlight;
pub mod markdown;
pub mod rows;
pub mod sample;
pub mod time;
pub mod viewed;
