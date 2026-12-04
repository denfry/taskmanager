//! The background collector: one thread that refreshes system data on a fixed interval and
//! publishes immutable snapshots. Nothing here runs on the UI thread, so a slow system call
//! (a hung process, a handle we cannot open) delays the next snapshot, never the window.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use futures::channel::mpsc;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::snapshot::{ProcInfo, Snapshot};

pub const INTERVAL: Duration = Duration::from_secs(1);

/// Starts the collector thread. The channel holds at most a couple of snapshots: when the UI
/// falls behind, new snapshots are dropped rather than queued, so it always catches up to
/// fresh data instead of replaying stale ones. The thread ends when the receiver is dropped.
pub fn spawn() -> mpsc::Receiver<Arc<Snapshot>> {
    let (mut tx, rx) = mpsc::channel::<Arc<Snapshot>>(1);
    thread::Builder::new()
        .name("taskhawk-collector".into())
        .spawn(move || {
            let mut state = Collector::new();
            loop {
                let started = Instant::now();
                // A panic inside one pass (a bug or an odd process) must not kill data collection.
                match catch_unwind(AssertUnwindSafe(|| state.collect())) {
                    Ok(snap) => match tx.try_send(Arc::new(snap)) {
                        Ok(()) => {}
                        Err(e) if e.is_full() => log::debug!("UI is behind, snapshot dropped"),
                        Err(_) => break, // the window is gone
                    },
                    Err(_) => {
                        log::error!("collection pass panicked; starting over with a fresh state");
                        state = Collector::new();
                    }
                }
                thread::sleep(INTERVAL.saturating_sub(started.elapsed()));
            }
        })
        .expect("spawn collector thread");
    rx
}

struct Collector {
    sys: System,
    last_refresh: Option<Instant>,
}

impl Collector {
    fn new() -> Self {
        Self {
            sys: System::new(),
            last_refresh: None,
        }
    }

    fn collect(&mut self) -> Snapshot {
        let started = Instant::now();
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_disk_usage()
            .with_exe(UpdateKind::OnlyIfNotSet);
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, kind);

        // Disk counters are deltas since the previous refresh; turn them into a rate.
        let now = Instant::now();
        let secs = self
            .last_refresh
            .map(|t| now.duration_since(t).as_secs_f64())
            .filter(|s| *s > 0.05);
        self.last_refresh = Some(now);

        let cores = self.sys.cpus().len().max(1) as f32;
        let procs = self
            .sys
            .processes()
            .values()
            .map(|p| {
                let d = p.disk_usage();
                let disk_bps = match secs {
                    Some(s) => ((d.read_bytes + d.written_bytes) as f64 / s) as u64,
                    None => 0,
                };
                ProcInfo {
                    pid: p.pid().as_u32(),
                    parent: p.parent().map(|pp| pp.as_u32()),
                    name: p.name().to_string_lossy().into_owned(),
                    exe: p
                        .exe()
                        .filter(|e| !e.as_os_str().is_empty())
                        .map(|e| Arc::new(e.to_path_buf())),
                    start_time: p.start_time(),
                    cpu: (p.cpu_usage() / cores).clamp(0.0, 100.0),
                    memory: p.memory(),
                    disk_bps,
                }
            })
            .collect();

        Snapshot {
            taken: now,
            procs,
            cpu_total: self.sys.global_cpu_usage().clamp(0.0, 100.0),
            mem_used: self.sys.used_memory(),
            mem_total: self.sys.total_memory(),
            collect_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "diagnostic: prints live data"]
    fn print_live_sample() {
        let mut c = Collector::new();
        c.collect();
        std::thread::sleep(Duration::from_millis(1500));
        let s = c.collect();
        let mut by_cpu: Vec<_> = s.procs.iter().collect();
        by_cpu.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap());
        for p in by_cpu.iter().take(5) {
            println!(
                "cpu {:>6.2} mem {:>12} pid {:>6} {} exe={:?}",
                p.cpu, p.memory, p.pid, p.name, p.exe
            );
        }
        let with_exe = s.procs.iter().filter(|p| p.exe.is_some()).count();
        println!(
            "total {} with exe {} cpu_total {}",
            s.procs.len(),
            with_exe,
            s.cpu_total
        );
        for _ in 0..3 {
            std::thread::sleep(Duration::from_secs(1));
            let s = c.collect();
            let sum: f32 = s.procs.iter().filter(|p| p.pid != 0).map(|p| p.cpu).sum();
            println!("sum procs {sum:.2} total {:.2}", s.cpu_total);
        }
        for p in s
            .procs
            .iter()
            .filter(|p| p.name == "bash.exe" || p.name == "AnyDesk.exe")
            .take(3)
        {
            println!("check pid {} mem {} exe {:?}", p.pid, p.memory, p.exe);
        }
    }
}
