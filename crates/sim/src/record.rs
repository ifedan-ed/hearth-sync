//! What a run reports as it goes: the seam between the runner and any
//! second judge.
//!
//! The runner knows nothing of the reference model. After every event it
//! calls a `Recorder` with what happened (`SimEvent`) and a read-only view
//! of the whole world (`WorldView`). The model's adapter (`crate::model`,
//! feature `model`) is one recorder: it turns each event into a step of the
//! model's trace with a snapshot. Nothing of the engine's internals passes
//! this seam: only the disk, Hearth, the requests and the engine's
//! documented observation (docs/observation.md).
//!
//! Invariants:
//!
//! - A recorder sees every event of a run, in the order it happened, each
//!   with the world as it is after it; it can change nothing (the view is
//!   read-only). The events of one engine step come after the call that
//!   says the step begins, which shows the world as the step found it.
//! - What the runner does never depends on the recorder: a run with one
//!   and a run without give the same log.

use std::cell::RefCell;
use std::rc::Rc;

use hearth_sync_core::ids::Hash;
use hearth_sync_core::observe::Observation;

use crate::disk::{DiskMoment, SimDisk};
use crate::hearth::Hearth;
use crate::link::Logged;
use crate::scenario::{Act, Admin, Fault, Side};

/// One thing that happened in a run.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // made once per event and handed to one recorder; a box would cost an allocation per request
pub enum SimEvent {
    /// A person acted; `applied` is false when the act was skipped.
    Person {
        /// Where.
        side: Side,
        /// What.
        act: Act,
        /// Whether it happened.
        applied: bool,
    },
    /// The operator acted; `applied` is false when the act changed
    /// nothing (its target was not there).
    Admin {
        /// What.
        op: Admin,
        /// Whether it changed anything.
        applied: bool,
    },
    /// A fault was set or happened.
    Fault {
        /// Which device.
        device: String,
        /// What.
        fault: Fault,
    },
    /// A pause was confirmed: recorded at each pause a "go on" answers
    /// (a confirmation said before the pause is recorded when it comes).
    Confirm {
        /// Which device.
        device: String,
    },
    /// The disk refused an engine's call on a file another program holds
    /// open (the model's `DiskRefused`; sync.md 3.10): nothing changed.
    DiskRefused {
        /// Which device.
        device: String,
        /// The file's path, as on the disk.
        path: String,
        /// Why: `in_use`.
        reason: String,
    },
    /// The person pressed "Remove" on a `no_trash` listing (R52).
    Remove {
        /// Which device.
        device: String,
        /// The listed item's path, as on disk.
        path: String,
    },
    /// A request an engine made, with its outcome.
    Request {
        /// Which device.
        device: String,
        /// The request.
        logged: Logged,
        /// The last request of its engine step: what the step did to its
        /// device's disk and state is shown from this record on, and
        /// before it the device as the step found it.
        last: bool,
    },
    /// Hearth was restored from its backup between a device's plan of a
    /// write and that write's arrival (`fault restore-under-write`): the
    /// operator's `admin restore` at that moment, with Hearth as it left
    /// it.
    RestoreUnderWrite {
        /// The device whose write it landed under.
        device: String,
        /// Hearth right after the restore.
        after: Rc<crate::hearth::Picture>,
    },
    /// Hearth's guard found a database put back by hand and renewed every
    /// storage's epoch (6.8, R29), at a request or at a restart: the
    /// moment the restore becomes visible (the lead's ruling on MQ11).
    RestoreFound {
        /// The device whose request the guard found it at; none when it
        /// was found at a restart, outside any engine step.
        device: Option<String>,
        /// Hearth right then.
        after: Rc<crate::hearth::Picture>,
    },
    /// The device's sync root went inside one of its engine steps, at a
    /// disk call (`fault root-vanish-at`). Recorded in its place among
    /// the step's requests (after those sent while the root was there),
    /// and never as part of a request's record: a step in which the root
    /// goes sends no request in the model's trace (docs/model-needs.md).
    RootWent {
        /// Which device.
        device: String,
    },
    /// An engine changed its disk in a way a reader could see.
    Disk {
        /// Which device.
        device: String,
        /// For people reading a counterexample.
        what: String,
    },
    /// The engine's process died (a `crash` fault, a power cut, a kill at
    /// a request, a cut inside a database write), recorded after what that
    /// life did in its last step, or stopped cleanly between two steps (a
    /// `reboot`). What the engine does next is a new life.
    Died {
        /// Which device.
        device: String,
    },
    /// An engine committed something that changes what it shows of
    /// itself (its synced tree, its listings) in a step with no request
    /// and no change on disk.
    Note {
        /// Which device.
        device: String,
        /// For people reading a counterexample.
        what: String,
    },
    /// The run is settled: faults stopped, every device quiet.
    Settled,
    /// The run passed a bound (a settle that does not end, a proven
    /// loop) and stops here.
    Stuck {
        /// Which bound, for people.
        reason: String,
    },
}

/// One device as a recorder may see it.
pub struct DeviceView<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its disk.
    pub disk: &'a SimDisk,
    /// The disk as it stood at a moment inside the engine step being
    /// recorded (another program's write, `fault edit-after-rename`): the
    /// records of the step up to that moment show its files, folders
    /// and trash from here, not from `disk`; none at every other record.
    pub moment: Option<&'a DiskMoment>,
    /// The engine's observation now (none while no engine runs).
    pub obs: Option<&'a Observation>,
    /// Whether it has network.
    pub online: bool,
    /// How long its machine has been on over all its boots, microseconds
    /// (`SimClock::on_time_ns`): R1's quiet day for the model.
    pub on_time_us: i64,
    /// Contents another program wrote into a file at one of the engine's
    /// places during the engine step being recorded (`fault
    /// edit-after-rename`), to be shown in its temporary places at that
    /// step's records; empty outside them.
    pub written_under_temporary: &'a [Hash],
}

/// The whole world, read-only, at one moment.
pub struct WorldView<'a> {
    /// Hearth.
    pub hearth: &'a Rc<RefCell<Hearth>>,
    /// Every device.
    pub devices: Vec<DeviceView<'a>>,
}

/// Something that wants every event of a run.
pub trait Recorder {
    /// Called once before the first event, with the world as it starts.
    fn start(&mut self, world: &WorldView<'_>);
    /// Called after each event, with the world as it is after it.
    fn event(&mut self, event: SimEvent, world: &WorldView<'_>);
    /// Called when an engine step of `device` begins, with the world as
    /// that engine finds it (after any race's change of the person's, and
    /// before the step does anything). The events of the step follow.
    fn step_begins(&mut self, device: &str, world: &WorldView<'_>);
    /// Whether each request is to carry Hearth as that request left it
    /// (`Logged::after`).
    fn wants_pictures(&self) -> bool;
}

/// A recorder that keeps nothing (runs judged by the engine's guarantee
/// functions alone).
pub struct NoRecorder;

impl Recorder for NoRecorder {
    fn start(&mut self, _world: &WorldView<'_>) {}
    fn event(&mut self, _event: SimEvent, _world: &WorldView<'_>) {}
    fn step_begins(&mut self, _device: &str, _world: &WorldView<'_>) {}
    fn wants_pictures(&self) -> bool {
        false
    }
}
