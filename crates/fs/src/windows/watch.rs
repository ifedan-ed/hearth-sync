//! The Windows watcher: one `ReadDirectoryChangesW` on the root folder
//! for the whole tree (docs/sync.md 3.3; docs/client.md, "crates/fs on
//! Windows").
//!
//! It runs on a thread of its own and hands the host the same hints as
//! the Linux watcher (`crate::watch::WatchEvent`): "this folder changed"
//! (after a quiet period, so a save in progress is one hint), "events were
//! lost, scan everything", and "the watcher has stopped". A hint is never
//! a fact: the engine lists the folder and compares.
//!
//! Invariants:
//!
//! - One watch covers the root and every folder below it, made before the
//!   watcher is handed to the host, so no folder is ever unwatched and
//!   `Limit` and `Unwatched` are never told. The system reports changes
//!   below the root's folder on its volume; it does not report through a
//!   junction or a link, which the engine does not sync (3.9).
//! - The changes are read into a buffer of 64 KiB, the most a network
//!   share takes. When more came between two reads than it holds, the
//!   system says that it lost them (zero bytes, or
//!   `ERROR_NOTIFY_ENUM_DIR`): `Overflow` is told at once, and since the
//!   one watch was never off, the scan it asks for and the hints that
//!   follow leave no gap.
//! - A hint not yet told is kept by path. A folder renamed in the quiet
//!   period takes its pending hints, and those below it, to its new path.
//! - The engine's own folder `.hearthsync` at the root is never hinted:
//!   its temporary files are not the person's.
//! - The host is never left believing in a watcher that is gone. When the
//!   root's path no longer leads to the folder watched (removed, moved, a
//!   disk taken away) or the system fails the read, `Stopped` is told as
//!   the last thing and the thread ends: at once where the system ends
//!   the read (the folder removed), within `Timing::root_check` where it
//!   does not (the folder moved, which a watch keeps following).

use std::collections::BTreeMap;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Instant;

use hearth_sync_core::names::{ENGINE_DIR, LocalName, LocalPath};
use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, HANDLE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES,
    FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_INFORMATION,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, ReadDirectoryChangesW,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
};

use super::names;
use crate::watch::{Timing, WatchEvent};

/// `ERROR_NOTIFY_ENUM_DIR`: the system lost changes (its own buffer was
/// full); the folder must be read again.
const ERROR_NOTIFY_ENUM_DIR: u32 = 1022;
/// `WAIT_OBJECT_0`, `WAIT_TIMEOUT`.
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;

/// The running watcher. Dropping it stops the thread.
pub struct Watcher {
    /// Set to stop the thread.
    stop: Event,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watcher")
    }
}

/// An event object of the system (manual reset, not set at first).
struct Event(OwnedHandle);

impl Event {
    fn new() -> std::io::Result<Event> {
        // SAFETY: no attributes and no name (null); on success the call
        // returns a new handle that nothing else owns.
        let h: HANDLE = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if h.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: a new, valid handle of ours (checked not null above).
        Ok(Event(unsafe { OwnedHandle::from_raw_handle(h) }))
    }

    fn set(&self) {
        // SAFETY: the handle is a live event of ours.
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }

    fn try_clone(&self) -> std::io::Result<Event> {
        Ok(Event(self.0.try_clone()?))
    }
}

impl Watcher {
    /// Starts watching the folder at `root` (absolute) and everything
    /// below it, handing hints to `sink` on the watcher's thread.
    ///
    /// # Errors
    ///
    /// The system's error when the root cannot be opened or watched.
    pub fn start(
        root: &Path,
        timing: Timing,
        sink: Box<dyn FnMut(WatchEvent) + Send>,
    ) -> std::io::Result<Watcher> {
        use std::os::windows::fs::OpenOptionsExt as _;
        let dir = std::fs::OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY | 0x0010_0000) // SYNCHRONIZE
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
            .open(root)?;
        let dir = OwnedHandle::from(dir);
        let held = super::WindowsFs::identity_of(&dir)
            .map(|(id, _)| id)
            .ok_or_else(|| std::io::Error::other("the root cannot be read"))?;
        let stop = Event::new()?;
        let mut state = State {
            root: root.to_path_buf(),
            dir,
            held,
            done: Event::new()?,
            ov: Overlapped(Box::default()),
            armed: false,
            buf: vec![0u64; 64 * 1024 / 8],
            pending: BTreeMap::new(),
            timing,
            sink,
        };
        // The watch is placed before the host gets the watcher: what
        // changes from here on is told.
        state.arm()?;
        let stop_rd = stop.try_clone()?;
        let thread = std::thread::Builder::new()
            .name("hearth-sync-watch".into())
            .spawn(move || state.run(&stop_rd))?;
        Ok(Watcher {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.set();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct State {
    /// The root's path, to see whether it still leads to the folder held.
    root: PathBuf,
    /// The root folder, opened for overlapped reads of its changes.
    dir: OwnedHandle,
    /// The root folder's identity (volume serial, file id).
    held: super::Identity,
    /// Set by the system when a read of changes is done.
    done: Event,
    /// The record of the read under way, at one address (boxed) for as
    /// long as the system may write into it.
    ov: Overlapped,
    /// Whether a read is under way: `buf` and `ov` are then the system's.
    armed: bool,
    /// The buffer the system writes changes into, aligned as it must be
    /// (u64 here; the system asks u32).
    buf: Vec<u64>,
    /// Folders to tell: (first untold change, last change).
    pending: BTreeMap<LocalPath, (Instant, Instant)>,
    timing: Timing,
    sink: Box<dyn FnMut(WatchEvent) + Send>,
}

/// The overlapped record of the read under way, boxed so it stays at one
/// address while the system may write into it.
struct Overlapped(Box<OVERLAPPED>);

// SAFETY: the record holds only integers and the handle of our own event
// (`State::done`), which any thread may use; the watcher's state, and the
// record with it, is moved to the watcher's thread once, before any read
// is started from there, and used by that thread alone after.
unsafe impl Send for Overlapped {}

/// What one wait ended with.
enum Woken {
    /// The host asked the watcher to stop.
    Stop,
    /// A read of changes is done.
    Changes,
    /// The wait's time passed.
    Timeout,
    /// The wait itself failed.
    Failed,
}

impl Drop for State {
    /// The read under way is cancelled and waited for before the buffer
    /// and the record are freed (finding 3 of the review of 2026-12-15).
    fn drop(&mut self) {
        self.disarm();
    }
}

/// What the system is asked to tell: names made, removed and renamed,
/// files and folders, sizes, writes, attributes and creation times.
const FILTER: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
    | FILE_NOTIFY_CHANGE_DIR_NAME
    | FILE_NOTIFY_CHANGE_SIZE
    | FILE_NOTIFY_CHANGE_LAST_WRITE
    | FILE_NOTIFY_CHANGE_ATTRIBUTES
    | FILE_NOTIFY_CHANGE_CREATION;

impl State {
    /// Starts one read of changes of the whole tree (overlapped: it
    /// returns at once, and `done` is set when changes came).
    fn arm(&mut self) -> std::io::Result<()> {
        *self.ov.0 = OVERLAPPED::default();
        self.ov.0.hEvent = self.done.0.as_raw_handle();
        let len = u32::try_from(self.buf.len() * 8).unwrap_or(u32::MAX);
        // SAFETY: `dir` is open for overlapped listing; the buffer and the
        // overlapped record are ours and stay at their addresses, unread
        // and unmoved, until the read is done or cancelled and waited for
        // (`armed` says so; `disarm` waits, and `State`'s drop calls it on
        // every way the state ends, an unwinding panic included). The bytes-returned pointer is
        // null, as an overlapped call allows; no completion routine.
        let ok = unsafe {
            ReadDirectoryChangesW(
                self.dir.as_raw_handle(),
                self.buf.as_mut_ptr().cast(),
                len,
                1,
                FILTER,
                std::ptr::null_mut(),
                &raw mut *self.ov.0,
                None,
            )
        };
        if ok == 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(i32::try_from(ERROR_IO_PENDING).unwrap_or(997)) {
                return Err(e);
            }
        }
        self.armed = true;
        Ok(())
    }

    /// Cancels the read under way, if any, and waits until the system no
    /// longer writes into the buffer.
    fn disarm(&mut self) {
        if !self.armed {
            return;
        }
        let mut n = 0u32;
        // SAFETY: the handle and the record are those of the read under
        // way; after the cancel, waiting for the result (`bWait` 1)
        // returns once the system is done with the buffer and the record.
        unsafe {
            CancelIoEx(self.dir.as_raw_handle(), &raw const *self.ov.0);
            GetOverlappedResult(
                self.dir.as_raw_handle(),
                &raw const *self.ov.0,
                &raw mut n,
                1,
            );
        }
        self.armed = false;
    }

    /// The thread's loop: wait for changes or the next due hint, until
    /// stopped. Whenever it ends by itself, `Stopped` is told first.
    fn run(mut self, stop: &Event) {
        let mut next_check = Instant::now() + self.timing.root_check;
        loop {
            let wake = self.next_due().map_or(next_check, |d| d.min(next_check));
            let ms = u32::try_from(wake.saturating_duration_since(Instant::now()).as_millis())
                .unwrap_or(INFINITE - 1);
            let flow = match self.wait(stop, ms) {
                Woken::Stop => {
                    self.disarm();
                    return;
                }
                Woken::Changes => self.take_changes(),
                Woken::Timeout => true,
                Woken::Failed => false,
            };
            let mut go = flow;
            if go && Instant::now() >= next_check {
                next_check = Instant::now() + self.timing.root_check;
                go = self.root_is_there();
            }
            if !go {
                self.disarm();
                (self.sink)(WatchEvent::Stopped);
                return;
            }
            self.tell_due();
        }
    }

    /// Waits for changes, the stop, or `ms` milliseconds.
    fn wait(&self, stop: &Event, ms: u32) -> Woken {
        let handles = [self.done.0.as_raw_handle(), stop.0.as_raw_handle()];
        // SAFETY: both handles are live events of ours; the count is the
        // array's length.
        let r = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, ms) };
        match r {
            WAIT_OBJECT_0 => Woken::Changes,
            r if r == WAIT_OBJECT_0 + 1 => Woken::Stop,
            WAIT_TIMEOUT => Woken::Timeout,
            _ => Woken::Failed,
        }
    }

    /// Reads what the finished read brought, notes the folders, and
    /// starts the next read. False when the watcher cannot go on.
    fn take_changes(&mut self) -> bool {
        let mut n = 0u32;
        // SAFETY: the record is that of the read that `done` says is
        // finished; not waiting (`bWait` 0).
        let ok = unsafe {
            GetOverlappedResult(
                self.dir.as_raw_handle(),
                &raw const *self.ov.0,
                &raw mut n,
                0,
            )
        };
        self.armed = false;
        if ok == 0 {
            let e = std::io::Error::last_os_error();
            // The system lost changes: told, and the watch goes on. Any
            // other failure (the folder removed, the disk gone) ends it.
            if e.raw_os_error().and_then(|c| u32::try_from(c).ok()) == Some(ERROR_NOTIFY_ENUM_DIR) {
                (self.sink)(WatchEvent::Overflow);
            } else {
                return false;
            }
        } else if n == 0 {
            // More changes came than the buffer holds: they are lost.
            (self.sink)(WatchEvent::Overflow);
        } else {
            self.note(usize::try_from(n).unwrap_or(0));
        }
        self.arm().is_ok()
    }

    /// Notes the folders of the `len` bytes of change records in `buf`.
    fn note(&mut self, len: usize) {
        let bytes = (self.buf.len() * 8).min(len);
        let base = self.buf.as_ptr().cast::<u8>();
        let head = std::mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName);
        let mut at = 0usize;
        let mut renamed_from: Option<Vec<LocalName>> = None;
        while at + head <= bytes {
            // SAFETY: `at + head` is within the bytes the system wrote; it
            // writes each record at a u32-aligned offset and `buf` is
            // u64-aligned; `read_unaligned` copies the head's integers out
            // whatever the alignment.
            let rec = unsafe {
                base.add(at)
                    .cast::<FILE_NOTIFY_INFORMATION>()
                    .read_unaligned()
            };
            let name_len = rec.FileNameLength as usize;
            if at + head + name_len > bytes {
                break;
            }
            let mut units = vec![0u16; name_len / 2];
            // SAFETY: the name's bytes lie within what the system wrote
            // (checked above); copied into `units`, which holds them.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    base.add(at + head),
                    units.as_mut_ptr().cast::<u8>(),
                    name_len / 2 * 2,
                );
            }
            let parts: Vec<LocalName> = units
                .split(|&u| u == u16::from(b'\\'))
                .filter(|p| !p.is_empty())
                .map(names::from_wide)
                .collect();
            if !Self::is_engines(&parts) && !parts.is_empty() {
                // A record may carry an item's short (8.3) name (the
                // system's documented behaviour): the folders on its way
                // are read as the long names the engine knows, or, where
                // that cannot be done (a folder is gone), everything is
                // scanned (finding 6).
                let Some(parts) = self.long_names(parts) else {
                    (self.sink)(WatchEvent::Overflow);
                    if rec.NextEntryOffset == 0 {
                        break;
                    }
                    at += rec.NextEntryOffset as usize;
                    continue;
                };
                match rec.Action {
                    FILE_ACTION_RENAMED_OLD_NAME => renamed_from = Some(parts.clone()),
                    FILE_ACTION_RENAMED_NEW_NAME => {
                        if let Some(old) = renamed_from.take() {
                            if self.may_hide_a_pending_folder(&old) {
                                (self.sink)(WatchEvent::Overflow);
                            }
                            self.carry(&old, &parts);
                        }
                    }
                    _ => {}
                }
                // The folder that holds the name that changed.
                self.hint(LocalPath(parts[..parts.len() - 1].to_vec()));
            }
            if rec.NextEntryOffset == 0 {
                break;
            }
            at += rec.NextEntryOffset as usize;
        }
    }

    /// The path with every folder on the way that may be a short name read
    /// as its long name; none when one cannot be read so. The last name
    /// stays as told: only its folder is hinted, and the item may be gone
    /// (Word's `~WRD0001.tmp` at every save, which looks like a short name:
    /// with the item asked for, each save had everything scanned).
    fn long_names(&self, parts: Vec<LocalName>) -> Option<Vec<LocalName>> {
        let shorts = parts[..parts.len().saturating_sub(1)]
            .iter()
            .any(|p| super::names::to_wide(p).is_ok_and(|w| super::names::may_be_short_name(&w)));
        if !shorts {
            return Some(parts);
        }
        let mut out = Vec::with_capacity(parts.len());
        let mut at: Option<OwnedHandle> = None;
        let last = parts.len() - 1;
        for (i, p) in parts.into_iter().enumerate() {
            if i == last {
                out.push(p);
                break;
            }
            let w = super::names::to_wide(&p).ok()?;
            let opened = super::nt::open(
                Some(at.as_ref().unwrap_or(&self.dir)),
                &w,
                FILE_LIST_DIRECTORY | 0x80, // FILE_READ_ATTRIBUTES
                super::nt::Share::All,
                super::nt::Disposition::Open,
                super::nt::Kind::Folder,
            )
            .ok()?;
            out.push(names::from_wide(&super::nt::own_name(&opened).ok()?));
            at = Some(opened);
        }
        Some(out)
    }

    /// Whether a rename told under the old name `old`, which may be a
    /// short one, may be of a folder whose pending hints are kept under its
    /// long name: `carry` would not find them.
    fn may_hide_a_pending_folder(&self, old: &[LocalName]) -> bool {
        let Some((last, folder)) = old.split_last() else {
            return false;
        };
        super::names::to_wide(last).is_ok_and(|w| super::names::may_be_short_name(&w))
            && self
                .pending
                .keys()
                .any(|k| k.0.len() > folder.len() && k.0.starts_with(folder))
    }

    /// Whether a changed path is in the engine's own folder at the root.
    fn is_engines(parts: &[LocalName]) -> bool {
        parts
            .first()
            .is_some_and(|f| f.0.eq_ignore_ascii_case(ENGINE_DIR.as_bytes()))
    }

    /// A folder renamed from `old` to `new`: its pending hints, and those
    /// below it, are told under the new path.
    fn carry(&mut self, old: &[LocalName], new: &[LocalName]) {
        let moved: Vec<LocalPath> = self
            .pending
            .keys()
            .filter(|k| k.0.starts_with(old))
            .cloned()
            .collect();
        for k in moved {
            if let Some(v) = self.pending.remove(&k) {
                let mut to = new.to_vec();
                to.extend_from_slice(&k.0[old.len()..]);
                self.pending.insert(LocalPath(to), v);
            }
        }
    }

    /// Notes a folder as changed now.
    fn hint(&mut self, path: LocalPath) {
        let now = Instant::now();
        self.pending
            .entry(path)
            .and_modify(|(_, last)| *last = now)
            .or_insert((now, now));
    }

    /// When the earliest pending folder is due.
    fn next_due(&self) -> Option<Instant> {
        self.pending
            .values()
            .map(|(first, last)| (*last + self.timing.quiet).min(*first + self.timing.max_delay))
            .min()
    }

    /// Hands over every folder that is due.
    fn tell_due(&mut self) {
        let now = Instant::now();
        let due: Vec<LocalPath> = self
            .pending
            .iter()
            .filter(|(_, (first, last))| {
                *last + self.timing.quiet <= now || *first + self.timing.max_delay <= now
            })
            .map(|(p, _)| p.clone())
            .collect();
        for p in due {
            self.pending.remove(&p);
            (self.sink)(WatchEvent::Folder(p));
        }
    }

    /// Whether the root's path still leads to the folder watched, and that
    /// folder is not being removed.
    fn root_is_there(&self) -> bool {
        let Some((ours, removing)) = super::WindowsFs::identity_of(&self.dir) else {
            return false;
        };
        let Ok(now) = super::open_folder(&self.root) else {
            return false;
        };
        let at_path = super::WindowsFs::identity_of(&now).map(|(id, _)| id);
        !removing && ours == self.held && at_path == Some(self.held)
    }
}
