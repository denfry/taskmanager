# taskhawk

A task manager for Windows, written in Rust with GPUI (gpui-kit 0.9). The one hard rule: the window never hangs.

## How it stays responsive

- **The collector** (`src/collector.rs`) is a thread of its own. Once a second it refreshes `sysinfo` and publishes an
  immutable `Snapshot`. The channel holds a single snapshot; when the UI falls behind, new snapshots are dropped
  instead of queued, so the UI always catches up to fresh data.
- **The UI only draws snapshots.** It never queries the system while rendering.
- **Blocking calls** (ending processes, opening Explorer, the UAC prompt) each run on a short-lived thread
  (`src/blocking.rs`), and the UI awaits the result. A call that hangs ties up only its own thread.
- **Icons** load on their own worker (`src/icons.rs`). A slow file holds up only the icon queue.
- **Stalls are shown, not hidden.** The status bar shows how long each collection pass takes. When data is more than
  3 s old it says so.

## Processes tab

- Table with icon, name, PID, CPU, memory, disk and network columns; click a column header to sort.
- Search by name or PID prefix.
- Views: a flat list, a process tree, and processes grouped by executable (the group row adds up its members).
- End a process, a whole application group, or a process tree. Every one of these asks for confirmation first. The
  `Delete` key ends the selected process.
- Before terminating, the PID is checked against the process creation time, so a PID that was reused after the
  snapshot is never terminated by mistake. Critical system processes and taskhawk itself are refused.
- "Open file location" opens Explorer with the executable selected.
- When access is denied, the message says administrator rights are needed. The status bar has a button that
  restarts taskhawk elevated.

The network column shows `—` for now. Per-process traffic needs an ETW session, which isn't collected yet.

## Not built yet

Performance (charts), Startup apps and Services tabs.

## Build

```
cargo run            # debug
cargo build --release
cargo test
```
