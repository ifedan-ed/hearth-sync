//! The console's stop events (Ctrl-C, Ctrl-Break, the console window
//! closed, the user signing out, the computer shutting down) handed to
//! the host as one call, as SIGINT and SIGTERM are on Linux.
//!
//! Invariants: one handler for the process, set once (`on_stop`); it only
//! calls the host's function, which must only send news to the host's
//! loop (crates/cli: "one thread owns the engine"). For the closing,
//! sign-out and shut-down events the system ends the process soon after
//! the handler returns: the engine's recovery covers that, as a kill.

use std::sync::OnceLock;

use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::core::BOOL;

/// The host's function, given the event's number.
type Handler = Box<dyn Fn(u32) + Send + Sync>;

/// The one handler of the process.
static HANDLER: OnceLock<Handler> = OnceLock::new();

/// Called by the system on its own thread for each console event.
unsafe extern "system" fn routine(event: u32) -> BOOL {
    if let Some(h) = HANDLER.get() {
        h(event);
    }
    // Handled: the system does not run its default (ending the process)
    // for Ctrl-C and Ctrl-Break.
    1
}

/// Hands every stop event to `handler` from here on.
///
/// # Errors
///
/// When a handler was set already, or the system refuses.
pub fn on_stop(handler: impl Fn(u32) + Send + Sync + 'static) -> std::io::Result<()> {
    HANDLER
        .set(Box::new(handler))
        .map_err(|_| std::io::Error::other("a stop handler is set already"))?;
    // SAFETY: `routine` is a function of the right signature that lives
    // for the whole process; it reads only the handler set above.
    if unsafe { SetConsoleCtrlHandler(Some(routine), 1) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
