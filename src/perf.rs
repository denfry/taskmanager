//! The Performance page: every device at once in a grid, each with its last minute as a large chart. A panel opens to
//! full width with details on click and closes on a second click or Esc. Built only while the page is open.

use gpui_kit::component::chart::AreaChart;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Device, TaskHawk};
use crate::format;
use crate::history::History;
use crate::look::Look;
use crate::snapshot::Snapshot;
use crate::text;

actions!(performance, [Collapse]);

pub const CONTEXT: &str = "Performance";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Collapse, Some(CONTEXT))]);
}

pub struct PerfState<'a> {
    pub cpu: &'a History,
    pub mem: &'a History,
    pub snap: Option<&'a Snapshot>,
    pub expanded: Option<Device>,
}

struct Panel {
    device: Device,
    label: &'static str,
    value: String,
    color: Hsla,
    /// `None` while the device's load isn't collected: the panel says so instead of drawing an empty chart.
    history: Option<Vec<f32>>,
    details: Vec<String>,
}

fn panels(s: &PerfState, look: &Look) -> Vec<Panel> {
    let m = look.metrics;
    let percent = |h: &History| {
        h.last()
            .map(format::percent)
            .unwrap_or_else(|| text::NO_VALUE.into())
    };
    let no_data = |device, label, color| Panel {
        device,
        label,
        value: text::NO_VALUE.into(),
        color,
        history: None,
        details: Vec::new(),
    };
    let (memory, cpu_details, mem_details) = match s.snap {
        Some(snap) => (
            format::used_of_total(snap.mem_used, snap.mem_total),
            vec![
                text::processes_count(snap.procs.len()),
                text::threads_count(text::NO_VALUE),
                text::detail(text::CPU_FREQUENCY, text::NO_VALUE),
                text::detail(text::UPTIME, text::NO_VALUE),
            ],
            vec![
                text::detail(text::MEM_IN_USE, &format::bytes(snap.mem_used)),
                text::detail(
                    text::MEM_AVAILABLE,
                    &format::bytes(snap.mem_total.saturating_sub(snap.mem_used)),
                ),
                text::detail(text::MEM_COMMITTED, text::NO_VALUE),
                text::detail(text::MEM_CACHED, text::NO_VALUE),
            ],
        ),
        None => (text::NO_VALUE.into(), Vec::new(), Vec::new()),
    };
    vec![
        Panel {
            device: Device::Cpu,
            label: text::CARD_CPU,
            value: percent(s.cpu),
            color: m.cpu,
            history: Some(s.cpu.iter().collect()),
            details: cpu_details,
        },
        Panel {
            device: Device::Memory,
            label: text::CARD_MEMORY,
            value: memory,
            color: m.memory,
            history: Some(s.mem.iter().collect()),
            details: mem_details,
        },
        // not collected yet: totals for disk and network, GPU load
        no_data(Device::Disk, text::CARD_DISK, m.disk),
        no_data(Device::Network, text::CARD_NETWORK, m.network),
        no_data(Device::Gpu, text::CARD_GPU, m.gpu),
    ]
}

fn chart(device: Device, values: Vec<f32>, color: Hsla) -> AnyElement {
    let n = values.len();
    let data: Vec<(usize, f32)> = values.into_iter().enumerate().collect();
    AreaChart::new(data)
        .id(("perf-chart", device as usize))
        // the x labels are hidden; they name each point for the tooltip
        .x(move |d: &(usize, f32)| SharedString::from(text::seconds_ago(n - 1 - d.0)))
        .y(|d: &(usize, f32)| d.1)
        // AreaChart's only smooth curve (natural) swings below 0 and above 100; with a point a second, straight
        // segments read smooth enough and stay honest
        .linear()
        .stroke(color)
        .fill(linear_gradient(
            180.,
            linear_color_stop(Hsla { a: 0.4, ..color }, 0.),
            linear_color_stop(Hsla { a: 0.0, ..color }, 1.),
        ))
        .y_domain(0.0, 100.0)
        .x_axis(false)
        .grid(false)
        .appear(false)
        .tooltip_value(|_, _, v| SharedString::from(format::percent(v as f32)))
        .into_any_element()
}

fn panel(p: Panel, expanded: bool, look: &Look, cx: &mut Context<TaskHawk>) -> AnyElement {
    let pal = &look.palette;
    let device = p.device;
    // a missing value is muted, as on the sidebar cards
    let value_color = if p.history.is_some() {
        p.color
    } else {
        pal.text_tertiary
    };
    let body = match p.history {
        Some(values) => div()
            .h(px(if expanded { 200. } else { 120. }))
            .child(chart(device, values, p.color))
            .into_any_element(),
        None => div()
            .h(px(if expanded { 200. } else { 120. }))
            .flex()
            .items_center()
            .justify_center()
            .text_color(pal.text_tertiary)
            .child(text::NO_DATA)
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
        .child(
            h_flex()
                .justify_between()
                .items_end()
                .child(
                    div()
                        .text_xs()
                        .text_color(pal.text_secondary)
                        .child(p.label.to_uppercase()),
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
    cx: &mut Context<TaskHawk>,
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
