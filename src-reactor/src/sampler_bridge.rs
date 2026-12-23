//! Live bridge to `argus_app::sampler::Sampler` delivering real `argus_core::Snapshot`s.
//! Zero mocked or custom collectors — 100% powered by Argus's shared `crates/`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use argus_app::channel::Channel;
use argus_app::sampler::{Control, Sampler};
use argus_core::{Collector, MetaStore, Snapshot};
use argus_service::RuleRunner;

pub struct SamplerBridge {
    sampler: Sampler,
    latest: Arc<Mutex<Option<Arc<Snapshot>>>>,
    seq: Arc<AtomicU64>,
    on_next: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>,
    history_dir: PathBuf,
    record_history: bool,
    history_started: AtomicBool,
}

impl SamplerBridge {
    pub fn start(initial_interval: Duration, identifier: &str, record_history: bool) -> Self {
        let meta = MetaStore::new();
        let rules = Arc::new(RuleRunner::inactive());
        let sampler = Sampler::spawn(move || Collector::new(meta), rules);

        let latest: Arc<Mutex<Option<Arc<Snapshot>>>> = Arc::new(Mutex::new(None));
        let seq = Arc::new(AtomicU64::new(0));
        let on_next: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>> = Arc::new(Mutex::new(None));

        let latest_tx = latest.clone();
        let seq_tx = seq.clone();
        let on_next_tx = on_next.clone();
        let channel = Channel::new(move |snap: Snapshot| {
            let s = snap.seq;
            if let Ok(mut guard) = latest_tx.lock() {
                *guard = Some(Arc::new(snap));
            }
            seq_tx.store(s, Ordering::Release);
            if let Ok(mut cb) = on_next_tx.lock()
                && let Some(wake) = cb.take()
            {
                wake();
            }
            Ok(())
        });

        // Subscribe triggers the initial snapshot immediately (Control::Subscribe sets forced = true).
        // History DB initialization (`SetHistoryDir`) is intentionally deferred until after
        // Snapshot #1 renders so SQLite WAL/dir setup never adds latency to TTW / TTPL.
        sampler.send(Control::SetInterval(initial_interval));
        sampler.send(Control::Subscribe(channel));

        let history_dir = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(identifier)
            .join("history");

        Self {
            sampler,
            latest,
            seq,
            on_next,
            history_dir,
            record_history,
            history_started: AtomicBool::new(false),
        }
    }

    /// Initializes persisted history recording once after the first UI frame has rendered.
    pub fn enable_history_deferred(&self) {
        if !self.record_history {
            return;
        }
        if self
            .history_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = std::fs::create_dir_all(&self.history_dir);
            self.sampler
                .send(Control::SetHistoryDir(Some(self.history_dir.clone())));
        }
    }

    /// Registers a one-shot wake callback invoked immediately when a snapshot newer than
    /// `after_seq` arrives (zero 250 ms polling overhead and 0 ms wake latency for TTPL).
    pub fn notify_next_snapshot(&self, after_seq: u64, f: impl FnOnce() + Send + 'static) {
        if self.latest_seq() != after_seq {
            f();
            return;
        }
        if let Ok(mut cb) = self.on_next.lock() {
            if self.latest_seq() != after_seq {
                drop(cb);
                f();
            } else {
                *cb = Some(Box::new(f));
            }
        }
    }

    pub fn history_dir(&self) -> &std::path::Path {
        &self.history_dir
    }

    pub fn latest_seq(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }

    pub fn latest(&self) -> Option<Arc<Snapshot>> {
        self.latest.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_interval(&self, interval: Duration) {
        self.sampler.send(Control::SetInterval(interval));
    }

    pub fn set_paused(&self, paused: bool) {
        self.sampler.send(Control::SetPaused(paused));
    }

    pub fn refresh(&self) {
        self.sampler.send(Control::Refresh);
    }

    pub fn set_extra_counters(&self, enabled: bool) {
        self.sampler.send(Control::SetExtraCounters {
            rows: if enabled {
                argus_core::ExtraCounters::All
            } else {
                argus_core::ExtraCounters::Off
            },
            fill: enabled,
        });
    }

    pub fn shutdown(&self) {
        self.sampler.shutdown();
    }
}

impl Drop for SamplerBridge {
    fn drop(&mut self) {
        self.sampler.shutdown();
    }
}
