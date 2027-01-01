//! The binding of `FSEvents`, the system's record of changed folders: one
//! stream over one folder and everything below it, handing what it says to
//! a channel.
//!
//! Bound by hand and not through a crate: it is a dozen C functions, and
//! the crates that bind them bring their own threads, run loops and event
//! types for more than is used here.
//!
//! Invariants:
//!
//! - A stream is made, started, stopped and freed here and nowhere else;
//!   no pointer leaves this module.
//! - The system calls `told` on the stream's own serial queue. What `told`
//!   is given to work with (the channel's sender) is freed only after the
//!   stream is invalidated and the queue has run empty, so no call is
//!   under way or can still come (`Stream::drop`).
//! - `told` copies what it is given and sends it: nothing of the system's
//!   is kept past the call, and it cannot block the system's thread.

use std::ffi::{CStr, c_char, c_void};
use std::io;
use std::sync::mpsc::Sender;

/// One thing the system told: a folder in which something changed, by its
/// absolute path, and the flags that came with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) path: Vec<u8>,
    pub(super) flags: u32,
}

/// `kFSEventStreamEventFlagMustScanSubDirs`: changes below the folder were
/// put together into this one.
pub(super) const MUST_SCAN_SUB_DIRS: u32 = 0x1;
/// `kFSEventStreamEventFlagUserDropped`, `...KernelDropped`: changes were
/// lost.
pub(super) const DROPPED: u32 = 0x2 | 0x4;
/// `kFSEventStreamEventFlagHistoryDone`: no change; what came before is
/// told, what follows is new.
pub(super) const HISTORY_DONE: u32 = 0x10;
/// `kFSEventStreamEventFlagRootChanged`: something on the watched path
/// itself was renamed or removed.
pub(super) const ROOT_CHANGED: u32 = 0x20;
/// `kFSEventStreamEventFlagMount`, `...Unmount`: a volume came to or left
/// the folder named.
pub(super) const MOUNTED: u32 = 0x40 | 0x80;

/// `kFSEventStreamCreateFlagNoDefer`: the first change after a rest is
/// told at once.
const NO_DEFER: u32 = 0x2;
/// `kFSEventStreamCreateFlagWatchRoot`: `ROOT_CHANGED` is told.
const WATCH_ROOT: u32 = 0x4;

/// How long the system gathers changes before it tells them, in seconds.
/// Short: the quiet period is the watcher's own, and the longer the system
/// gathers, the sooner it puts folders together (`MUST_SCAN_SUB_DIRS`).
const LATENCY_S: f64 = 0.05;

/// `FSEventStreamContext`: version 0, what the callback is given, and
/// three functions this module does without.
#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

/// `FSEventStreamCallback`.
type Callback =
    extern "C" fn(*const c_void, *mut c_void, usize, *mut c_void, *const u32, *const u64);

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    /// How an array holds objects (`CFArrayCallBacks`: a version and four
    /// functions), only ever pointed at.
    static kCFTypeArrayCallBacks: [usize; 5];
    fn CFRelease(object: *const c_void);
    fn CFStringCreateWithFileSystemRepresentation(
        allocator: *const c_void,
        path: *const c_char,
    ) -> *const c_void;
    fn CFArrayCreate(
        allocator: *const c_void,
        values: *const *const c_void,
        count: isize,
        callbacks: *const c_void,
    ) -> *const c_void;
}

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventsGetCurrentEventId() -> u64;
    fn FSEventStreamCreate(
        allocator: *const c_void,
        callback: Callback,
        context: *const Context,
        paths: *const c_void,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> *mut c_void;
    fn FSEventStreamSetDispatchQueue(stream: *mut c_void, queue: *mut c_void);
    fn FSEventStreamStart(stream: *mut c_void) -> u8;
    fn FSEventStreamStop(stream: *mut c_void);
    fn FSEventStreamInvalidate(stream: *mut c_void);
    fn FSEventStreamRelease(stream: *mut c_void);
}

// libSystem, which every program is linked with.
unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attributes: *const c_void) -> *mut c_void;
    fn dispatch_sync_f(queue: *mut c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    fn dispatch_release(object: *mut c_void);
}

/// A running stream. Dropping it ends it.
pub(super) struct Stream {
    events: *mut c_void,
    queue: *mut c_void,
    /// The sender `told` uses, owned by this value (`Box::into_raw`).
    told_to: *mut Sender<Vec<Change>>,
}

// SAFETY: `FSEvents` streams and dispatch queues may be used and freed from
// any thread, one at a time, which owning the value gives; the sender
// behind `told_to` is `Send` and `Sync`.
unsafe impl Send for Stream {}

/// What the system calls with changes.
extern "C" fn told(
    _stream: *const c_void,
    info: *mut c_void,
    count: usize,
    paths: *mut c_void,
    flags: *const u32,
    _ids: *const u64,
) {
    // An empty list is the watcher's own word for "stop".
    if count == 0 {
        return;
    }
    // SAFETY: `info` is the `told_to` of a stream not yet dropped (the
    // module's invariants), only ever read through a shared reference
    // while the stream lives.
    let told_to = unsafe { &*info.cast::<Sender<Vec<Change>>>() };
    let paths = paths.cast::<*const c_char>();
    let changes = (0..count)
        .map(|i| {
            // SAFETY: the system gives `count` flags and `count` C strings
            // (the stream is made without `UseCFTypes`), valid for this
            // call; both are copied here.
            unsafe {
                Change {
                    path: CStr::from_ptr(*paths.add(i)).to_bytes().to_vec(),
                    flags: *flags.add(i),
                }
            }
        })
        .collect();
    // Nobody listens any more: the watcher is ending.
    let _ = told_to.send(changes);
}

/// Work that does nothing, for waiting until a queue has run empty.
extern "C" fn nothing(_: *mut c_void) {}

impl Stream {
    /// Tells `to` of every change in and below the folder at `path` (its
    /// own path, no link in it) from this call on.
    pub(super) fn start(path: &CStr, to: Sender<Vec<Change>>) -> io::Result<Stream> {
        let failed = || io::Error::other("the system's watch of the folder could not be started");
        // SAFETY: every pointer given is live for the call it is given to,
        // and every object made is either owned by the value returned or
        // released here (the array holds the string, and the stream what
        // it needs of the array, by their own counts). The context is
        // copied by `FSEventStreamCreate`; its `info` outlives the stream
        // (the module's invariants).
        unsafe {
            // Changes from this number on, not "from now": the number is
            // taken before the stream is made, so nothing falls between.
            let since = FSEventsGetCurrentEventId();
            let text = CFStringCreateWithFileSystemRepresentation(std::ptr::null(), path.as_ptr());
            if text.is_null() {
                return Err(failed());
            }
            let held = (&raw const kCFTypeArrayCallBacks).cast();
            let paths = CFArrayCreate(std::ptr::null(), &raw const text, 1, held);
            CFRelease(text);
            if paths.is_null() {
                return Err(failed());
            }
            let told_to = Box::into_raw(Box::new(to));
            let context = Context {
                version: 0,
                info: told_to.cast(),
                retain: std::ptr::null(),
                release: std::ptr::null(),
                copy_description: std::ptr::null(),
            };
            let stream = FSEventStreamCreate(
                std::ptr::null(),
                told,
                &raw const context,
                paths,
                since,
                LATENCY_S,
                NO_DEFER | WATCH_ROOT,
            );
            CFRelease(paths);
            if stream.is_null() {
                drop(Box::from_raw(told_to));
                return Err(failed());
            }
            let queue = dispatch_queue_create(c"hearth-sync-events".as_ptr(), std::ptr::null());
            FSEventStreamSetDispatchQueue(stream, queue);
            let started = FSEventStreamStart(stream) != 0;
            let made = Stream {
                events: stream,
                queue,
                told_to,
            };
            // Dropped on failure: the same way down as a running one.
            if started { Ok(made) } else { Err(failed()) }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the stream and the queue are this value's own and live.
        // After `Invalidate` the system queues no further call; the empty
        // work run on the same serial queue returns once every call queued
        // before it has ended; only then is the sender freed.
        unsafe {
            FSEventStreamStop(self.events);
            FSEventStreamInvalidate(self.events);
            dispatch_sync_f(self.queue, std::ptr::null_mut(), nothing);
            FSEventStreamRelease(self.events);
            dispatch_release(self.queue);
            drop(Box::from_raw(self.told_to));
        }
    }
}
