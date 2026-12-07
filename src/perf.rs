//! The Performance page: every device at once in a grid, each with its last minute as a large chart. A panel opens to
//! full width with details on click and closes on a second click or Esc. Built only while the page is open.

use gpui_kit::component::chart::AreaChart;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Device, TaskManager};
use crate::chart::sparkline::sparkline;
use crate::format;
use crate::history::{Histories, POINTS};
use crate::win::hwinfo::Hardware;
use crate::look::Look;
use crate::snapshot::Snapshot;
use crate::text;

actions!(performance, [Collapse]);

pub const CONTEXT: &str = "Performance";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Collapse, Some(CONTEXT))]);
}

pub struct PerfState<'a> {
    pub histories: &'a Histories,
    pub hardware: Option<&'a Hardware>,
    pub snap: Option<&'a Snapshot>,
    pub expanded: Option<Device>,
}

struct Panel {
    device: Device,
    label: &'static str,
    value: String,
    color: Hsla,
    /// The minute and the chart's top; `None` while the device has no data: the panel says so instead of drawing an
    /// empty chart.
    chart: Option<(Vec<f32>, f32)>,
    fmt: fn(f32) -> String,
    /// The device's own name under the label ("AMD Ryzen 5 5600G", "Ethernet"), as Task Manager heads its charts.
    subtitle: Option<String>,
    details: Vec<String>,
}

fn subtitle(device: Device, hw: &Hardware) -> Option<String> {
    match device {
        Device::Cpu => hw.cpu.name.clone(),
        Device::Memory => hw.memory.installed.map(format::bytes),
        Device::Disk => {
            let models: Vec<&str> = hw.disks.iter().filter_map(|d| d.model.as_deref()).collect();
            (!models.is_empty()).then(|| models.join(", "))
        }
        Device::Network => hw.network.as_ref().map(|n| n.name.clone()),
        Device::Gpu => (!hw.gpus.is_empty()).then(|| hw.gpus.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", ")),
    }
}

/// What the machine is, after the live figures: the lines Task Manager lists under each chart.
fn hardware_details(device: Device, hw: &Hardware) -> Vec<String> {
    let mut v = Vec::new();
    let mut add = |label: &str, value: Option<String>| {
        if let Some(value) = value {
            v.push(text::detail(label, &value));
        }
    };
    match device {
        Device::Cpu => {
            let c = &hw.cpu;
            add(text::base_speed(), c.base_mhz.map(format::ghz));
            add(text::sockets(), Some(c.sockets.to_string()));
            add(text::cores(), Some(c.cores.to_string()));
            add(text::logical_processors(), Some(c.logical.to_string()));
            add(
                text::virtualization(),
                Some(if c.virtualization { text::enabled() } else { text::disabled() }.to_string()),
            );
            for (i, label) in [text::l1_cache(), text::l2_cache(), text::l3_cache()].into_iter().enumerate() {
                add(label, (c.caches[i] > 0).then(|| format::bytes(c.caches[i])));
            }
        }
        Device::Memory => {
            let m = &hw.memory;
            add(text::cpu_frequency(), m.speed.map(text::mega_transfers));
            add(
                text::slots_used(),
                m.slots_used.zip(m.slots_total).map(|(u, t)| text::of(u, t)),
            );
            add(text::form_factor(), m.form_factor.map(str::to_string));
        }
        Device::Gpu => {
            for g in &hw.gpus {
                add(text::dedicated_gpu_memory(), Some(format::bytes(g.dedicated)));
                add(text::shared_gpu_memory(), Some(format::bytes(g.shared)));
                add(text::driver_version(), g.driver.clone());
            }
        }
        Device::Network => {
            if let Some(n) = &hw.network {
                add(text::adapter(), Some(n.adapter.clone()));
                add(text::connection_type(), Some(if n.wireless { "Wi-Fi" } else { "Ethernet" }.to_string()));
                add(text::link_speed(), n.link_speed.map(format::bits));
                add(text::ipv4_address(), n.ipv4.map(|a| a.to_string()));
                add(text::ipv6_address(), n.ipv6.map(|a| a.to_string()));
            }
        }
        Device::Disk => {
            // one line per physical disk, as Task Manager has a panel per disk: "Disk 1 (C:)  Patriot M.2 P300 ·
            // SSD (NVMe) · 238 GB · system disk"
            for d in &hw.disks {
                let mut parts: Vec<String> = Vec::new();
                parts.extend(d.model.clone());
                parts.extend(d.kind.clone());
                parts.extend(d.size.map(format::bytes));
                if d.system {
                    parts.push(text::system_disk().to_string());
                }
                add(&text::disk_label(d.number, &d.letters), (!parts.is_empty()).then(|| parts.join(" · ")));
            }
        }
    }
    v
}

fn details(device: Device, snap: &Snapshot) -> Vec<String> {
    let opt = |v: Option<String>| v.unwrap_or_else(|| text::NO_VALUE.into());
    let d = &snap.devices;
    match device {
        Device::Cpu => vec![
            text::processes_count(snap.procs.len()),
            text::threads_count(&snap.threads.to_string()),
            text::detail(text::cpu_frequency(), &opt(d.cpu_mhz.map(format::ghz))),
            text::detail(text::uptime(), &format::uptime(snap.uptime_secs)),
        ],
        Device::Memory => vec![
            text::detail(text::mem_in_use(), &format::bytes(snap.mem_used)),
            text::detail(
                text::mem_available(),
                &format::bytes(snap.mem_total.saturating_sub(snap.mem_used)),
            ),
            text::detail(
                text::mem_committed(),
                &opt(snap.mem_committed.map(|(c, l)| format::used_of_total(c, l))),
            ),
            text::detail(text::mem_cached(), &opt(snap.mem_cached.map(format::bytes))),
        ],
        Device::Disk => vec![text::detail(
            text::disk_active_time(),
            &opt(d.disk_active.map(format::percent)),
        )],
        Device::Network => vec![
            text::detail(text::net_received(), &opt(d.net_rx_bps.map(|b| format::bits(b * 8)))),
            text::detail(text::net_sent(), &opt(d.net_tx_bps.map(|b| format::bits(b * 8)))),
        ],
        Device::Gpu => Vec::new(),
    }
}

fn panels(s: &PerfState, look: &Look) -> Vec<Panel> {
    let m = look.metrics;
    [
        (Device::Cpu, text::card_cpu(), m.cpu),
        (Device::Memory, text::card_memory(), m.memory),
        (Device::Disk, text::card_disk(), m.disk),
        (Device::Network, text::card_network(), m.network),
        (Device::Gpu, text::card_gpu(), m.gpu),
    ]
    .into_iter()
    .map(|(device, label, color)| {
        let r = s.histories.reading(device);
        Panel {
            device,
            label,
            // the memory panel heads with "used / total", as Task Manager's
            value: match (device, s.snap) {
                (Device::Memory, Some(snap)) => format::used_of_total(snap.mem_used, snap.mem_total),
                _ => r.value,
            },
            color,
            chart: r.chart,
            fmt: r.fmt,
            subtitle: s.hardware.and_then(|hw| subtitle(device, hw)),
            details: {
                let mut d = s.snap.map(|snap| details(device, snap)).unwrap_or_default();
                d.extend(s.hardware.map(|hw| hardware_details(device, hw)).unwrap_or_default());
                d
            },
        }
    })
    .collect()
}

/// A second of history under the chart; `None` for the seconds before taskmanager started.
type Point = (usize, Option<f32>);

/// The minute as the chart's data: always `POINTS` long, padded on the left, so the newest second sits at the right
/// edge from the start, as on the sidebar cards.
fn padded(values: &[f32]) -> Vec<Point> {
    let pad = POINTS.saturating_sub(values.len());
    (0..POINTS)
        .map(|i| (i, i.checked_sub(pad).and_then(|j| values.get(j).copied())))
        .collect()
}

/// The curve is the own monotone sparkline: AreaChart's only smooth curve (natural) swings below 0 and above 100.
/// An invisible AreaChart lies on top for the hover tooltip, its points on the same x positions.
/// A scale's top without a zero fraction: "100%", "5 MB/s", "10 Mbps" (the steps are whole numbers).
fn whole(s: &str) -> String {
    s.replace(".0 ", " ").replace(",0 ", " ").replace(".0%", "%")
}

/// The panel's chart: a faint grid at quarters, as Task Manager draws one, the scale's top written in its corner
/// (a rate chart's scale changes with the traffic, so it has to say what the top means), the curve, and an
/// invisible AreaChart on top for the hover tooltip.
fn chart(
    device: Device,
    values: Vec<f32>,
    top: f32,
    fmt: fn(f32) -> String,
    color: Hsla,
    pal: &crate::look::palette::Palette,
) -> AnyElement {
    let hover = AreaChart::new(padded(&values))
        .id(("perf-chart", device as usize))
        // the x labels are hidden; they name each point for the tooltip
        .x(|d: &Point| SharedString::from(text::seconds_ago(POINTS - 1 - d.0)))
        .y(|d: &Point| d.1.unwrap_or(0.0))
        .linear()
        .stroke(gpui_kit::transparent_black())
        .fill(gpui_kit::transparent_black())
        .y_domain(0.0, top)
        .x_axis(false)
        .grid(false)
        .appear(false)
        .tooltip_value(move |d: &Point, _, _| match d.1 {
            Some(v) => SharedString::from(fmt(v)),
            None => SharedString::from(text::NO_VALUE),
        });
    let grid = v_flex()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(pal.divider)
        .children((0..4).map(|i| {
            div()
                .flex_1()
                .when(i > 0, |el| el.border_t_1().border_color(pal.divider.opacity(0.5)))
        }));
    div()
        .relative()
        .size_full()
        .child(grid)
        .child(
            div()
                .absolute()
                .inset_0()
                .child(sparkline(values, top, color)),
        )
        .child(
            div()
                .absolute()
                .top_1()
                .left_1p5()
                .text_xs()
                .text_color(pal.text_tertiary)
                .child(whole(&fmt(top))),
        )
        .child(div().absolute().inset_0().child(hover))
        .into_any_element()
}

fn panel(p: Panel, expanded: bool, look: &Look, cx: &mut Context<TaskManager>) -> AnyElement {
    let pal = &look.palette;
    let device = p.device;
    // a missing value is muted, as on the sidebar cards
    let value_color = if p.chart.is_some() {
        p.color
    } else {
        pal.text_tertiary
    };
    let body = match p.chart {
        Some((values, top)) => div()
            .h(px(if expanded { 200. } else { 120. }))
            .child(chart(device, values, top, p.fmt, p.color, pal))
            .into_any_element(),
        None => div()
            .h(px(if expanded { 200. } else { 120. }))
            .flex()
            .items_center()
            .justify_center()
            .text_color(pal.text_tertiary)
            .child(text::no_data())
            .into_any_element(),
    };
    v_flex()
        .id(("perf-panel", device as usize))
        .gap_2()
        .p_3()
        .rounded_lg()
        .bg(pal.card_bg)
        .border_1()
        .border_color(if expanded {
            pal.selection_border
        } else {
            pal.border
        })
        .cursor_pointer()
        .hover(|s| s.bg(pal.tile_hover))
        .child(
            h_flex()
                .justify_between()
                .items_end()
                .child(
                    v_flex()
                        .min_w_0()
                        .child(div().text_xs().text_color(pal.text_secondary).child(p.label.to_uppercase()))
                        .when_some(p.subtitle, |el, name| {
                            el.child(div().text_sm().text_color(pal.text).truncate().child(name))
                        }),
                )
                .child(div().text_2xl().text_color(value_color).child(p.value)),
        )
        .child(body)
        .when(expanded && !p.details.is_empty(), |el| {
            el.child(
                h_flex()
                    .flex_wrap()
                    .gap_x_6()
                    .gap_y_1()
                    .text_sm()
                    .text_color(pal.text_secondary)
                    .children(p.details),
            )
        })
        .on_click(cx.listener(move |this, _, window, cx| this.toggle_panel(device, window, cx)))
        .into_any_element()
}

pub fn render(
    s: PerfState,
    look: &Look,
    focus: &FocusHandle,
    cx: &mut Context<TaskManager>,
) -> AnyElement {
    let expanded = s.expanded;
    let items = panels(&s, look)
        .into_iter()
        .map(|p| {
            let open = expanded == Some(p.device);
            // two columns; the GPU panel and an open panel take the whole row
            let full = open || p.device == Device::Gpu;
            div()
                .p_1()
                .w(relative(if full { 1.0 } else { 0.5 }))
                .child(panel(p, open, look, cx))
                .into_any_element()
        })
        .collect::<Vec<_>>();
    div()
        .id("performance")
        .key_context(CONTEXT)
        .track_focus(focus)
        .on_action(cx.listener(|this, _: &Collapse, _, cx| this.collapse_panel(cx)))
        .size_full()
        .overflow_y_scroll()
        .p_2()
        .child(h_flex().flex_wrap().items_start().children(items))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{POINTS, padded};

    #[test]
    fn scale_tops_are_written_whole() {
        assert_eq!(super::whole("100.0%"), "100%");
        assert_eq!(super::whole("5.0 MB/s"), "5 MB/s");
        assert_eq!(super::whole("100,0 %"), "100 %");
        assert_eq!(super::whole("2.5 Mbps"), "2.5 Mbps");
    }

    #[test]
    fn a_short_history_is_padded_on_the_left() {
        let p = padded(&[1.0, 2.0]);
        assert_eq!(p.len(), POINTS);
        assert_eq!(p[0], (0, None));
        assert_eq!(p[POINTS - 2], (POINTS - 2, Some(1.0)));
        assert_eq!(p[POINTS - 1], (POINTS - 1, Some(2.0)));
    }

    #[test]
    fn a_full_history_is_kept_as_is() {
        let full: Vec<f32> = (0..POINTS).map(|i| i as f32).collect();
        let p = padded(&full);
        assert!(p.iter().all(|(i, v)| *v == Some(*i as f32)));
        assert!(padded(&[]).iter().all(|(_, v)| v.is_none()));
    }
}
