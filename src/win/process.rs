//! Ending processes safely: the PID is checked against the process's creation time first, so a
//! PID that was reused after the snapshot never gets terminated by mistake.

use std::fmt;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, HANDLE,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, IsProcessCritical, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
};
use windows::core::BOOL;

use super::sysproc::filetime_ticks;
use crate::snapshot::ProcKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KillError {
    /// The process already exited (nothing to do).
    Gone,
    /// The PID now belongs to another process: the original exited and its PID was reused.
    Reused,
    /// Windows refused: the process belongs to another user or to the system.
    AccessDenied,
    /// Ending it would crash Windows (csrss, wininit and the like), or it is taskmanager itself.
    Protected,
    Other(String),
}

impl fmt::Display for KillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KillError::Gone => f.write_str(crate::text::kill_gone()),
            KillError::Reused => f.write_str(crate::text::kill_reused()),
            KillError::AccessDenied => f.write_str(crate::text::kill_access_denied()),
            KillError::Protected => f.write_str(crate::text::kill_protected()),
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
    // PID 0 (Idle) and 4 (System) cannot be ended; taskmanager does not end itself from the list.
    if target.pid == 0 || target.pid == 4 || target.pid == unsafe { GetCurrentProcessId() } {
        return Err(KillError::Protected);
    }
    let h = open(target.pid)?;
    unsafe {
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        if GetProcessTimes(h.0, &mut created, &mut exited, &mut kernel, &mut user).is_ok() {
            // The snapshot carries the same FILETIME, so the match is exact.
            if filetime_ticks(created) != target.start_time {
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
        // the creation time as the collector reads it, so this also checks that it matches GetProcessTimes
        let start_time = crate::win::sysproc::processes(&mut Vec::new())
            .unwrap()
            .into_iter()
            .find(|p| p.pid == child.id())
            .unwrap()
            .create_time;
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
