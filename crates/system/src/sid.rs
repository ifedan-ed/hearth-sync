//! The user this process runs as, by its SID, and security descriptors
//! made from and read as their text form (SDDL), so no access list is
//! built by hand.
//!
//! Invariants: every buffer the system allocates for us (`LocalAlloc`) is
//! freed once, by `Local`'s drop; no pointer into one outlives it.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{FromRawHandle as _, OwnedHandle};

use windows_sys::Win32::Foundation::{HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// `SDDL_REVISION_1`.
const SDDL_REVISION_1: u32 = 1;

/// A buffer the system allocated for us with `LocalAlloc`, freed when
/// dropped.
pub(crate) struct Local(pub(crate) *mut c_void);

// SAFETY: the buffer is ours alone (no other owner, no thread affinity:
// `LocalAlloc` memory may be used and freed from any thread), so moving
// the owner to another thread is sound; it is never shared.
unsafe impl Send for Local {}

impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from a call that allocates with
            // `LocalAlloc` and gives the caller the duty to free it; it is
            // freed here once, and nothing holds it after.
            unsafe { LocalFree(self.0) };
        }
    }
}

/// A zero-ended UTF-16 string.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The zero-ended UTF-16 string at `p`, as text.
///
/// # Safety
///
/// `p` must point to a zero-ended UTF-16 string that lives for the call.
unsafe fn read_wide(p: *const u16) -> String {
    let mut len = 0usize;
    // SAFETY: the caller promises a zero-ended string: every unit read up
    // to and including the zero is within it.
    while unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` units from `p` are the string's (counted above).
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
}

/// The SID of the user this process runs as, in its text form
/// (`S-1-5-21-...`).
///
/// # Errors
///
/// The system's error.
pub(crate) fn user_sid() -> io::Result<String> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the current process's pseudo-handle needs no closing; on
    // success the system writes a new token handle, which we then own.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle of ours (the call succeeded).
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    use std::os::windows::io::AsRawHandle as _;
    let mut len = 0u32;
    // SAFETY: asking the size only (no buffer, length 0); the system
    // writes the length it needs.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            std::ptr::null_mut(),
            0,
            &raw mut len,
        )
    };
    let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
    // SAFETY: the buffer is ours, at least `len` bytes, and aligned for a
    // `TOKEN_USER` (u64); its size in bytes is passed.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buf.as_mut_ptr().cast(),
            u32::try_from(buf.len() * 8).unwrap_or(u32::MAX),
            &raw mut len,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so the buffer starts with a
    // `TOKEN_USER` whose SID points into the same buffer, which lives
    // until the end of this function.
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: `sid` is valid (above); on success the system allocates the
    // text with `LocalAlloc` and gives it to us.
    if unsafe { ConvertSidToStringSidW(sid, &raw mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let text = Local(text.cast());
    // SAFETY: the system wrote a zero-ended string there.
    Ok(unsafe { read_wide(text.0.cast()) })
}

/// A security descriptor made from its text form, freed when dropped.
pub(crate) struct Descriptor(Local);

impl Descriptor {
    /// The descriptor `sddl` describes.
    ///
    /// # Errors
    ///
    /// The system's error (a text it does not read).
    pub(crate) fn from_sddl(sddl: &str) -> io::Result<Descriptor> {
        let text = wide(sddl);
        let mut sd: *mut c_void = std::ptr::null_mut();
        // SAFETY: `text` is a live zero-ended string; on success the
        // system allocates the descriptor with `LocalAlloc` and gives it
        // to us; the size is not asked (null).
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &raw mut sd,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Descriptor(Local(sd)))
    }

    /// The descriptor, for a call that reads it.
    pub(crate) fn as_ptr(&self) -> *mut c_void {
        self.0.0
    }
}

/// The text form of the parts `what` of the descriptor at `sd`.
///
/// # Safety
///
/// `sd` must point to a valid security descriptor for the call.
pub(crate) unsafe fn to_sddl(sd: *mut c_void, what: u32) -> io::Result<String> {
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: the caller promises a valid descriptor; on success the
    // system allocates the text with `LocalAlloc` and gives it to us.
    let ok = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd,
            SDDL_REVISION_1,
            what,
            &raw mut text,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let text = Local(text.cast());
    // SAFETY: the system wrote a zero-ended string there.
    Ok(unsafe { read_wide(text.0.cast()) })
}

/// Whether the owner of an open item is the user this process runs as.
///
/// # Errors
///
/// The system's error.
pub(crate) fn owner_is_this_user(file: &std::fs::File) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Security::{GetKernelObjectSecurity, OWNER_SECURITY_INFORMATION};
    // A descriptor with an owner alone: a head and one SID of 68 bytes at
    // most.
    let mut buf = [0u64; 32];
    let mut need = 0u32;
    // SAFETY: the file is open; the buffer is ours, aligned for a
    // descriptor, and its size in bytes is passed.
    let ok = unsafe {
        GetKernelObjectSecurity(
            file.as_raw_handle(),
            OWNER_SECURITY_INFORMATION,
            buf.as_mut_ptr().cast(),
            u32::try_from(buf.len() * 8).unwrap_or(0),
            &raw mut need,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded: a valid descriptor, live for the call.
    let text = unsafe { to_sddl(buf.as_mut_ptr().cast(), OWNER_SECURITY_INFORMATION) }?;
    Ok(text
        .strip_prefix("O:")
        .is_some_and(|owner| user_sid().is_ok_and(|user| same_account(owner, &user))))
}

/// Whether two accounts written in a descriptor's text form are one: a
/// SID (`S-1-5-...`) or a well-known short name (`LA`, `SY`, `BA`), which
/// the system writes for some accounts, compared as the SIDs they stand
/// for. A text that names no account is no match.
pub(crate) fn same_account(a: &str, b: &str) -> bool {
    use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
    use windows_sys::Win32::Security::EqualSid;
    let sid = |t: &str| -> Option<Local> {
        let w = wide(t);
        let mut p: *mut c_void = std::ptr::null_mut();
        // SAFETY: `w` is a live zero-ended string; on success the system
        // allocates the SID with `LocalAlloc` and gives it to us.
        (unsafe { ConvertStringSidToSidW(w.as_ptr(), &raw mut p) } != 0).then(|| Local(p))
    };
    match (sid(a), sid(b)) {
        // SAFETY: both are valid SIDs the system just made, live for the call.
        (Some(x), Some(y)) => (unsafe { EqualSid(x.0, y.0) }) != 0,
        _ => false,
    }
}
