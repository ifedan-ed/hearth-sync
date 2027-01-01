//! The boot clock and this boot's id, as the engine's timeline reads them
//! (`Clock::monotonic_ns`, `Clock::boot_id`).

/// Nanoseconds since the computer started, time asleep included; never set
/// by anyone and never going back. (`CLOCK_MONOTONIC_RAW` is the system's
/// continuous time. `CLOCK_MONOTONIC` is moved when the clock is set, and
/// `CLOCK_UPTIME_RAW` stands still while the computer sleeps.)
#[must_use]
pub fn since_boot_ns() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the system writes one `timespec` into our variable.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &raw mut t) };
    u64::try_from(t.tv_sec)
        .unwrap_or(0)
        .saturating_mul(1_000_000_000)
        .saturating_add(u64::try_from(t.tv_nsec).unwrap_or(0))
}

/// This boot's id (`kern.bootsessionuuid`, a new UUID at every start);
/// empty where it cannot be read, which the engine takes as "cannot tell".
#[must_use]
pub fn boot_id() -> String {
    // 36 characters and the closing NUL.
    let mut text = [0u8; 64];
    let mut len = text.len();
    // SAFETY: the name is a C string; the value is read into `text`, whose
    // size is passed, and `len` is ours to be written; nothing is set.
    let r = unsafe {
        libc::sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            text.as_mut_ptr().cast(),
            &raw mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 {
        return String::new();
    }
    let end = text.iter().position(|b| *b == 0).unwrap_or(0);
    String::from_utf8_lossy(&text[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boot_clock_moves_on_and_the_boot_has_an_id() {
        let a = since_boot_ns();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(since_boot_ns() >= a + 10_000_000);
        let id = boot_id();
        assert_eq!(id.len(), 36, "{id}");
        assert_eq!(boot_id(), id);
    }
}
