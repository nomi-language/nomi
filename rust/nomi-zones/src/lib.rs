//! Time zones: the IANA database the Go engine embeds, what a zone's clock is
//! at a moment, and std's `DateTime` over them (internal/stdcalendar).
//!
//! * [`Zone`] finds a zone by its name and answers its offset, abbreviation
//!   and daylight saving flag at a second, as Go's `time.Location` does.
//! * [`DateTime`], [`parse`], [`in_zone`], [`from_instant_in`] and
//!   [`with_zone`] are the host functions of `calendar.zoned_*` and
//!   `DateTime`.
//! * [`civil`] is the dates, times and offsets they compute with, and the
//!   ones of `nomi-host`'s calendar functions.
//!
//! Plain data goes in and out: the crate holds no Nomi value, and `nomi-host`
//! makes Nomi's of what it answers. Go looks for a zone in the machine's own
//! database before the one it embeds, and this crate has only the embedded
//! one, so its answers are the same everywhere.

pub mod civil;
mod moment;
mod zone;

pub use moment::{from_instant_in, in_zone, parse, with_zone, DateTime};
pub use zone::{names, release, Local, Zone};
