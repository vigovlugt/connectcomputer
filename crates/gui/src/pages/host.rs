use std::{
    collections::{HashMap, HashSet},
    str::FromStr,
};

use connectcomputer_core::{
    Computer, ConnectionPath, EndpointId, ForwardId, Host, HostEvent, HostHandle, Peer, Port,
    Protocol,
};
use gpui_kit::assets::IconName;
use gpui_kit::base::{Align, ElementExt, POPUP_PRIORITY, Placement, Positioner};
use gpui_kit::component::{
    ActiveTheme, Sizable, ThemeStyled, WindowExt,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Escape, InputEvent, InputState, MoveDown, MoveUp},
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
    widgets::{
        copyable_id, empty_state, header_button, icon_tile, input_row, input_row_with, list_row,
        page_header, path_label, peer_label, service_icon, service_tile, status_label,
        text_input,
    },
};
use crate::config::{self, Config, HostConfig};
use crate::services::{self, Service};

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
    clients: Vec<Peer>,
    paths: HashMap<EndpointId, ConnectionPath>,
    port_input: Entity<InputState>,
    allow_input: Entity<InputState>,
    port_error: Option<SharedString>,
    allow_error: Option<SharedString>,
    menu_open: bool,
    highlighted: Option<usize>,
    port_input_bounds: Bounds<Pixels>,
    menu_scroll: ScrollHandle,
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
        let port_input = cx.new(|cx| InputState::new(window, cx).placeholder("Port or service"));
        let allow_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Paste a computer ID"));
        let subscriptions = vec![
            cx.subscribe_in(
                &port_input,
                window,
                |this, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.confirm_port(window, cx),
                    InputEvent::Change | InputEvent::Focus => this.open_menu(cx),
                    InputEvent::Blur => this.close_menu(cx),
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
            paths: HashMap::new(),
            port_input,
            allow_input,
            port_error: None,
            allow_error: None,
            menu_open: false,
            highlighted: None,
            port_input_bounds: Bounds::default(),
            menu_scroll: ScrollHandle::new(),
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
        self.paths.clear();
        for shared in &mut self.ports {
            shared.forward = None;
        }
        cx.notify();
    }

    fn handle_host_event(&mut self, event: HostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            HostEvent::ClientConnected { client } => {
                config::remember_name(client.id, client.name.clone(), cx);
                if !self.clients.contains(&client) {
                    self.clients.push(client);
                }
            }
            HostEvent::ClientDisconnected { client } => {
                self.clients.retain(|connected| *connected != client);
                if !self.clients.iter().any(|connected| connected.id == client.id) {
                    self.paths.remove(&client.id);
                }
            }
            HostEvent::ClientPathChanged { client, path } => {
                self.paths.insert(client.id, path);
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

    fn suggestions(&self, cx: &App) -> Vec<&'static Service> {
        let value = self.port_input.read(cx).value();
        services::search(&value)
            .into_iter()
            .filter(|service| {
                !self
                    .ports
                    .iter()
                    .any(|shared| shared.port.number == service.port)
            })
            .collect()
    }

    fn searching(&self, cx: &App) -> bool {
        self.port_input
            .read(cx)
            .value()
            .chars()
            .any(char::is_alphabetic)
    }

    fn open_menu(&mut self, cx: &mut Context<Self>) {
        if !self.searching(cx) {
            self.close_menu(cx);
            return;
        }
        self.menu_open = true;
        self.highlighted = (!self.suggestions(cx).is_empty()).then_some(0);
        self.menu_scroll.scroll_to_item(0);
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu_open = false;
        self.highlighted = None;
        cx.notify();
    }

    fn move_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.suggestions(cx).len();
        if count == 0 || !self.searching(cx) {
            return;
        }
        self.menu_open = true;
        let index = match (self.highlighted, down) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        };
        self.highlighted = Some(index);
        self.menu_scroll.scroll_to_item(index);
        cx.notify();
    }

    fn confirm_port(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let highlighted = self
            .highlighted
            .filter(|_| self.menu_open)
            .and_then(|index| self.suggestions(cx).get(index).map(|service| service.port));
        match highlighted {
            Some(number) => self.add_port_number(number, window, cx),
            None => self.add_port(window, cx),
        }
    }

    fn add_port(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.port_input.read(cx).value();
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        let number = match value.parse::<u16>() {
            Ok(number) if number > 0 => number,
            Ok(_) => {
                self.port_error = Some("Enter a port between 1 and 65535".into());
                cx.notify();
                return;
            }
            Err(_) => match self.suggestions(cx).first() {
                Some(service) => service.port,
                None if value.chars().all(|c| c.is_ascii_digit()) => {
                    self.port_error = Some("Enter a port between 1 and 65535".into());
                    cx.notify();
                    return;
                }
                None => {
                    self.port_error = Some(format!("No known service matches \"{value}\"").into());
                    cx.notify();
                    return;
                }
            },
        };
        self.add_port_number(number, window, cx);
    }

    fn add_port_number(&mut self, number: u16, window: &mut Window, cx: &mut Context<Self>) {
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
        self.menu_open = false;
        self.highlighted = None;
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
        page_header(
            "Hosting this computer",
            header_button("stop-hosting", IconName::Square, "Stop hosting").on_click(cx.listener(
                |this, _, _, cx| {
                    this.stop(cx);
                    cx.emit(HostPageEvent::Stopped);
                },
            )),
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
                .child(service_tile(port.number, cx))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .child(
                            div()
                                .font_family(theme.mono_font_family.clone())
                                .child(port.number.to_string()),
                        )
                        .when_some(
                            services::find(port.number).map(|service| service.name),
                            |this, name| {
                                this.child(
                                    div()
                                        .truncate()
                                        .text_color(theme.muted_foreground)
                                        .child(name),
                                )
                            },
                        ),
                )
                .child(Tag::secondary().small().rounded_full().child("TCP"))
                .child(status_label(state, color).w(px(64.)))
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
        let field = text_input(&self.port_input, cx);
        let field = self.render_port_field(field, cx);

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
                        .child(input_row_with(
                            &self.port_input,
                            field,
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

    fn render_port_field(&self, field: impl IntoElement, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity().downgrade();
        h_flex()
            .flex_1()
            .min_w_0()
            .relative()
            .on_prepaint(move |bounds, _, cx| {
                let _ = page.update(cx, |page, _| page.port_input_bounds = bounds);
            })
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.move_highlight(true, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.move_highlight(false, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.menu_open {
                    this.close_menu(cx);
                    cx.stop_propagation();
                }
            }))
            .child(field)
            .when(self.menu_open, |this| {
                this.child(deferred(self.render_menu(cx)).with_priority(POPUP_PRIORITY))
            })
            .into_any_element()
    }

    fn render_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let suggestions = self.suggestions(cx);
        let rows: Vec<AnyElement> = suggestions
            .iter()
            .enumerate()
            .map(|(index, service)| {
                let number = service.port;
                h_flex()
                    .id(SharedString::from(format!("suggest-port-{number}")))
                    .gap_3()
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .when(self.highlighted == Some(index), |this| {
                        this.bg(theme.accent).text_color(theme.accent_foreground)
                    })
                    .hover(|style| style.bg(theme.accent))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_center()
                            .w(px(18.))
                            .child(service_icon(service.icon)),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(service.name))
                    .child(
                        div()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.muted_foreground)
                            .child(number.to_string()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.add_port_number(number, window, cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect();

        let bounds = self.port_input_bounds;
        let content = if rows.is_empty() {
            div()
                .px_2()
                .py_1p5()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("No matching services")
                .into_any_element()
        } else {
            v_flex()
                .id("port-suggestions")
                .max_h(px(160.))
                .overflow_y_scroll()
                .track_scroll(&self.menu_scroll)
                .children(rows)
                .into_any_element()
        };

        Positioner::side(bounds)
            .placement(Placement::Bottom)
            .align(Align::Start)
            .offset(px(6.))
            .margin(px(8.))
            .child(
                v_flex()
                    .occlude()
                    .w(bounds.size.width)
                    .p_1()
                    .popover_style(cx)
                    .child(content)
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx))),
            )
    }

    fn render_clients(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = self
            .clients
            .iter()
            .map(|client| {
                list_row(cx)
                    .pr_3()
                    .child(icon_tile(IconName::User, cx))
                    .child(peer_label("client", client, cx))
                    .child(path_label(self.paths.get(&client.id).copied(), cx))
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
                let name = cx.global::<Config>().name(id).map(str::to_string);
                list_row(cx)
                    .child(icon_tile(IconName::CircleCheck, cx))
                    .map(|row| match name {
                        Some(name) => row.child(peer_label("allowed", &Peer { id, name }, cx)),
                        None => row.child(copyable_id("allowed", id, cx)),
                    })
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
