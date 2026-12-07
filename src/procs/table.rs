//! The process table: a `TableDelegate` over the rows built from the latest snapshot.

use std::sync::Arc;

use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::table::{Column, ColumnSort, TableDelegate, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::heat::{Heat, cpu_heat, io_heat, mem_heat};
use super::model::{Row, RowKey, Sort, SortKey, ViewState, build_rows};
use super::view::{EndTask, EndTree, OpenLocation};
use crate::format;
use crate::icons::IconCache;
use crate::look::palette::{MetricColors, Palette, metric_colors};
use crate::snapshot::Snapshot;
use crate::text;

struct ColumnDef {
    key: &'static str,
    title: fn() -> &'static str,
    width: f32,
    sort: Option<SortKey>,
}

const COLUMNS: [ColumnDef; 6] = [
    ColumnDef {
        key: "name",
        title: text::col_name,
        width: 300.0,
        sort: Some(SortKey::Name),
    },
    ColumnDef {
        key: "pid",
        title: text::col_pid,
        width: 80.0,
        sort: Some(SortKey::Pid),
    },
    ColumnDef {
        key: "cpu",
        title: text::col_cpu,
        width: 90.0,
        sort: Some(SortKey::Cpu),
    },
    ColumnDef {
        key: "mem",
        title: text::col_memory,
        width: 110.0,
        sort: Some(SortKey::Memory),
    },
    ColumnDef {
        key: "io",
        title: text::col_io,
        width: 110.0,
        sort: Some(SortKey::Io),
    },
    ColumnDef {
        key: "net",
        title: text::col_network,
        width: 100.0,
        sort: None,
    },
];

pub struct ProcTable {
    pub snap: Option<Arc<Snapshot>>,
    pub view: ViewState,
    pub rows: Vec<Row>,
    /// The selected row by identity, so it stays selected while rows move between refreshes.
    pub selected: Option<RowKey>,
    pub icons: IconCache,
    /// Set from the window's look (`ProcessesView::set_look`).
    pub palette: Palette,
    pub metrics: MetricColors,
}

impl ProcTable {
    pub fn new(icons: IconCache) -> Self {
        Self {
            snap: None,
            view: ViewState::default(),
            rows: Vec::new(),
            selected: None,
            icons,
            palette: Palette::dark(None),
            metrics: metric_colors(true),
        }
    }

    pub fn rebuild(&mut self) {
        self.rows = match &self.snap {
            Some(s) => build_rows(s, &self.view),
            None => Vec::new(),
        };
    }

    pub fn selected_row(&self) -> Option<&Row> {
        let key = self.selected.as_ref()?;
        self.rows.iter().find(|r| &r.key == key)
    }

    pub fn toggle(&mut self, key: &RowKey) {
        match key {
            RowKey::Proc(k) => {
                if !self.view.collapsed.remove(k) {
                    self.view.collapsed.insert(*k);
                }
            }
            RowKey::App(app) => {
                if !self.view.expanded_apps.remove(app) {
                    self.view.expanded_apps.insert(app.clone());
                }
            }
        }
        self.rebuild();
    }

    fn heat(&self, r: &Row, col_ix: usize) -> Heat {
        let mem_total = self.snap.as_ref().map_or(0, |s| s.mem_total);
        match col_ix {
            2 => cpu_heat(r.cpu),
            3 => mem_heat(r.memory, mem_total),
            4 => io_heat(r.io_bps),
            _ => Heat::Normal,
        }
    }

    fn cell_text(&self, row_ix: usize, col_ix: usize) -> String {
        let Some(r) = self.rows.get(row_ix) else {
            return String::new();
        };
        match col_ix {
            0 if r.members > 1 => format!("{} ({})", r.name, r.members),
            0 => r.name.clone(),
            1 => r.pid.map(|p| p.to_string()).unwrap_or_default(),
            2 => format::percent(r.cpu),
            3 => format::bytes(r.memory),
            4 => format::rate(r.io_bps),
            // Per-process network traffic needs an ETW session; it is not collected yet.
            _ => text::NO_VALUE.into(),
        }
    }
}

/// Points the table's selection at the selected row's new position after the rows changed,
/// without scrolling: a refresh must never move the view under the user's hands.
pub fn sync_selection(table: &mut TableState<ProcTable>, cx: &mut Context<TableState<ProcTable>>) {
    let d = table.delegate();
    let want = d
        .selected
        .as_ref()
        .and_then(|k| d.rows.iter().position(|r| &r.key == k));
    match (want, table.selected_row()) {
        (Some(i), Some(j)) if i == j => {}
        (Some(i), _) => {
            table.set_selected_row(i, cx);
            table
                .vertical_scroll_handle
                .0
                .borrow_mut()
                .deferred_scroll_to_item = None;
        }
        (None, Some(_)) => {
            table.delegate_mut().selected = None;
            table.clear_selection(cx);
        }
        (None, None) => {}
    }
}

impl TableDelegate for ProcTable {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        let def = &COLUMNS[col_ix];
        let mut col = Column::new(def.key, (def.title)()).width(px(def.width));
        if col_ix > 0 {
            col = col.text_right();
        }
        if let Some(key) = def.sort {
            col = col.sortable();
            if key == Sort::default().key {
                col = col.ascending();
            }
        }
        col
    }

    /// As the default header, plus a tooltip on I/O: its counters are not disk-only, and the name alone can't say so.
    fn render_th(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let def = &COLUMNS[col_ix];
        div()
            .id(def.key)
            .size_full()
            .child((def.title)())
            .when(def.sort == Some(SortKey::Io), |el| {
                el.tooltip(|window, cx| Tooltip::new(text::col_io_tooltip()).build(window, cx))
            })
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.view.sort = match (COLUMNS[col_ix].sort, sort) {
            (Some(key), ColumnSort::Ascending) => Sort { key, desc: false },
            (Some(key), ColumnSort::Descending) => Sort { key, desc: true },
            _ => Sort::default(),
        };
        self.rebuild();
        // The table is mid-update here; fix the selection once it is done.
        let table = cx.entity();
        cx.defer(move |cx| table.update(cx, sync_selection));
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if col_ix != 0 {
            let heat = self
                .rows
                .get(row_ix)
                .map_or(Heat::Normal, |r| self.heat(r, col_ix));
            let color = match heat {
                Heat::Normal => self.palette.text,
                Heat::Warm => self.metrics.warm,
                Heat::Hot => self.metrics.hot,
            };
            return div()
                .text_color(color)
                .when(heat == Heat::Hot, |el| el.font_weight(FontWeight::SEMIBOLD))
                // tabular digits: numbers in a column line up and don't jiggle as they change
                .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
                .child(self.cell_text(row_ix, col_ix))
                .into_any_element();
        }
        let Some(row) = self.rows.get(row_ix).cloned() else {
            return div().into_any_element();
        };
        let icon = self
            .icons
            .get(row.exe.as_ref().unwrap_or(&*crate::icons::GENERIC_EXE));
        let muted = cx.theme().muted_foreground;

        let toggle = if row.expandable {
            let key = row.key.clone();
            div()
                .id(("toggle", row_ix))
                .size_4()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    Icon::new(if row.expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |table, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        table.delegate_mut().toggle(&key);
                        sync_selection(table, cx);
                        cx.notify();
                    }),
                )
                .into_any_element()
        } else {
            div().size_4().flex_none().into_any_element()
        };
        let picture = match icon {
            Some(image) => img(image).size_4().flex_none().into_any_element(),
            None => div()
                .size_4()
                .flex_none()
                .rounded_sm()
                .bg(cx.theme().muted)
                .into_any_element(),
        };

        let selected = self.selected.as_ref() == Some(&row.key);
        let accent = self.palette.accent;
        let content = h_flex()
            .size_full()
            .ml(px(6.))
            .gap_1p5()
            .pl(px(row.depth as f32 * 16.0))
            .overflow_hidden()
            .child(toggle)
            .child(picture)
            .child(div().truncate().child(row.name.clone()))
            .when(row.members > 1, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_color(muted)
                        .child(format!("({})", row.members)),
                )
            });
        // rustyfiles' selection pill at the left edge of the selected row. It lives outside `content`, whose
        // overflow_hidden would clip it.
        div()
            .relative()
            .size_full()
            .when(selected, |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(5.))
                        .bottom(px(5.))
                        .w(px(3.))
                        .rounded(px(1.5))
                        .bg(accent),
                )
            })
            .child(content)
            .into_any_element()
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        Some(self.cell_text(row_ix, col_ix).into())
    }

    fn context_menu(
        &mut self,
        row_ix: usize,
        menu: PopupMenu,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> PopupMenu {
        let Some(row) = self.rows.get(row_ix) else {
            return menu;
        };
        let group = matches!(row.key, RowKey::App(_));
        menu.menu(
            if group { text::end_app() } else { text::end_task() },
            Box::new(EndTask),
        )
        .menu(text::end_process_tree(), Box::new(EndTree))
        .separator()
        .menu_with_disabled(
            text::open_file_location(),
            Box::new(OpenLocation),
            row.exe.is_none(),
        )
    }
}
