//! A folder or a file that is the user's alone: the client's home, and
//! the files in it (the settings, the token, the state database).
//!
//! What "alone" means on Windows: the access list grants nobody but the
//! user who runs the client, and the system's own two accounts that can
//! read anything on the computer anyway (`SYSTEM` and the
//! `Administrators` group, as root can on Linux); the owner is the user
//! (or `Administrators`, which owns what an elevated administrator makes
//! where the computer is set so). A folder this crate makes gets a
//! protected list with the user alone, which every file made in it
//! inherits, so nothing in the home leans on where it was made.
//!
//! Invariants: `check` reads the access list as the system reports it
//! (its text form) and grants nothing by default: an entry of any other
//! account, an allowing entry of a kind it does not know, or a list that
//! cannot be read is a refusal with the reason.

use std::io;
use std::path::Path;

use windows_sys::Win32::Security::{GetFileSecurityW, SetFileSecurityW};

use crate::sid::{self, Descriptor};

/// `OWNER_SECURITY_INFORMATION`, `DACL_SECURITY_INFORMATION`,
/// `PROTECTED_DACL_SECURITY_INFORMATION`.
const OWNER: u32 = 0x1;
const DACL: u32 = 0x4;
const PROTECTED_DACL: u32 = 0x8000_0000;

/// The accounts besides the user that may hold an entry: `SYSTEM` and
/// `Administrators`.
const SYSTEM_ACCOUNTS: [&str; 2] = ["S-1-5-18", "S-1-5-32-544"];

/// A path as the zero-ended string the system reads (`\\?\` for a long
/// one is std's business; these are short paths in the user's profile).
fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt as _;
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// Makes the folder or file at `path` the user's alone: owned by the
/// user, with a protected access list holding one entry, the user with
/// full control (inherited by everything made in a folder).
///
/// # Errors
///
/// The system's error.
pub fn make(path: &Path) -> io::Result<()> {
    let user = sid::user_sid()?;
    // FA: all of a file's rights; OICI: files and folders made inside
    // inherit the entry. P: protected, nothing inherited from above.
    let sd = Descriptor::from_sddl(&format!("O:{user}D:P(A;OICI;FA;;;{user})"))?;
    let p = wide_path(path);
    // SAFETY: `p` is a live zero-ended path and `sd` a valid descriptor,
    // both for the call, which only reads them.
    if unsafe { SetFileSecurityW(p.as_ptr(), OWNER | DACL | PROTECTED_DACL, sd.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Whether the folder or file at `path` is the user's alone (the
/// module's text). `Ok(Err(why))` names what is not.
///
/// # Errors
///
/// The system's error when the access list cannot be read.
pub fn check(path: &Path) -> io::Result<Result<(), String>> {
    let user = sid::user_sid()?;
    let p = wide_path(path);
    let mut need = 0u32;
    // SAFETY: asking the size only (no buffer, length 0).
    unsafe {
        GetFileSecurityW(
            p.as_ptr(),
            OWNER | DACL,
            std::ptr::null_mut(),
            0,
            &raw mut need,
        )
    };
    if need == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0u64; (need as usize).div_ceil(8)];
    // SAFETY: the buffer is ours, at least `need` bytes and aligned for a
    // descriptor; its size is passed.
    let ok = unsafe {
        GetFileSecurityW(
            p.as_ptr(),
            OWNER | DACL,
            buf.as_mut_ptr().cast(),
            u32::try_from(buf.len() * 8).unwrap_or(u32::MAX),
            &raw mut need,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded: the buffer holds a valid descriptor.
    let text = unsafe { sid::to_sddl(buf.as_mut_ptr().cast(), OWNER | DACL) }?;
    // Accounts are compared as SIDs: the text form writes some by a short
    // name (the built-in Administrator is `LA`).
    Ok(judge(&text, &|a| sid::same_account(a, &user), &|a| {
        SYSTEM_ACCOUNTS.iter().any(|s| sid::same_account(a, s))
    }))
}

/// The judgement of `check` on a descriptor's text: `user` says whether
/// an account is the user, `system` whether it is one of the system's own.
fn judge(
    sddl: &str,
    user: &dyn Fn(&str) -> bool,
    system: &dyn Fn(&str) -> bool,
) -> Result<(), String> {
    let owner = sddl
        .strip_prefix("O:")
        .and_then(|rest| rest.split("D:").next())
        .ok_or_else(|| format!("no owner in {sddl}"))?;
    if !user(owner) && !sid::same_account(owner, "S-1-5-32-544") {
        return Err(format!("it belongs to another account ({owner})"));
    }
    let dacl = sddl
        .split_once("D:")
        .map(|(_, d)| d)
        .ok_or_else(|| "it has no access list, so everyone may enter".to_string())?;
    if dacl.starts_with("NO_ACCESS_CONTROL") {
        return Err("it has no access list, so everyone may enter".into());
    }
    for ace in dacl.split('(').skip(1) {
        let ace = ace.trim_end_matches(')');
        let fields: Vec<&str> = ace.split(';').collect();
        let (kind, account) = match fields.as_slice() {
            [kind, _, _, _, _, account, ..] => (*kind, *account),
            _ => return Err(format!("an entry it cannot read: ({ace})")),
        };
        // A denying entry takes nothing away from "alone". An entry that
        // applies only to what is made inside (flag IO) is judged as any
        // other: it would grant the files of the home.
        if kind == "D" {
            continue;
        }
        if kind != "A" {
            return Err(format!("an entry of a kind it does not know: ({ace})"));
        }
        if !user(account) && !system(account) {
            return Err(format!("another account may enter it ({account})"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const U: &str = "S-1-5-21-1-2-3-1001";

    fn j(sddl: &str) -> Result<(), String> {
        judge(sddl, &|a| sid::same_account(a, U), &|a| {
            SYSTEM_ACCOUNTS.iter().any(|s| sid::same_account(a, s))
        })
    }

    #[test]
    fn the_user_alone_and_the_systems_accounts_pass() {
        assert_eq!(j(&format!("O:{U}D:P(A;OICI;FA;;;{U})")), Ok(()));
        assert_eq!(
            j(&format!(
                "O:{U}D:(A;OICIID;FA;;;SY)(A;OICIID;FA;;;BA)(A;OICIID;FA;;;{U})"
            )),
            Ok(())
        );
        assert_eq!(j(&format!("O:BAD:P(A;;FA;;;{U})(D;;FA;;;WD)")), Ok(()));
    }

    #[test]
    fn anyone_else_is_named() {
        let other = j(&format!("O:{U}D:(A;OICI;FA;;;{U})(A;OICI;0x1200a9;;;BU)"));
        assert_eq!(other, Err("another account may enter it (BU)".into()));
        assert!(j(&format!("O:S-1-5-21-9D:(A;;FA;;;{U})")).is_err());
        assert!(j(&format!("O:{U}D:NO_ACCESS_CONTROL")).is_err());
        assert!(j(&format!("O:{U}D:(A;;FA;;;WD)")).is_err());
        assert!(j(&format!("O:{U}D:(OA;;FA;;;{U})")).is_err());
    }

    #[test]
    fn a_folder_made_private_is_judged_private_and_its_files_too() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().join("home");
        std::fs::create_dir(&home).unwrap();
        make(&home).unwrap();
        assert_eq!(check(&home).unwrap(), Ok(()));
        std::fs::write(home.join("token"), b"t").unwrap();
        assert_eq!(check(&home.join("token")).unwrap(), Ok(()));
        // Opened to the users of the computer: refused, with the account.
        let out = std::process::Command::new("icacls")
            .args([home.to_str().unwrap(), "/grant", "*S-1-5-32-545:(R)"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let why = check(&home).unwrap().unwrap_err();
        assert!(why.contains("BU") || why.contains("S-1-5-32-545"), "{why}");
    }
}
