//! Opt-in developer measurements. No clock reads or protocol changes in normal builds.
use std::io::{self, Write};

#[derive(Default)]
pub(crate) struct Timings {
    #[cfg(feature = "test-timings")]
    stages: std::collections::BTreeMap<&'static str, (usize, u128)>,
}

impl Timings {
    pub(super) fn from_env() -> Self {
        #[cfg(feature = "test-timings")]
        if std::env::var_os("KOVENC_TEST_TIMINGS").as_deref() == Some(std::ffi::OsStr::new("1")) {
            return Self {
                stages: [
                    "prepare", "discover", "recheck", "entry", "emit", "link", "run",
                ]
                .into_iter()
                .map(|name| (name, (0, 0)))
                .collect(),
            };
        }
        Self::default()
    }

    pub(crate) fn measure<T>(&mut self, _name: &'static str, operation: impl FnOnce() -> T) -> T {
        #[cfg(feature = "test-timings")]
        if let Some((count, ns)) = self.stages.get_mut(_name) {
            let start = std::time::Instant::now();
            let result = operation();
            *ns += start.elapsed().as_nanos();
            *count += 1;
            return result;
        }
        operation()
    }

    // Use exactly the interval reported in the public event.
    pub(super) fn record_run(&mut self, _elapsed: std::time::Duration) {
        #[cfg(feature = "test-timings")]
        if let Some((count, ns)) = self.stages.get_mut("run") {
            *count += 1;
            *ns += _elapsed.as_nanos();
        }
    }

    pub(super) fn publish(self, _err: &mut dyn Write) -> io::Result<()> {
        #[cfg(feature = "test-timings")]
        if !self.stages.is_empty() {
            let stages: serde_json::Map<_, _> = self
                .stages
                .into_iter()
                .map(|(name, (count, ns))| {
                    (name.into(), serde_json::json!({"count": count, "ns": ns}))
                })
                .collect();
            writeln!(
                _err,
                "{}",
                serde_json::json!({"schema": "koven.test-timings/1", "stages": stages})
            )?;
        }
        Ok(())
    }
}
