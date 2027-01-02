//! The engine's settings. One explicit value per thing (the quality
//! standard): the host passes every one; `Config::recommended` fills in the
//! values the plan sets, each named and explained here, so nothing is a
//! hidden default buried in code.

use crate::volume::Volume;

/// Every setting of one sync root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The device's name as given at sign-in; it goes into conflict copies'
    /// names, cleaned and cut to 30 characters (3.5.1).
    pub device_name: String,
    /// The root's volume: the facts the host's probe measured at this
    /// start, and the rules built from them (`volume::Volume`). The engine
    /// stores the facts with the root and stops if a later start's differ
    /// (docs/sync.md 3.8; `PauseReason::VolumeChanged`).
    pub volume: Volume,
    /// The ignore patterns (3.14), gitignore syntax.
    pub ignore: Vec<String>,
    /// A plan that would remove more than this many files, on the device
    /// and on Hearth together, pauses once and asks (3.11; the threshold
    /// of Nextcloud's client, `deleteFilesThreshold`, and its default).
    pub mass_change_count: u64,
    /// Bytes kept free on the volume besides a download (3.10).
    pub disk_reserve_bytes: u64,
    /// Files up to this size go in one request; larger ones in a session
    /// (3.6; also capped by the server's `bodyMax`).
    pub small_file_max: u64,
    /// The chunk size to start from (3.6), raised to keep within the
    /// server's chunk count and lowered to its `chunkMax`.
    pub chunk_size: u64,
    /// The size of one download range (3.6).
    pub range_size: u64,
    /// A new local file at least this big is first looked for on Hearth by
    /// its hash, to copy instead of upload (3.4, sync-api.md 12).
    pub copy_check_min: u64,
    /// The first retry delay after a failure, in milliseconds (3.10).
    pub backoff_base_ms: u64,
    /// The longest retry delay, in milliseconds (3.10: five minutes).
    pub backoff_cap_ms: u64,
    /// The safety-net full scan's interval, in seconds (3.3: six hours).
    pub rescan_interval_s: u64,
    /// How long an item a read found gone from its folder is held as
    /// missing before the quiet rule may confirm it gone, in seconds: the
    /// watcher gathers a folder's events for at most 5 s (3.3), so the
    /// news of the folder a moved item entered can come up to that long
    /// after the news of the folder it left. A full scan begun after it
    /// went missing confirms it sooner (docs/core-design.md, "Missing,
    /// not yet confirmed").
    pub missing_confirm_s: u64,
    /// Where only a full scan confirms a missing item gone
    /// (`Event::OnlyAFullScanConfirms`): how long after the end of a scan
    /// made for that the next one may begin, in seconds, so that a person
    /// who keeps deleting does not have the whole tree walked without a
    /// pause. What goes missing meanwhile is confirmed together. Four
    /// times what the reads of the last one took, where that is longer,
    /// an hour at most.
    pub confirm_scan_gap_s: u64,
    /// How often items listed as "wait for a change" are tried anyway, in
    /// seconds (3.10's slow timer).
    pub problem_retry_s: u64,
    /// How often an item Hearth refused for a lock is tried again, in
    /// seconds: nothing tells a device that a lock was released
    /// (sync-api.md 7), and a person waits for the file. One request an
    /// item; `locks_a_period` bounds them where many wait.
    pub lock_retry_s: u64,
    /// How many items listed for a lock are tried in one `lock_retry_s`.
    /// Where more wait, they take turns; one that goes through lets the
    /// next ones follow at once (`Engine::whose_turn`).
    pub locks_a_period: usize,
    /// While items wait for space on the device's disk, how often free
    /// space is measured again, in seconds; the items that fit then are
    /// planned again with no act of the person (I10). A measurement is a
    /// local call, no request.
    pub space_check_s: u64,
    /// How often a file that keeps changing while hashed is tried before it
    /// is listed as still being written (3.3).
    pub hash_attempts: u32,
    /// How many operations may be planned and in flight at once: bounds
    /// memory on a first sync of a million files (3.12). Uploads that only
    /// wait for a write to show are left out, at most as many again
    /// (`engine/late_writes.rs`).
    pub max_ops_in_flight: usize,
    /// How many requests of file content are under way at once, to
    /// Hearth and from it (uploads, chunks, reads): the one setting of the
    /// parallel transfers. 1 sends them one after another.
    pub parallel_transfers: usize,
    /// How many transfers one step advances together (`exec::group`): the
    /// small files that share batches and flushes. Bounds the length of a
    /// step.
    pub group_ops: usize,
    /// How many downloads one step puts in place (a new file's landing,
    /// or the swap of a file that replaces another): how many changes of
    /// the synced folder a person could see happen in one step. The
    /// simulator sets 1: its reference model reads one visible change of
    /// the disk a step (docs/model-needs.md).
    pub placements_a_step: usize,
    /// The most bytes of file content one step holds for the requests it
    /// groups: bodies read to be sent, and answers asked for. Bounds the
    /// memory of the parallel transfers and the batches; a single request
    /// larger than this still goes, alone.
    pub group_bytes: u64,
    /// How many flushes of files and folders are under way at once when a
    /// step flushes for many downloads (`Fs::sync_many`).
    pub flushes_at_once: usize,
    /// How long one `wait` request lasts, in seconds (capped by the
    /// server's `waitMax`).
    pub wait_s: u32,
}

/// The recommended `Config::parallel_transfers`: four requests of file
/// content at once. Enough to fill an ordinary line and to share the
/// server's flushes; few enough that a slow line still moves each of
/// them within its time limit, and that what the transfers hold in
/// memory stays a few chunks.
pub const RECOMMENDED_PARALLEL_TRANSFERS: usize = 4;

/// A setting the engine refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// A size or count is zero where it cannot be.
    Zero(&'static str),
}

impl Config {
    /// The values the plan sets, for a device name and a probed volume.
    #[must_use]
    pub fn recommended(device_name: &str, volume: Volume) -> Config {
        Config {
            device_name: device_name.to_owned(),
            volume,
            ignore: crate::ignore::DEFAULT_RULES
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            mass_change_count: 100,
            disk_reserve_bytes: 1 << 30,
            small_file_max: 8 << 20,
            chunk_size: 8 << 20,
            range_size: 8 << 20,
            copy_check_min: 1 << 20,
            backoff_base_ms: 1000,
            backoff_cap_ms: 300_000,
            rescan_interval_s: 6 * 3600,
            missing_confirm_s: 10,
            confirm_scan_gap_s: 60,
            problem_retry_s: 3600,
            lock_retry_s: 120,
            locks_a_period: 20,
            space_check_s: 60,
            hash_attempts: 5,
            max_ops_in_flight: 1000,
            parallel_transfers: RECOMMENDED_PARALLEL_TRANSFERS,
            group_ops: 512,
            placements_a_step: 512,
            group_bytes: 32 << 20,
            flushes_at_once: 16,
            wait_s: 55,
        }
    }

    /// Checks the settings; the engine will not start on bad ones.
    ///
    /// # Errors
    ///
    /// A `ConfigError` naming the first setting that is refused.
    pub fn validate(&self) -> Result<(), ConfigError> {
        for (v, name) in [
            (self.small_file_max, "small_file_max"),
            (self.chunk_size, "chunk_size"),
            (self.range_size, "range_size"),
            (self.backoff_base_ms, "backoff_base_ms"),
            (self.backoff_cap_ms, "backoff_cap_ms"),
            (self.max_ops_in_flight as u64, "max_ops_in_flight"),
            (self.parallel_transfers as u64, "parallel_transfers"),
            (self.group_ops as u64, "group_ops"),
            (self.placements_a_step as u64, "placements_a_step"),
            (self.group_bytes, "group_bytes"),
            (self.flushes_at_once as u64, "flushes_at_once"),
            (u64::from(self.hash_attempts), "hash_attempts"),
            (self.space_check_s, "space_check_s"),
            (self.lock_retry_s, "lock_retry_s"),
            (self.locks_a_period as u64, "locks_a_period"),
        ] {
            if v == 0 {
                return Err(ConfigError::Zero(name));
            }
        }
        Ok(())
    }
}
