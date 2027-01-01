//! The host's calls of Windows and macOS that std does not offer (crates/system's
//! README): the control pipe, private folders and files, the console's
//! stop, the boot clock. Each module states what it keeps; every `unsafe`
//! block is one system call (or the reading of what it wrote into a
//! buffer of ours) and says why it is sound. Of these
//! macOS has the boot clock alone; on Linux the crate is empty.

#[cfg(windows)]
pub mod clock;
#[cfg(target_os = "macos")]
#[path = "clock_macos.rs"]
pub mod clock;
#[cfg(windows)]
pub mod console;
#[cfg(windows)]
pub mod pipe;
#[cfg(windows)]
pub mod private;
#[cfg(windows)]
mod sid;
