use std::{collections::HashSet, str::FromStr};

use connect_computer_core::{
    Computer, EndpointId, ForwardId, Host, HostEvent, HostHandle, Port, Protocol,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    notification::Notification,
    switch::Switch,
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tokio::{runtime::Handle, sync::broadcast::error::RecvError, task::JoinHandle};

use crate::components::{
    Card, CardContent, CardDescription, CardHeader, CardTitle, Identity, IdentityCard,
};
use crate::config::{self, Config, HostConfig};

pub enum HostPageEvent {
    Stopped,
}

struct Hosting {
    handle: HostHandle,
    task: JoinHandle<()>,
}

impl Drop for Hosting {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct RejectedNotification;

struct SharedPort {
    port: Port,
    forward: Option<ForwardId>,
}

pub struct HostPage {
    computer: Computer,
    runtime: Handle,
    hosting: Option<Hosting>,
    generation: u64,
    ports: Vec<SharedPort>,
    allowed: Vec<EndpointId>,
    allow_all: bool,
    clients: Vec<EndpointId>,
    port_input: Entity<InputState>,
    allow_input: Entity<InputState>,
    port_error: Option<SharedString>,
    allow_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<HostPageEvent> for HostPage {}

impl HostPage {
    pub fn new(
        computer: Computer,
        runtime: Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let port_input = cx.new(|cx| InputState::new(window, cx).placeholder("Port, e.g. 8080"));
        let allow_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Paste a computer ID"));
        let subscriptions = vec![
            cx.subscribe_in(
                &port_input,
                window,
                |this, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.add_port(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &allow_input,
                window,
                |this, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.add_allowed(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
        ];

        let host = cx.global::<Config>().host.clone();
        let ports = host
            .ports
            .into_iter()
            .map(|port| SharedPort {
                port,
                forward: None,
            })
            .collect();

        let mut page = Self {
            computer,
            runtime,
            hosting: None,
            generation: 0,
            ports,
            allowed: host.allowed,
            allow_all: host.allow_all,
            clients: Vec::new(),
            port_input,
            allow_input,
            port_error: None,
            allow_error: None,
            _subscriptions: subscriptions,
        };
        page.start(window, cx);
        page
    }

    pub fn is_hosting(&self) -> bool {
        self.hosting.is_some()
    }

    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ports = self.ports.iter().map(|shared| shared.port).collect();
        let mut host = Host::new(&self.computer, ports, self.allowed_set());
        for (shared, forward) in self.ports.iter_mut().zip(host.forwards()) {
            shared.forward = Some(forward.id);
        }
        let handle = host.handle();
        let mut events = handle.subscribe();
        let task = self.runtime.spawn(async move { host.run().await });
        self.generation += 1;
        let generation = self.generation;
        self.hosting = Some(Hosting { handle, task });

        cx.spawn_in(window, async move |this, cx| {
            loop {
                let event = match events.recv().await {
                    Ok(event) => event,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                };
                let updated = this.update_in(cx, |this, window, cx| {
                    if this.generation == generation {
                        this.handle_host_event(event, window, cx);
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.hosting = None;
        self.generation += 1;
        self.clients.clear();
        for shared in &mut self.ports {
            shared.forward = None;
        }
        cx.notify();
    }

    fn handle_host_event(&mut self, event: HostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            HostEvent::ClientConnected { client_id } => {
                if !self.clients.contains(&client_id) {
                    self.clients.push(client_id);
                }
            }
            HostEvent::ClientDisconnected { client_id } => {
                self.clients.retain(|client| *client != client_id);
            }
            HostEvent::ClientRejected { client_id } => self.notify_rejected(client_id, window, cx),
            HostEvent::HandshakeFailed { .. } => {}
        }
    }

    fn notify_rejected(&self, client_id: EndpointId, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let notification = Notification::warning(format!(
            "{} tried to connect but is not on the allow list",
            client_id.fmt_short()
        ))
        .title("Connection turned away")
        .id1::<RejectedNotification>(SharedString::from(client_id.to_string()))
        .action(move |_, _, cx| {
            let page = page.clone();
            Button::new("allow")
                .primary()
                .small()
                .label("Allow")
                .on_click(cx.listener(move |notification, _, window, cx| {
                    let _ = page.update(cx, |page, cx| page.allow(client_id, cx));
                    notification.dismiss(window, cx);
                }))
        });
        window.push_notification(notification, cx);
    }

    fn add_port(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.port_input.read(cx).value();
        let number = match value.trim().parse::<u16>() {
            Ok(number) if number > 0 => number,
            _ => {
                self.port_error = Some("Enter a port between 1 and 65535".into());
                cx.notify();
                return;
            }
        };
        let port = Port {
            number,
            protocol: Protocol::Tcp,
        };
        if self.ports.iter().any(|shared| shared.port == port) {
            self.port_error = Some(format!("Port {number} is already shared").into());
            cx.notify();
            return;
        }

        self.port_error = None;
        self.port_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.ports.push(SharedPort {
            port,
            forward: None,
        });
        self.save_config(cx);

        if let Some(hosting) = &self.hosting {
            let handle = hosting.handle.clone();
            let generation = self.generation;
            cx.spawn(async move |this, cx| {
                let Ok(id) = handle.open_forward(port).await else {
                    return;
                };
                let _ = this.update(cx, |this, cx| {
                    if this.generation != generation {
                        return;
                    }
                    match this.ports.iter_mut().find(|shared| shared.port == port) {
                        Some(shared) => shared.forward = Some(id),
                        None => this.close_forward(id, cx),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn remove_port(&mut self, port: Port, cx: &mut Context<Self>) {
        let Some(index) = self.ports.iter().position(|shared| shared.port == port) else {
            return;
        };
        let shared = self.ports.remove(index);
        if let Some(id) = shared.forward {
            self.close_forward(id, cx);
        }
        self.save_config(cx);
        cx.notify();
    }

    fn close_forward(&self, id: ForwardId, cx: &mut Context<Self>) {
        if let Some(hosting) = &self.hosting {
            let handle = hosting.handle.clone();
            cx.background_spawn(async move {
                let _ = handle.close_forward(id).await;
            })
            .detach();
        }
    }

    fn add_allowed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.allow_input.read(cx).value();
        let Ok(id) = EndpointId::from_str(value.trim()) else {
            self.allow_error = Some("That doesn't look like a computer ID".into());
            cx.notify();
            return;
        };
        if self.allowed.contains(&id) {
            self.allow_error = Some("This computer is already allowed".into());
            cx.notify();
            return;
        }

        self.allow_error = None;
        self.allow_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.allow(id, cx);
    }

    fn allow(&mut self, id: EndpointId, cx: &mut Context<Self>) {
        if !self.allowed.contains(&id) {
            self.allowed.push(id);
            self.sync_allowed();
            self.save_config(cx);
        }
        cx.notify();
    }

    fn remove_allowed(&mut self, id: EndpointId, cx: &mut Context<Self>) {
        self.allowed.retain(|allowed| *allowed != id);
        self.sync_allowed();
        self.save_config(cx);
        cx.notify();
    }

    fn sync_allowed(&self) {
        if let Some(hosting) = &self.hosting {
            let _ = hosting.handle.set_allowed(self.allowed_set());
        }
    }

    fn allowed_set(&self) -> Option<HashSet<EndpointId>> {
        (!self.allow_all).then(|| self.allowed.iter().copied().collect())
    }

    fn set_allow_all(&mut self, allow_all: bool, cx: &mut Context<Self>) {
        self.allow_all = allow_all;
        self.sync_allowed();
        self.save_config(cx);
        cx.notify();
    }

    fn save_config(&self, cx: &mut Context<Self>) {
        let host = HostConfig {
            ports: self.ports.iter().map(|shared| shared.port).collect(),
            allowed: self.allowed.clone(),
            allow_all: self.allow_all,
        };
        config::update_host(host, cx);
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Hosting this computer"),
            )
            .child(
                Button::new("stop-hosting")
                    .outline()
                    .h_8()
                    .px_3()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .icon(IconName::Square)
                    .label("Stop hosting")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stop(cx);
                        cx.emit(HostPageEvent::Stopped);
                    })),
            )
    }

    fn render_ports(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        let rows = self.ports.iter().map(|shared| {
            let port = shared.port;
            let (state, color) = match shared.forward {
                Some(_) => ("Open", theme.success),
                None => ("Opening", theme.warning),
            };
            list_row(cx)
                .child(icon_tile(IconName::Network, cx))
                .child(
                    div()
                        .flex_1()
                        .font_family(theme.mono_font_family.clone())
                        .child(port.number.to_string()),
                )
                .child(Tag::secondary().small().rounded_full().child("TCP"))
                .child(
                    h_flex()
                        .w(px(64.))
                        .gap_1p5()
                        .text_xs()
                        .text_color(color)
                        .child(status_dot(color))
                        .child(state),
                )
                .child(
                    Button::new(SharedString::from(format!("remove-port-{}", port.number)))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Close)
                        .tooltip("Stop sharing")
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_port(port, cx))),
                )
                .into_any_element()
        });
        let rows: Vec<AnyElement> = rows.collect();

        Card::new()
            .w_full()
            .header(
                CardHeader::new()
                    .title(CardTitle::new("Shared ports"))
                    .description(CardDescription::new(
                        "Local TCP ports that connected computers can reach",
                    )),
            )
            .content(
                CardContent::new().child(
                    v_flex()
                        .gap_3()
                        .child(input_row(
                            &self.port_input,
                            "add-port",
                            self.port_error.clone(),
                            cx.listener(|this, _, window, cx| this.add_port(window, cx)),
                            cx,
                        ))
                        .child(if rows.is_empty() {
                            empty_state("No ports shared yet", cx).into_any_element()
                        } else {
                            v_flex().gap_1p5().children(rows).into_any_element()
                        }),
                ),
            )
    }

    fn render_clients(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let rows: Vec<AnyElement> = self
            .clients
            .iter()
            .map(|client| {
                list_row(cx)
                    .pr_3()
                    .child(icon_tile(IconName::User, cx))
                    .child(copyable_id("client", *client, cx))
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_xs()
                            .text_color(theme.success)
                            .child(status_dot(theme.success))
                            .child("Connected"),
                    )
                    .into_any_element()
            })
            .collect();

        Card::new()
            .w_full()
            .header(
                CardHeader::new()
                    .title(CardTitle::new("Connected computers"))
                    .action(
                        Tag::secondary()
                            .small()
                            .rounded_full()
                            .child(self.clients.len().to_string()),
                    ),
            )
            .content(CardContent::new().child(if rows.is_empty() {
                empty_state("No one is connected yet", cx).into_any_element()
            } else {
                v_flex().gap_1p5().children(rows).into_any_element()
            }))
    }

    fn render_allowed(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = self
            .allowed
            .iter()
            .map(|&id| {
                list_row(cx)
                    .child(icon_tile(IconName::CircleCheck, cx))
                    .child(copyable_id("allowed", id, cx))
                    .child(
                        Button::new(SharedString::from(format!("remove-allowed-{id}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .tooltip("Remove")
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.remove_allowed(id, cx)),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let description = if self.allow_all {
            "Anyone with your computer ID can connect"
        } else {
            "Only these computers can connect"
        };

        Card::new()
            .w_full()
            .header(
                CardHeader::new()
                    .title(CardTitle::new("Allow list"))
                    .description(CardDescription::new(description))
                    .action(
                        Switch::new("allow-all")
                            .label("Allow anyone")
                            .checked(self.allow_all)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.set_allow_all(*checked, cx)
                            })),
                    ),
            )
            .when(!self.allow_all, |card| {
                card.content(
                    CardContent::new().child(
                        v_flex()
                            .gap_3()
                            .child(input_row(
                                &self.allow_input,
                                "add-allowed",
                                self.allow_error.clone(),
                                cx.listener(|this, _, window, cx| this.add_allowed(window, cx)),
                                cx,
                            ))
                            .child(if rows.is_empty() {
                                empty_state(
                                    "No one can connect yet. Add a computer ID, or allow requests as they come in",
                                    cx,
                                )
                                .into_any_element()
                            } else {
                                v_flex().gap_1p5().children(rows).into_any_element()
                            }),
                    ),
                )
            })
    }
}

impl Render for HostPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w_full()
            .gap_4()
            .child(self.render_header(cx))
            .child(IdentityCard::new(Identity::Ready(self.computer.id())))
            .child(self.render_ports(cx))
            .child(self.render_clients(cx))
            .child(self.render_allowed(cx))
    }
}

fn status_dot(color: Hsla) -> Div {
    div().flex_none().size_1p5().rounded_full().bg(color)
}

fn icon_tile(icon: IconName, cx: &App) -> Div {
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

fn copyable_id(prefix: &str, id: EndpointId, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let id = id.to_string();
    let copied = id.clone();
    div()
        .id(SharedString::from(format!("{prefix}-{id}")))
        .flex_1()
        .min_w_0()
        .truncate()
        .cursor_pointer()
        .font_family(theme.mono_font_family.clone())
        .text_xs()
        .text_color(theme.muted_foreground)
        .hover(|style| style.text_color(theme.foreground))
        .on_click(move |_, window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            window.push_notification(Notification::success("Computer ID copied to clipboard"), cx);
        })
        .child(id)
}

fn list_row(cx: &App) -> Div {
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

fn empty_state(message: &'static str, cx: &App) -> Div {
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
        .child(message)
}

fn input_row(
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
        .when_some(error, |this, error| {
            this.child(div().text_xs().text_color(theme.danger).child(error))
        })
}
