//! The boot clock and this boot's number, as the engine's timeline reads
//! them (`Clock::monotonic_ns`, `Clock::boot_id`).

use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::WindowsProgramming::QueryInterruptTime;

use crate::sid::wide;

/// Nanoseconds since the computer started, time asleep and hibernated
/// included; never set by anyone and never going back (the interrupt
/// time, in 100 ns steps).
#[must_use]
pub fn since_boot_ns() -> u64 {
    let mut t = 0u64;
    // SAFETY: the system writes one u64 into our variable.
    unsafe { QueryInterruptTime(&raw mut t) };
    t.saturating_mul(100)
}

/// This boot's number as the system counts boots
/// (`...\Memory Management\PrefetchParameters\BootId`, one more at every
/// start), as text; empty where it cannot be read, which the engine takes
/// as "cannot tell".
#[must_use]
pub fn boot_id() -> String {
    let key = wide(
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters",
    );
    let value = wide("BootId");
    let mut n = 0u32;
    let mut len = 4u32;
    // SAFETY: both strings are live and zero-ended; the value is read into
    // our u32, whose size is passed; only a DWORD is accepted.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut n).cast(),
            &raw mut len,
        )
    };
    if r == 0 {
        format!("boot-{n}")
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boot_clock_moves_on_and_the_boot_has_a_number() {
        let a = since_boot_ns();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(since_boot_ns() >= a + 10_000_000);
        let id = boot_id();
        assert!(id.starts_with("boot-"), "{id}");
        assert_eq!(boot_id(), id);
    }
}
