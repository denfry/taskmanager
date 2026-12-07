//! Turning a snapshot into table rows: filtering, sorting, the process tree and grouping by
//! application. Pure functions over plain data, so they are unit-tested without a window.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use crate::snapshot::{ProcInfo, ProcKey, Snapshot};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    /// Every process on its own row.
    #[default]
    List,
    /// Processes under their parents.
    Tree,
    /// Processes of one executable under one expandable row.
    Apps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Pid,
    Cpu,
    Memory,
    Io,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub desc: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            desc: false,
        }
    }
}

/// What a row stands for. Stable across snapshots, so selection and expansion survive refreshes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Proc(ProcKey),
    /// An application group, keyed by its lowercased executable path (or name when the path is hidden).
    App(String),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub key: RowKey,
    pub name: String,
    pub pid: Option<u32>,
    pub exe: Option<Arc<PathBuf>>,
    pub cpu: f32,
    pub memory: u64,
    pub io_bps: u64,
    pub depth: u16,
    /// The row can be expanded (it has children / members).
    pub expandable: bool,
    pub expanded: bool,
    /// Processes the row stands for: 1 for a process, the member count for a group.
    pub members: u32,
}

#[derive(Debug, Default)]
pub struct ViewState {
    pub mode: ViewMode,
    pub sort: Sort,
    /// Lowercased search text; empty shows everything.
    pub filter: String,
    /// Tree mode: processes whose children are hidden.
    pub collapsed: HashSet<ProcKey>,
    /// Apps mode: groups that are open.
    pub expanded_apps: HashSet<String>,
}

fn matches(p: &ProcInfo, filter: &str) -> bool {
    filter.is_empty()
        || p.name.to_lowercase().contains(filter)
        || p.pid.to_string().starts_with(filter)
}

fn cmp_f32(a: f32, b: f32) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// Compares two rows by the sort key, falling back to name and PID so the order is total and
/// rows with equal values do not swap places between refreshes.
fn cmp_rows(a: &Row, b: &Row, sort: Sort) -> Ordering {
    let by_name = || {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.pid.cmp(&b.pid))
    };
    let primary = match sort.key {
        SortKey::Name => by_name(),
        SortKey::Pid => a.pid.cmp(&b.pid),
        SortKey::Cpu => cmp_f32(a.cpu, b.cpu),
        SortKey::Memory => a.memory.cmp(&b.memory),
        SortKey::Io => a.io_bps.cmp(&b.io_bps),
    };
    let primary = if sort.desc {
        primary.reverse()
    } else {
        primary
    };
    primary.then_with(by_name)
}

fn proc_row(p: &ProcInfo, depth: u16) -> Row {
    Row {
        key: RowKey::Proc(p.key()),
        name: p.name.clone(),
        pid: Some(p.pid),
        exe: p.exe.clone(),
        cpu: p.cpu,
        memory: p.memory,
        io_bps: p.io_bps,
        depth,
        expandable: false,
        expanded: false,
        members: 1,
    }
}

/// The parent a process really has in this snapshot. A recorded parent PID is ignored when
/// that PID now belongs to a process started later than the child (the real parent exited and
/// its PID was reused), and a process is never its own parent (PID 0 on Windows).
pub fn real_parents(procs: &[ProcInfo]) -> Vec<Option<usize>> {
    let by_pid: HashMap<u32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    procs
        .iter()
        .map(|p| {
            let pi = *by_pid.get(&p.parent?)?;
            let parent = &procs[pi];
            (parent.pid != p.pid && parent.start_time <= p.start_time).then_some(pi)
        })
        .collect()
}

pub fn build_rows(snap: &Snapshot, view: &ViewState) -> Vec<Row> {
    match view.mode {
        ViewMode::List => {
            let mut rows: Vec<Row> = snap
                .procs
                .iter()
                .filter(|p| matches(p, &view.filter))
                .map(|p| proc_row(p, 0))
                .collect();
            rows.sort_by(|a, b| cmp_rows(a, b, view.sort));
            rows
        }
        ViewMode::Tree => build_tree(snap, view),
        ViewMode::Apps => build_apps(snap, view),
    }
}

fn build_tree(snap: &Snapshot, view: &ViewState) -> Vec<Row> {
    let procs = &snap.procs;
    let parents = real_parents(procs);
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); procs.len()];
    let mut roots = Vec::new();
    for (i, parent) in parents.iter().enumerate() {
        match parent {
            Some(pi) => children[*pi].push(i),
            None => roots.push(i),
        }
    }

    // While searching, keep matches and their ancestors, so a match is shown in its place.
    let visible: Option<HashSet<usize>> = (!view.filter.is_empty()).then(|| {
        let mut keep = HashSet::new();
        for (i, p) in procs.iter().enumerate() {
            if matches(p, &view.filter) {
                let mut cur = Some(i);
                while let Some(c) = cur {
                    if !keep.insert(c) {
                        break;
                    }
                    cur = parents[c];
                }
            }
        }
        keep
    });
    let shown = |i: &usize| visible.as_ref().is_none_or(|v| v.contains(i));

    let sort_ix = |ixs: &mut Vec<usize>| {
        ixs.sort_by(|a, b| {
            cmp_rows(
                &proc_row(&procs[*a], 0),
                &proc_row(&procs[*b], 0),
                view.sort,
            )
        });
    };

    let mut out = Vec::with_capacity(procs.len());
    let mut roots: Vec<usize> = roots.into_iter().filter(|i| shown(i)).collect();
    sort_ix(&mut roots);
    // Iterative depth-first walk: a deep tree must not overflow the stack.
    let mut stack: Vec<(usize, u16)> = roots.into_iter().rev().map(|i| (i, 0)).collect();
    while let Some((i, depth)) = stack.pop() {
        let p = &procs[i];
        let mut kids: Vec<usize> = children[i].iter().copied().filter(|c| shown(c)).collect();
        let mut row = proc_row(p, depth);
        row.expandable = !kids.is_empty();
        // A search opens the branches it matched in.
        row.expanded = row.expandable && (visible.is_some() || !view.collapsed.contains(&p.key()));
        out.push(row);
        if out.last().is_some_and(|r| r.expanded) {
            sort_ix(&mut kids);
            stack.extend(kids.into_iter().rev().map(|c| (c, depth.saturating_add(1))));
        }
    }
    out
}

/// The group a process belongs to in Apps mode.
pub fn app_key(p: &ProcInfo) -> String {
    match &p.exe {
        Some(exe) => exe.to_string_lossy().to_lowercase(),
        None => p.name.to_lowercase(),
    }
}

fn build_apps(snap: &Snapshot, view: &ViewState) -> Vec<Row> {
    let mut groups: HashMap<String, Vec<&ProcInfo>> = HashMap::new();
    for p in snap.procs.iter().filter(|p| matches(p, &view.filter)) {
        groups.entry(app_key(p)).or_default().push(p);
    }

    let mut heads: Vec<(Row, Vec<&ProcInfo>)> = groups
        .into_iter()
        .map(|(key, members)| {
            if let [only] = members.as_slice() {
                return (proc_row(only, 0), Vec::new());
            }
            let first = members
                .iter()
                .min_by_key(|p| (p.start_time, p.pid))
                .expect("group is not empty");
            let head = Row {
                key: RowKey::App(key.clone()),
                name: first.name.clone(),
                pid: None,
                exe: first.exe.clone(),
                cpu: members.iter().map(|p| p.cpu).sum::<f32>().min(100.0),
                memory: members.iter().map(|p| p.memory).sum(),
                io_bps: members.iter().map(|p| p.io_bps).sum(),
                depth: 0,
                expandable: true,
                expanded: !view.filter.is_empty() || view.expanded_apps.contains(&key),
                members: members.len() as u32,
            };
            (head, members)
        })
        .collect();
    heads.sort_by(|a, b| cmp_rows(&a.0, &b.0, view.sort));

    let mut out = Vec::new();
    for (head, members) in heads {
        let expanded = head.expanded;
        out.push(head);
        if expanded {
            let mut kids: Vec<Row> = members.iter().map(|p| proc_row(p, 1)).collect();
            kids.sort_by(|a, b| cmp_rows(a, b, view.sort));
            out.extend(kids);
        }
    }
    out
}

/// Processes a row stands for: the process itself, or every member of an application group.
pub fn row_targets(snap: &Snapshot, key: &RowKey) -> Vec<ProcKey> {
    match key {
        RowKey::Proc(k) => snap
            .procs
            .iter()
            .any(|p| p.key() == *k)
            .then_some(*k)
            .into_iter()
            .collect(),
        RowKey::App(app) => snap
            .procs
            .iter()
            .filter(|p| app_key(p) == *app)
            .map(|p| p.key())
            .collect(),
    }
}

/// A process and all its descendants, deepest first, so children are ended before their parent
/// and cannot be re-parented away in between.
pub fn tree_targets(snap: &Snapshot, root: ProcKey) -> Vec<ProcKey> {
    let procs = &snap.procs;
    let Some(root_ix) = procs.iter().position(|p| p.key() == root) else {
        return Vec::new();
    };
    let parents = real_parents(procs);
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); procs.len()];
    for (i, parent) in parents.iter().enumerate() {
        if let Some(pi) = parent {
            children[*pi].push(i);
        }
    }
    let mut order = Vec::new();
    let mut stack = vec![root_ix];
    let mut seen = HashSet::new();
    while let Some(i) = stack.pop() {
        if seen.insert(i) {
            order.push(i);
            stack.extend(children[i].iter().copied());
        }
    }
    order.into_iter().rev().map(|i| procs[i].key()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn p(pid: u32, parent: Option<u32>, name: &str, start: u64, cpu: f32, mem: u64) -> ProcInfo {
        ProcInfo {
            pid,
            parent,
            name: name.into(),
            exe: Some(Arc::new(PathBuf::from(format!("C:\\Apps\\{name}")))),
            start_time: start,
            cpu,
            memory: mem,
            io_bps: 0,
        }
    }

    fn snap(procs: Vec<ProcInfo>) -> Snapshot {
        Snapshot {
            taken: Instant::now(),
            procs,
            threads: 0,
            cpu_total: 0.0,
            mem_used: 0,
            mem_total: 0,
            devices: Default::default(),
            mem_committed: None,
            mem_cached: None,
            uptime_secs: 0,
            collect_ms: 0,
        }
    }

    fn names(rows: &[Row]) -> Vec<(&str, u16)> {
        rows.iter().map(|r| (r.name.as_str(), r.depth)).collect()
    }

    fn sample() -> Snapshot {
        snap(vec![
            p(1, None, "init.exe", 10, 0.0, 10),
            p(2, Some(1), "shell.exe", 11, 5.0, 200),
            p(3, Some(2), "chrome.exe", 12, 20.0, 500),
            p(4, Some(3), "chrome.exe", 13, 1.0, 100),
            p(5, Some(1), "Agent.exe", 14, 2.0, 50),
        ])
    }

    #[test]
    fn list_sorts_by_name_case_insensitively_then_pid() {
        let rows = build_rows(&sample(), &ViewState::default());
        assert_eq!(
            rows.iter().map(|r| r.pid.unwrap()).collect::<Vec<_>>(),
            vec![5, 3, 4, 1, 2]
        );
    }

    #[test]
    fn list_sorts_by_cpu_descending() {
        let view = ViewState {
            sort: Sort {
                key: SortKey::Cpu,
                desc: true,
            },
            ..Default::default()
        };
        let rows = build_rows(&sample(), &view);
        assert_eq!(
            rows.iter().map(|r| r.pid.unwrap()).collect::<Vec<_>>(),
            vec![3, 2, 5, 4, 1]
        );
    }

    #[test]
    fn search_matches_name_or_pid_prefix() {
        let view = ViewState {
            filter: "chrome".into(),
            ..Default::default()
        };
        assert_eq!(build_rows(&sample(), &view).len(), 2);
        let view = ViewState {
            filter: "5".into(),
            ..Default::default()
        };
        assert_eq!(build_rows(&sample(), &view)[0].pid, Some(5));
    }

    #[test]
    fn tree_nests_children_and_sorts_siblings() {
        let view = ViewState {
            mode: ViewMode::Tree,
            ..Default::default()
        };
        let rows = build_rows(&sample(), &view);
        assert_eq!(
            names(&rows),
            vec![
                ("init.exe", 0),
                ("Agent.exe", 1),
                ("shell.exe", 1),
                ("chrome.exe", 2),
                ("chrome.exe", 3)
            ]
        );
        assert!(rows[0].expandable && rows[0].expanded);
    }

    #[test]
    fn tree_hides_children_of_collapsed_processes() {
        let s = sample();
        let mut view = ViewState {
            mode: ViewMode::Tree,
            ..Default::default()
        };
        view.collapsed.insert(s.procs[1].key());
        let rows = build_rows(&s, &view);
        assert_eq!(
            names(&rows),
            vec![("init.exe", 0), ("Agent.exe", 1), ("shell.exe", 1)]
        );
        assert!(rows[2].expandable && !rows[2].expanded);
    }

    #[test]
    fn tree_search_keeps_ancestors_of_matches() {
        let view = ViewState {
            mode: ViewMode::Tree,
            filter: "agent".into(),
            ..Default::default()
        };
        assert_eq!(
            names(&build_rows(&sample(), &view)),
            vec![("init.exe", 0), ("Agent.exe", 1)]
        );
    }

    #[test]
    fn a_reused_parent_pid_is_not_a_parent() {
        // PID 7 started after its "child": the real parent exited and 7 was reused.
        let s = snap(vec![
            p(7, None, "new.exe", 100, 0.0, 1),
            p(8, Some(7), "orphan.exe", 50, 0.0, 1),
        ]);
        let view = ViewState {
            mode: ViewMode::Tree,
            ..Default::default()
        };
        assert_eq!(
            names(&build_rows(&s, &view)),
            vec![("new.exe", 0), ("orphan.exe", 0)]
        );
    }

    #[test]
    fn a_process_that_is_its_own_parent_is_a_root() {
        let s = snap(vec![p(0, Some(0), "Idle", 0, 0.0, 0)]);
        let view = ViewState {
            mode: ViewMode::Tree,
            ..Default::default()
        };
        assert_eq!(names(&build_rows(&s, &view)), vec![("Idle", 0)]);
    }

    #[test]
    fn apps_group_by_executable_and_sum_usage() {
        let view = ViewState {
            mode: ViewMode::Apps,
            sort: Sort {
                key: SortKey::Memory,
                desc: true,
            },
            ..Default::default()
        };
        let rows = build_rows(&sample(), &view);
        assert_eq!(rows[0].key, RowKey::App("c:\\apps\\chrome.exe".into()));
        assert_eq!(
            (rows[0].members, rows[0].memory, rows[0].expanded),
            (2, 600, false)
        );
        // single-process apps are plain rows
        assert_eq!(rows.len(), 4);
        assert!(rows[1..].iter().all(|r| matches!(r.key, RowKey::Proc(_))));
    }

    #[test]
    fn expanded_app_lists_its_processes() {
        let mut view = ViewState {
            mode: ViewMode::Apps,
            ..Default::default()
        };
        view.expanded_apps.insert("c:\\apps\\chrome.exe".into());
        let rows = build_rows(&sample(), &view);
        let i = rows
            .iter()
            .position(|r| r.key == RowKey::App("c:\\apps\\chrome.exe".into()))
            .unwrap();
        assert_eq!(
            names(&rows[i..i + 3]),
            vec![("chrome.exe", 0), ("chrome.exe", 1), ("chrome.exe", 1)]
        );
    }

    #[test]
    fn tree_targets_are_deepest_first_and_skip_other_branches() {
        let s = sample();
        let pids: Vec<u32> = tree_targets(&s, s.procs[1].key())
            .iter()
            .map(|k| k.pid)
            .collect();
        assert_eq!(pids, vec![4, 3, 2]);
    }

    #[test]
    fn targets_of_a_vanished_process_are_empty() {
        let s = sample();
        let gone = ProcKey {
            pid: 3,
            start_time: 999,
        };
        assert!(row_targets(&s, &RowKey::Proc(gone)).is_empty());
        assert!(tree_targets(&s, gone).is_empty());
    }
}
