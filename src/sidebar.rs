//! The left column, always visible: navigation and the elevation button. (The load cards above the navigation come
//! with the charts.)

use gpui_kit::component::{Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Page, TaskHawk};
use crate::look::Look;
use crate::text;

pub const WIDTH: f32 = 176.;

pub struct SidebarState {
    pub page: Page,
    pub elevated: bool,
}

/// rustyfiles' selection pill (`theme::selection_pill_joined` there): a short accent bar at the left edge of the
/// selected row, so the active page reads the same way a selected folder does in rustyfiles.
fn pill(look: &Look) -> Div {
    div()
        .absolute()
        .left(px(0.))
        .top(px(9.))
        .bottom(px(9.))
        .w(px(3.))
        .rounded(px(1.5))
        .bg(look.palette.accent)
}

fn nav_item(page: Page, active: bool, look: &Look, cx: &mut Context<TaskHawk>) -> AnyElement {
    let p = &look.palette;
    div()
        .id(page.id())
        .relative()
        .h(px(34.))
        .px_3()
        .flex()
        .items_center()
        .rounded_md()
        .cursor_pointer()
        .when(active, |el| el.bg(p.tab_active).child(pill(look)))
        .when(!active, |el| el.hover(|s| s.bg(p.hover)))
        .child(page.label())
        .on_click(cx.listener(move |this, _, _, cx| this.open(page, cx)))
        .into_any_element()
}

pub fn render(state: &SidebarState, look: &Look, cx: &mut Context<TaskHawk>) -> AnyElement {
    let p = &look.palette;
    let nav = Page::ALL
        .into_iter()
        .map(|page| nav_item(page, page == state.page, look, cx))
        .collect::<Vec<_>>();
    let elevation = if state.elevated {
        div()
            .px_3()
            .py_2()
            .text_xs()
            .text_color(p.text_tertiary)
            .child(text::ADMIN)
            .into_any_element()
    } else {
        h_flex()
            .id("elevate")
            .gap_2()
            .px_3()
            .py_2()
            .rounded_md()
            .text_xs()
            .text_color(p.text_secondary)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(Icon::new(IconName::Info).path("icons/shield.svg").small())
            // the label wraps instead of running past the narrow sidebar
            .child(div().flex_1().min_w_0().child(text::RUN_AS_ADMIN))
            .on_click(cx.listener(|this, _, window, cx| this.relaunch_elevated(window, cx)))
            .into_any_element()
    };
    v_flex()
        .w(px(WIDTH))
        .flex_none()
        .h_full()
        .p_2()
        .gap_0p5()
        .bg(p.sidebar_bg)
        .border_r_1()
        .border_color(p.divider)
        .children(nav)
        .child(div().flex_1())
        .child(elevation)
        .into_any_element()
}
