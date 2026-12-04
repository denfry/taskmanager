//! The main window: tabs, the active page and the status bar. It owns the collector's receiving
//! end and forwards each snapshot to the pages.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::collector;
use crate::format;
use crate::look::{self, Look, Sources};
use crate::procs::view::ProcessesView;
use crate::snapshot::Snapshot;
use crate::text;

const TABS: [&str; 4] = [
    text::TAB_PROCESSES,
    text::TAB_PERFORMANCE,
    text::TAB_STARTUP,
    text::TAB_SERVICES,
];

pub struct TaskHawk {
    tab: usize,
    processes: Entity<ProcessesView>,
    last: Option<Arc<Snapshot>>,
    elevated: bool,
    look: Look,
    sources: Sources,
}

impl TaskHawk {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // the look first: the components created below read gpui-kit's theme
        let sources = Sources::default();
        let look = look::resolve(&sources, look::is_dark(window.appearance()));
        look::apply(&look, window, cx);

        let mut look_sources = look::watch::watch();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(sources) = look_sources.next().await {
                let alive = this.update_in(cx, |this, window, cx| {
                    this.sources = sources;
                    this.refresh_look(window, cx);
                });
                if alive.is_err() {
                    break; // dropping the receiver stops the watcher
                }
            }
        })
        .detach();
        cx.observe_window_appearance(window, |this, window, cx| this.refresh_look(window, cx))
            .detach();

        let elevated = crate::win::shell::is_elevated();
        let processes = cx.new(|cx| ProcessesView::new(elevated, window, cx));

        let mut snapshots = collector::spawn();
        cx.spawn(async move |this, cx| {
            while let Some(snap) = snapshots.next().await {
                let alive = this.update(cx, |this, cx| {
                    this.processes.update(cx, |p, cx| p.apply(snap.clone(), cx));
                    this.last = Some(snap);
                    cx.notify();
                });
                if alive.is_err() {
                    break; // dropping the receiver stops the collector
                }
            }
        })
        .detach();

        // Redraw the status bar once a second even if the collector stalls, so a stall is shown.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            tab: 0,
            processes,
            last: None,
            elevated,
            look,
            sources,
        }
    }

    fn refresh_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = look::resolve(&self.sources, look::is_dark(window.appearance()));
        if next != self.look {
            self.look = next;
            look::apply(&next, window, cx);
            cx.notify();
        }
    }

    fn relaunch_elevated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let job = crate::blocking::run("taskhawk-elevate", crate::win::shell::relaunch_elevated);
        cx.spawn_in(window, async move |_, cx| {
            let started = job.await.unwrap_or(false);
            let _ = cx.update(|window, cx| {
                if started {
                    cx.quit();
                } else {
                    window.push_notification(Notification::warning(text::ELEVATION_CANCELLED), cx);
                }
            });
        })
        .detach();
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, warning) = (theme.muted_foreground, theme.warning);
        let mut left = h_flex().gap_4();
        match &self.last {
            None => left = left.child(text::COLLECTING),
            Some(s) => {
                left = left
                    .child(text::processes_count(s.procs.len()))
                    .child(text::cpu_total(&format::percent(s.cpu_total)))
                    .child(text::memory_used_of(
                        &format::bytes(s.mem_used),
                        &format::bytes(s.mem_total),
                    ));
                let age = s.taken.elapsed();
                if age > collector::INTERVAL * 3 {
                    left = left.child(
                        div()
                            .text_color(warning)
                            .child(text::stale_data(age.as_secs())),
                    );
                } else {
                    left = left.child(
                        div()
                            .text_color(muted)
                            .child(text::collect_time(s.collect_ms)),
                    );
                }
            }
        }
        h_flex()
            .px_3()
            .py_1()
            .gap_4()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .child(left)
            .child(div().flex_1())
            .when(!self.elevated, |el| {
                el.child(
                    Button::new("elevate")
                        .label(text::RUN_AS_ADMIN)
                        .xsmall()
                        .ghost()
                        .on_click(
                            cx.listener(|this, _, window, cx| this.relaunch_elevated(window, cx)),
                        ),
                )
            })
            .when(self.elevated, |el| {
                el.child(div().text_color(muted).child(text::ADMIN))
            })
            .into_any_element()
    }
}

impl Render for TaskHawk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.tab {
            0 => self.processes.clone().into_any_element(),
            ix => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child(text::not_built_yet(TABS[ix]))
                .into_any_element(),
        };
        let status = self.status_bar(cx);
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(
                div().px_2().child(
                    TabBar::new("tabs")
                        .underline()
                        .selected_index(self.tab)
                        .on_click(cx.listener(|this, ix: &usize, _, cx| {
                            this.tab = *ix;
                            cx.notify();
                        }))
                        .children(TABS.iter().map(|t| Tab::new().label(*t))),
                ),
            )
            .child(div().flex_1().min_h_0().child(page))
            .child(status)
    }
}
