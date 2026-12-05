//! Private signed catalog sources (docs/private-sources.md).
pub(crate) mod cache;
// Registered only in the Windows handler list; the Linux build compiles it for its tests.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod commands;
pub(crate) mod effective;
pub(crate) mod entry;
pub(crate) mod fetch;
pub(crate) mod files;
pub(crate) mod images;
pub(crate) mod join;
pub(crate) mod key;
pub(crate) mod service;
pub(crate) mod state;
#[cfg(test)]
mod test_support;
pub(crate) mod verify;

#[cfg(windows)]
#[path = "private_sources/native_windows.rs"]
mod system;
#[cfg(not(windows))]
#[path = "private_sources/native_other.rs"]
mod system;
