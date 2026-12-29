//! Native controls own the theme's focus, disabled, hover, selection and error states.
use super::{RelayStyle, density, space, tokens};
use gpui_kit::{
    App, Div, ElementId, Entity, IntoElement, ParentElement, Styled,
    component::{
        ActiveTheme, Icon, IconName, Sizable, Size,
        button::Button,
        checkbox::Checkbox,
        input::{Input, InputState},
        switch::Switch,
    },
    div,
    prelude::FluentBuilder,
    px,
};

// Native sizing keeps input padding, placeholder baselines and button geometry
// in sync with the installed component kit, including Windows display scaling.
const CONTROL_SIZE: Size = Size::Small;

pub(crate) fn button(id: impl Into<ElementId>) -> Button {
    Button::new(id)
        .with_size(CONTROL_SIZE)
        .rounded(tokens::CONTROL_RADIUS)
}

pub(crate) fn checkbox(id: impl Into<ElementId>) -> Checkbox {
    Checkbox::new(id).with_size(CONTROL_SIZE)
}

pub(crate) fn switch(id: impl Into<ElementId>) -> Switch {
    Switch::new(id).with_size(CONTROL_SIZE)
}

pub(crate) fn input(state: &Entity<InputState>) -> Input {
    Input::new(state).with_size(CONTROL_SIZE)
}

pub(crate) fn search(state: &Entity<InputState>, label: &'static str) -> Input {
    input(state)
        .prefix(Icon::new(IconName::Search).size(tokens::SEARCH_ICON))
        .aria_label(label)
}

pub(crate) fn field(label: &'static str, state: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(space::XS)
        .child(div().field_label().child(label))
        .child(input(state).aria_label(label))
}

pub(crate) fn helper(cx: &App) -> Div {
    div().body_text(cx).text_color(cx.theme().muted_foreground)
}

pub(crate) fn toolbar(cx: &App) -> Div {
    toolbar_layout(div(), cx)
}

pub(crate) fn settings_toolbar(cx: &App) -> Div {
    toolbar_layout(settings_surface(cx), cx)
}

pub(crate) fn card_toolbar(cx: &App) -> Div {
    toolbar_layout(settings_card(cx), cx)
}

fn toolbar_layout(row: Div, cx: &App) -> Div {
    row.flex()
        .items_center()
        .flex_wrap()
        .gap(density(cx).control_gap())
}

pub(crate) fn page(cx: &App) -> Div {
    stack(cx).flex_1().min_h_0().min_w_0().p(density(cx).page())
}

pub(crate) fn list_row(cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(density(cx).row_height())
        .gap(density(cx).control_gap())
        .py(space::XS)
}

pub(crate) fn column_heading(cx: &App) -> Div {
    list_row(cx).section_heading(cx)
}

/// Content sections are plain by default. Framing belongs to the containing pane.
pub(crate) fn stack(cx: &App) -> Div {
    div().flex().flex_col().gap(density(cx).section_gap())
}

pub(crate) fn table_row(cx: &App) -> Div {
    // Column widths are supplied by the table, so there is no extra flex gap.
    div()
        .flex()
        .items_center()
        .w_full()
        .min_h(density(cx).row_height())
        .px(space::SM)
        .py(space::XS)
}

pub(crate) fn empty_state(cx: &App) -> Div {
    helper(cx).py(space::SM)
}

pub(crate) fn error_text(cx: &App) -> Div {
    div().body_text(cx).text_color(cx.theme().danger)
}

pub(crate) fn page_header(cx: &App) -> Div {
    toolbar(cx).justify_between()
}

pub(crate) fn preference_stack() -> Div {
    div().flex().flex_col().gap(space::XS)
}

pub(crate) fn preference_control(control: impl IntoElement) -> Div {
    div().w(px(320.)).max_w_full().min_w_0().child(control)
}

pub(crate) fn preference_field(
    cx: &App,
    label: &'static str,
    description: &'static str,
    state: &Entity<InputState>,
) -> Div {
    setting_row(
        cx,
        label,
        description,
        preference_control(input(state).aria_label(label)),
    )
}

pub(crate) fn preference_actions(cx: &App) -> Div {
    toolbar(cx).justify_end().pt(space::SM)
}

/// Keep related pickers and actions together, allowing them to wrap on small screens.
pub(crate) fn workspace_controls(cx: &App) -> Div {
    toolbar(cx)
        .w(tokens::WORKSPACE_CONTROLS_WIDTH)
        .max_w_full()
        .justify_end()
}

/// Flush panels keep their own control and table insets.
pub(crate) fn settings_surface(cx: &App) -> Div {
    div()
        .min_w_0()
        .rounded(tokens::PANEL_RADIUS)
        .bg(cx.theme().secondary.opacity(0.45))
}

pub(crate) fn sidebar_card(cx: &App) -> Div {
    settings_card(cx).bg(cx.theme().ring.opacity(0.10))
}

pub(crate) fn settings_card(cx: &App) -> Div {
    settings_surface(cx)
        .border_1()
        .border_color(cx.theme().border.opacity(0.65))
        .px(space::MD)
        .py(density(cx).panel())
}

pub(crate) fn setting_row(
    cx: &App,
    label: impl IntoElement,
    description: &'static str,
    control: impl IntoElement,
) -> Div {
    crate::panel_layout::track_option(settings_card(cx), cx)
        .flex()
        .items_center()
        .flex_wrap()
        .gap(space::SM)
        .child(
            div()
                .flex_1()
                .min_w(px(168.))
                .max_w_full()
                .flex()
                .flex_col()
                .gap(space::XS)
                .child(div().body_text(cx).child(label))
                .when(!description.is_empty(), |labels| {
                    labels.child(
                        div()
                            .caption_text()
                            .text_color(cx.theme().muted_foreground)
                            .child(description),
                    )
                }),
        )
        .child(
            div()
                .ml_auto()
                .max_w_full()
                .min_w_0()
                .flex()
                .justify_end()
                .child(control),
        )
}

pub(crate) fn code_output(cx: &App) -> Div {
    div().body_text(cx).font_family(tokens::CODE_FONT)
}
