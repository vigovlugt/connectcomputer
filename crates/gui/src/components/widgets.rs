use connect_computer_core::EndpointId;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable, WindowExt,
    button::Button,
    h_flex,
    input::{Input, InputState},
    notification::Notification,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub fn page_header(title: impl Into<SharedString>, action: impl IntoElement) -> Div {
    h_flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(action)
}

pub fn header_button(id: &'static str, icon: IconName, label: &'static str) -> Button {
    Button::new(id)
        .outline()
        .h_8()
        .px_3()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .icon(icon)
        .label(label)
}

pub fn status_dot(color: Hsla) -> Div {
    div().flex_none().size_1p5().rounded_full().bg(color)
}

pub fn status_label(label: impl Into<SharedString>, color: Hsla) -> Div {
    h_flex()
        .flex_none()
        .gap_1p5()
        .text_xs()
        .text_color(color)
        .child(status_dot(color))
        .child(label.into())
}

pub fn icon_tile(icon: IconName, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size_7()
        .rounded_md()
        .bg(cx.theme().secondary)
        .child(Icon::new(icon).xsmall())
}

pub fn copyable(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    message: &'static str,
    cx: &App,
) -> Stateful<Div> {
    let text = text.into();
    let copied = text.clone();
    div()
        .id(id)
        .cursor_pointer()
        .font_family(cx.theme().mono_font_family.clone())
        .on_click(move |_, window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
            window.push_notification(Notification::success(message), cx);
        })
        .child(text)
}

pub fn copyable_text(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    message: &'static str,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    copyable(id, text, message, cx)
        .flex_1()
        .min_w_0()
        .truncate()
        .text_xs()
        .text_color(theme.muted_foreground)
        .hover(|style| style.text_color(theme.foreground))
}

pub fn copyable_id(prefix: &str, id: EndpointId, cx: &App) -> Stateful<Div> {
    copyable_text(
        SharedString::from(format!("{prefix}-{id}")),
        id.to_string(),
        "Computer ID copied to clipboard",
        cx,
    )
}

pub fn list_row(cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .items_center()
        .gap_3()
        .pl_1p5()
        .pr_1()
        .py_1p5()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background.opacity(0.6))
        .text_sm()
}

pub fn empty_state(message: impl Into<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .py_5()
        .px_4()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .text_center()
        .text_sm()
        .text_color(theme.muted_foreground)
        .child(message.into())
}

pub fn error_text(error: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().danger)
        .child(error.into())
}

pub fn input_row(
    input: &Entity<InputState>,
    id: &'static str,
    error: Option<SharedString>,
    on_add: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let empty = input.read(cx).value().trim().is_empty();
    v_flex()
        .gap_1p5()
        .child(
            h_flex()
                .gap_2()
                .child(
                    Input::new(input)
                        .flex_1()
                        .h_9()
                        .text_sm()
                        .font_family(theme.mono_font_family.clone())
                        .bg(theme.background),
                )
                .child(
                    Button::new(id)
                        .outline()
                        .h_9()
                        .px_3()
                        .text_sm()
                        .icon(IconName::Plus)
                        .label("Add")
                        .disabled(empty)
                        .on_click(on_add),
                ),
        )
        .when_some(error, |this, error| this.child(error_text(error, cx)))
}
