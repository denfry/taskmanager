//! Ending processes safely: the PID is checked against the process's creation time first, so a
//! PID that was reused after the snapshot never gets terminated by mistake.

use std::fmt;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, HANDLE,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, IsProcessCritical, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
};
use windows::core::BOOL;

use crate::snapshot::ProcKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KillError {
    /// The process already exited (nothing to do).
    Gone,
    /// The PID now belongs to another process: the original exited and its PID was reused.
    Reused,
    /// Windows refused: the process belongs to another user or to the system.
    AccessDenied,
    /// Ending it would crash Windows (csrss, wininit and the like), or it is taskhawk itself.
    Protected,
    Other(String),
}

impl fmt::Display for KillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KillError::Gone => f.write_str("процесс уже завершился"),
            KillError::Reused => {
                f.write_str("процесс уже завершился, его PID занят другим процессом")
            }
            KillError::AccessDenied => {
                f.write_str("нет прав — нужен запуск от имени администратора")
            }
            KillError::Protected => {
                f.write_str("системный процесс, его завершение остановит Windows")
            }
            KillError::Other(e) => f.write_str(e),
        }
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Seconds since the Unix epoch, as sysinfo reports a process start time.
fn filetime_to_unix(ft: FILETIME) -> u64 {
    const TICKS_PER_SEC: u64 = 10_000_000;
    const EPOCH_DIFF_SECS: u64 = 11_644_473_600; // 1601-01-01 .. 1970-01-01
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    (ticks / TICKS_PER_SEC).saturating_sub(EPOCH_DIFF_SECS)
}

fn open(pid: u32) -> Result<Handle, KillError> {
    unsafe {
        OpenProcess(
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )
    }
    .map(Handle)
    .map_err(|e| {
        if e.code() == ERROR_INVALID_PARAMETER.to_hresult() {
            KillError::Gone
        } else if e.code() == ERROR_ACCESS_DENIED.to_hresult() {
            KillError::AccessDenied
        } else {
            KillError::Other(e.message())
        }
    })
}

pub fn terminate(target: ProcKey) -> Result<(), KillError> {
    // PID 0 (Idle) and 4 (System) cannot be ended; taskhawk does not end itself from the list.
    if target.pid == 0 || target.pid == 4 || target.pid == unsafe { GetCurrentProcessId() } {
        return Err(KillError::Protected);
    }
    let h = open(target.pid)?;
    unsafe {
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        if GetProcessTimes(h.0, &mut created, &mut exited, &mut kernel, &mut user).is_ok() {
            // sysinfo rounds to seconds; allow a second either way.
            if filetime_to_unix(created).abs_diff(target.start_time) > 1 {
                return Err(KillError::Reused);
            }
        }
        let mut critical = BOOL(0);
        if IsProcessCritical(h.0, &mut critical).is_ok() && critical.as_bool() {
            return Err(KillError::Protected);
        }
        TerminateProcess(h.0, 1).map_err(|e| {
            if e.code() == ERROR_ACCESS_DENIED.to_hresult() {
                KillError::AccessDenied
            } else {
                KillError::Other(e.message())
            }
        })
    }
}

/// The outcome of ending a set of processes, for one message to the user.
#[derive(Debug, Default)]
pub struct KillReport {
    pub ended: usize,
    pub already_gone: usize,
    pub failed: Vec<(ProcKey, KillError)>,
}

impl KillReport {
    pub fn needs_admin(&self) -> bool {
        self.failed
            .iter()
            .any(|(_, e)| *e == KillError::AccessDenied)
    }
}

pub fn terminate_all(targets: &[ProcKey]) -> KillReport {
    let mut report = KillReport::default();
    for t in targets {
        match terminate(*t) {
            Ok(()) => report.ended += 1,
            Err(KillError::Gone | KillError::Reused) => report.already_gone += 1,
            Err(e) => report.failed.push((*t, e)),
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_converts_to_unix_seconds() {
        // 2024-01-01T00:00:00Z = 1704067200 s; in FILETIME ticks: (1704067200 + 11644473600) * 1e7
        let ticks: u64 = (1_704_067_200 + 11_644_473_600) * 10_000_000;
        let ft = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        assert_eq!(filetime_to_unix(ft), 1_704_067_200);
    }

    #[test]
    fn system_pids_and_self_are_protected() {
        for pid in [0, 4, std::process::id()] {
            assert_eq!(
                terminate(ProcKey { pid, start_time: 0 }),
                Err(KillError::Protected)
            );
        }
    }

    #[test]
    fn a_wrong_start_time_is_treated_as_pid_reuse() {
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let wrong = ProcKey {
            pid: child.id(),
            start_time: 1,
        };
        assert_eq!(terminate(wrong), Err(KillError::Reused));
        assert!(
            child.try_wait().unwrap().is_none(),
            "the process must still be running"
        );
        child.kill().unwrap();
        let _ = child.wait();
    }

    #[test]
    fn a_matching_process_is_ended() {
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let mut sys = sysinfo::System::new();
        let pid = sysinfo::Pid::from_u32(child.id());
        sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
        let start_time = sys.process(pid).unwrap().start_time();
        assert_eq!(
            terminate(ProcKey {
                pid: child.id(),
                start_time
            }),
            Ok(())
        );
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(1));
    }
}
