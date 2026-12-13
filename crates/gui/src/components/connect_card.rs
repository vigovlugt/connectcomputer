use std::str::FromStr;

use connectcomputer_core::EndpointId;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::widgets::{error_text, icon_tile, list_row};
use super::{Card, CardContent, CardDescription, CardHeader, CardTitle};
use crate::config::{self, Config, RemoteConfig};

pub enum ConnectCardEvent {
    Connect(EndpointId),
}

pub struct ConnectCard {
    computer_id: Entity<InputState>,
    ready: bool,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ConnectCardEvent> for ConnectCard {}

impl ConnectCard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let computer_id =
            cx.new(|cx| InputState::new(window, cx).placeholder("Paste a computer ID"));
        let subscriptions = vec![
            cx.subscribe_in(&computer_id, window, |this, _, event, _, cx| match event {
                InputEvent::PressEnter { .. } => this.connect(cx),
                InputEvent::Change => {
                    this.error = None;
                    cx.notify();
                }
                _ => {}
            }),
            cx.observe_global::<Config>(|_, cx| cx.notify()),
        ];
        Self {
            computer_id,
            ready: false,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_ready(&mut self, ready: bool, cx: &mut Context<Self>) {
        self.ready = ready;
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if !self.ready {
            return;
        }
        let value = self.computer_id.read(cx).value();
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        match EndpointId::from_str(value) {
            Ok(id) => {
                self.error = None;
                cx.emit(ConnectCardEvent::Connect(id));
            }
            Err(_) => self.error = Some("That doesn't look like a computer ID".into()),
        }
        cx.notify();
    }

    fn render_recent(&self, remote: &RemoteConfig, now: u64, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let id = remote.id;
        let detail = match remote.last_connected {
            0 => "Connected before".to_string(),
            last => format!("Connected {}", ago(now.saturating_sub(last))),
        };

        let mono = theme.mono_font_family.clone();
        let name = cx.global::<Config>().name(id).map(str::to_string);
        let info = match name {
            Some(name) => v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(SharedString::from(name)),
                )
                .child(
                    h_flex()
                        .min_w_0()
                        .gap_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(
                            div()
                                .flex_none()
                                .font_family(mono)
                                .child(id.fmt_short().to_string()),
                        )
                        .child(div().flex_none().child("·"))
                        .child(div().min_w_0().truncate().child(detail)),
                ),
            None => v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_family(mono)
                        .text_xs()
                        .child(id.to_string()),
                )
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(detail),
                ),
        };

        list_row(cx)
            .child(icon_tile(IconName::Monitor, cx))
            .child(info)
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("connect-recent-{id}")))
                            .outline()
                            .h_7()
                            .px_2p5()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .label("Connect")
                            .disabled(!self.ready)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.ready {
                                    cx.emit(ConnectCardEvent::Connect(id));
                                }
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("forget-recent-{id}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::X)
                            .tooltip("Forget")
                            .on_click(move |_, _, cx| config::forget_remote(id, cx)),
                    ),
            )
    }
}

fn ago(seconds: u64) -> String {
    let (value, unit) = match seconds {
        0..60 => return "just now".to_string(),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        86_400..604_800 => (seconds / 86_400, "day"),
        _ => (seconds / 604_800, "week"),
    };
    let plural = if value == 1 { "" } else { "s" };
    format!("{value} {unit}{plural} ago")
}

impl Render for ConnectCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = config::now();
        let remotes = cx.global::<Config>().client.recent.clone();
        let recent: Vec<AnyElement> = remotes
            .iter()
            .map(|remote| self.render_recent(remote, now, cx).into_any_element())
            .collect();
        let theme = cx.theme();
        let empty = self.computer_id.read(cx).value().trim().is_empty();

        Card::new()
            .w_full()
            .header(
                CardHeader::new().child(
                    h_flex()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size_9()
                                .rounded_md()
                                .bg(theme.secondary)
                                .child(Icon::new(IconName::Link).small()),
                        )
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(CardTitle::new("Connect to a computer"))
                                .child(CardDescription::new("Use the ID someone shared with you")),
                        ),
                ),
            )
            .content(
                CardContent::new().child(
                    v_flex()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_1p5()
                                .child(
                                    Input::new(&self.computer_id)
                                        .h_9()
                                        .text_sm()
                                        .font_family(theme.mono_font_family.clone())
                                        .bg(theme.background),
                                )
                                .when_some(self.error.clone(), |this, error| {
                                    this.child(error_text(error, cx))
                                }),
                        )
                        .child(
                            Button::new("connect")
                                .primary()
                                .w_full()
                                .h_8()
                                .px_3()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .label("Connect")
                                .child(Icon::new(IconName::ArrowRight).small())
                                .disabled(!self.ready || empty)
                                .on_click(cx.listener(|this, _, _, cx| this.connect(cx))),
                        ),
                ),
            )
            .when(!recent.is_empty(), |card| {
                card.content(
                    CardContent::new().child(
                        v_flex()
                            .gap_2()
                            .pt_4()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.muted_foreground)
                                    .child("Recent"),
                            )
                            .child(v_flex().gap_1p5().children(recent)),
                    ),
                )
            })
    }
}
