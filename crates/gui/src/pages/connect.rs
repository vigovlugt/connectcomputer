use connectcomputer_core::{
    Client, ClientEvent, ClientHandle, Computer, ConnectionPath, EndpointId, Error, Forward,
    ForwardId, Peer, PortMapping, Protocol,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    spinner::Spinner,
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use tokio::{runtime::Handle, sync::broadcast::error::RecvError, task::AbortHandle};

use crate::components::{
    Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle, Identity, IdentityCard,
    widgets::{
        copyable, copyable_id, empty_state, error_text, header_button, icon_tile, list_row,
        page_header, path_label, peer_label, service_tile, status_label,
    },
};
use crate::config::{self, Config};
use crate::error::friendly;
use crate::services;

pub enum ConnectPageEvent {
    Closed,
}

enum Session {
    Connecting(AbortHandle),
    Connected(ClientHandle),
}

impl Drop for Session {
    fn drop(&mut self) {
        match self {
            Session::Connecting(task) => task.abort(),
            Session::Connected(handle) => handle.disconnect(),
        }
    }
}

enum Status {
    Connecting,
    Connected,
    Disconnected,
    Failed {
        message: SharedString,
        not_allowed: bool,
    },
}

enum PortState {
    Starting,
    Listening,
    Failed(SharedString),
    Unsupported,
}

struct RemotePort {
    forward: Forward,
    state: PortState,
    streams: usize,
}

impl RemotePort {
    fn new(forward: Forward) -> Self {
        let state = match forward.port.protocol {
            Protocol::Tcp => PortState::Starting,
            Protocol::Udp => PortState::Unsupported,
        };
        Self {
            forward,
            state,
            streams: 0,
        }
    }
}

pub struct ConnectPage {
    computer: Computer,
    runtime: Handle,
    host_id: EndpointId,
    host_name: Option<String>,
    status: Status,
    path: Option<ConnectionPath>,
    session: Option<Session>,
    generation: u64,
    ports: Vec<RemotePort>,
    mappings: Vec<PortMapping>,
    editing: Option<ForwardId>,
    local_input: Entity<InputState>,
    edit_error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ConnectPageEvent> for ConnectPage {}

impl ConnectPage {
    pub fn new(
        computer: Computer,
        runtime: Handle,
        host_id: EndpointId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let local_input = cx.new(|cx| InputState::new(window, cx).placeholder("Port"));
        let subscriptions = vec![cx.subscribe_in(
            &local_input,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.save_local_port(window, cx),
                InputEvent::Change => {
                    this.edit_error = None;
                    cx.notify();
                }
                _ => {}
            },
        )];
        let config = cx.global::<Config>();
        let mappings = config.client.mappings(host_id);
        let host_name = config.name(host_id).map(str::to_string);

        let mut page = Self {
            computer,
            runtime,
            host_id,
            host_name,
            status: Status::Connecting,
            path: None,
            session: None,
            generation: 0,
            ports: Vec::new(),
            mappings,
            editing: None,
            local_input,
            edit_error: None,
            _subscriptions: subscriptions,
        };
        page.connect(window, cx);
        page
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.status = Status::Connecting;
        self.path = None;
        self.ports.clear();
        self.editing = None;

        let computer = self.computer.clone();
        let host_id = self.host_id;
        let mappings = self.mappings.clone();
        let task = self
            .runtime
            .spawn(async move { Client::connect(&computer, host_id, mappings).await });
        self.session = Some(Session::Connecting(task.abort_handle()));
        let runtime = self.runtime.clone();

        cx.spawn_in(window, async move |this, cx| {
            let client = match task.await {
                Ok(Ok(client)) => client,
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| {
                        if this.generation == generation {
                            this.fail(&error, cx);
                        }
                    });
                    return;
                }
                Err(_) => return,
            };

            let handle = client.handle();
            let mut events = handle.subscribe();
            let forwards = client.host_info().forwards.clone();
            let host_name = client.host().name.clone();
            let path = client.path();
            let accepted = this
                .update(cx, |this, cx| {
                    if this.generation != generation {
                        return false;
                    }
                    this.session = Some(Session::Connected(handle));
                    this.status = Status::Connected;
                    this.path = path;
                    this.ports = forwards.into_iter().map(RemotePort::new).collect();
                    this.save_config(cx);
                    config::remember_name(this.host_id, host_name.clone(), cx);
                    this.host_name = Some(host_name);
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !accepted {
                return;
            }

            let run = runtime.spawn(client.run());
            loop {
                let event = match events.recv().await {
                    Ok(ClientEvent::Disconnected) | Err(RecvError::Closed) => break,
                    Ok(event) => event,
                    Err(RecvError::Lagged(_)) => continue,
                };
                let updated = this.update(cx, |this, cx| {
                    if this.generation == generation {
                        this.handle_event(event);
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }

            let result = run.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(Err(error)) => this.fail(&error, cx),
                    _ => this.end(Status::Disconnected, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.end(Status::Disconnected, cx);
        cx.emit(ConnectPageEvent::Closed);
    }

    fn fail(&mut self, error: &Error, cx: &mut Context<Self>) {
        self.end(
            Status::Failed {
                message: friendly(error).into(),
                not_allowed: matches!(error, Error::NotAllowedByHost),
            },
            cx,
        );
    }

    fn end(&mut self, status: Status, cx: &mut Context<Self>) {
        self.generation += 1;
        self.session = None;
        self.status = status;
        self.path = None;
        self.ports.clear();
        self.editing = None;
        self.edit_error = None;
        cx.notify();
    }

    fn handle_event(&mut self, event: ClientEvent) {
        match event {
            ClientEvent::ForwardOpened { forward } => {
                if self.port_mut(forward.id).is_none() {
                    self.ports.push(RemotePort::new(forward));
                }
            }
            ClientEvent::ForwardClosed { forward } => {
                self.ports.retain(|port| port.forward.id != forward.id);
                if self.editing == Some(forward.id) {
                    self.editing = None;
                }
            }
            ClientEvent::Listening { forward, .. } => {
                if let Some(port) = self.port_mut(forward.id) {
                    port.state = PortState::Listening;
                }
            }
            ClientEvent::ListenFailed { forward, error, .. } => {
                if let Some(port) = self.port_mut(forward.id) {
                    port.state = PortState::Failed(friendly(&error).into());
                }
            }
            ClientEvent::StoppedListening { forward, .. } => {
                if let Some(port) = self.port_mut(forward.id) {
                    if matches!(port.state, PortState::Listening) {
                        port.state = PortState::Starting;
                    }
                    port.streams = 0;
                }
            }
            ClientEvent::StreamOpened { forward, .. } => {
                if let Some(port) = self.port_mut(forward.id) {
                    port.streams += 1;
                }
            }
            ClientEvent::StreamClosed { forward, .. } => {
                if let Some(port) = self.port_mut(forward.id) {
                    port.streams = port.streams.saturating_sub(1);
                }
            }
            ClientEvent::PathChanged { path } => self.path = Some(path),
            ClientEvent::Disconnected => {}
        }
    }

    fn port_mut(&mut self, id: ForwardId) -> Option<&mut RemotePort> {
        self.ports.iter_mut().find(|port| port.forward.id == id)
    }

    fn local_port(&self, remote: u16) -> u16 {
        self.mappings
            .iter()
            .find(|mapping| mapping.remote == remote)
            .map_or(remote, |mapping| mapping.local)
    }

    fn start_editing(&mut self, id: ForwardId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(port) = self.ports.iter().find(|port| port.forward.id == id) else {
            return;
        };
        let local = self.local_port(port.forward.port.number);
        self.editing = Some(id);
        self.edit_error = None;
        self.local_input.update(cx, |input, cx| {
            input.set_value(local.to_string(), window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn cancel_editing(&mut self, cx: &mut Context<Self>) {
        self.editing = None;
        self.edit_error = None;
        cx.notify();
    }

    fn save_local_port(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.editing else {
            return;
        };
        let Some(remote) = self
            .ports
            .iter()
            .find(|port| port.forward.id == id)
            .map(|port| port.forward.port.number)
        else {
            return;
        };
        let value = self.local_input.read(cx).value();
        let local = match value.trim().parse::<u16>() {
            Ok(local) if local > 0 => local,
            _ => {
                self.edit_error = Some("Enter a port between 1 and 65535".into());
                cx.notify();
                return;
            }
        };
        let taken = self.ports.iter().find(|port| {
            port.forward.id != id
                && port.forward.port.protocol == Protocol::Tcp
                && self.local_port(port.forward.port.number) == local
        });
        if let Some(port) = taken {
            self.edit_error = Some(
                format!(
                    "Port {local} is already used for host port {}",
                    port.forward.port.number
                )
                .into(),
            );
            cx.notify();
            return;
        }

        let changed = self.local_port(remote) != local;
        self.mappings.retain(|mapping| mapping.remote != remote);
        if local != remote {
            self.mappings.push(PortMapping { local, remote });
        }
        if let Some(port) = self.port_mut(id)
            && (changed || matches!(port.state, PortState::Failed(_)))
        {
            port.state = PortState::Starting;
        }
        if let Some(Session::Connected(handle)) = &self.session {
            handle.set_mappings(self.mappings.clone());
        }
        self.save_config(cx);
        self.editing = None;
        self.edit_error = None;
        cx.notify();
    }

    fn save_config(&self, cx: &mut Context<Self>) {
        config::update_remote(self.host_id, self.mappings.clone(), cx);
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let short = match &self.host_name {
            Some(name) => name.clone(),
            None => self.host_id.fmt_short().to_string(),
        };
        let (title, button) = match self.status {
            Status::Connecting => (
                format!("Connecting to {short}"),
                header_button("cancel-connect", IconName::X, "Cancel"),
            ),
            Status::Connected => (
                format!("Connected to {short}"),
                header_button("disconnect", IconName::Unplug, "Disconnect"),
            ),
            Status::Disconnected => (
                format!("Disconnected from {short}"),
                header_button("back", IconName::ArrowLeft, "Back"),
            ),
            Status::Failed { .. } => (
                "Couldn't connect".to_string(),
                header_button("back", IconName::ArrowLeft, "Back"),
            ),
        };
        page_header(
            title,
            button.on_click(cx.listener(|this, _, _, cx| this.close(cx))),
        )
    }

    fn render_remote(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let status = match self.status {
            Status::Connecting => status_label("Connecting", theme.warning),
            Status::Connected => path_label(self.path, cx),
            Status::Disconnected => status_label("Disconnected", theme.muted_foreground),
            Status::Failed { .. } => status_label("Failed", theme.danger),
        };

        let footer = match &self.status {
            Status::Disconnected => Some((
                SharedString::from("The connection was closed"),
                theme.muted_foreground,
                "Reconnect",
            )),
            Status::Failed { message, .. } => Some((message.clone(), theme.danger, "Try again")),
            _ => None,
        };

        Card::new()
            .w_full()
            .header(
                CardHeader::new()
                    .title(CardTitle::new("Remote computer"))
                    .action(status.h_6()),
            )
            .content(
                CardContent::new().child(
                    list_row(cx)
                        .pr_3()
                        .child(icon_tile(IconName::Monitor, cx))
                        .map(|row| match &self.host_name {
                            Some(name) => row.child(peer_label(
                                "host",
                                &Peer {
                                    id: self.host_id,
                                    name: name.clone(),
                                },
                                cx,
                            )),
                            None => row.child(copyable_id("host", self.host_id, cx)),
                        })
                        .when(matches!(self.status, Status::Connecting), |row| {
                            row.child(Spinner::new().xsmall().color(theme.muted_foreground))
                        }),
                ),
            )
            .when_some(footer, |card, (message, color, action)| {
                card.footer(
                    CardFooter::new()
                        .gap_3()
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_2()
                                .text_xs()
                                .text_color(color)
                                .child(Icon::new(IconName::CircleAlert).xsmall().flex_none())
                                .child(div().flex_1().min_w_0().child(message)),
                        )
                        .child(
                            Button::new("reconnect")
                                .primary()
                                .flex_none()
                                .h_8()
                                .px_3()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .icon(IconName::RotateCw)
                                .label(action)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.connect(window, cx)),
                                ),
                        ),
                )
            })
    }

    fn render_ports(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = self
            .ports
            .iter()
            .map(|port| {
                if self.editing == Some(port.forward.id) {
                    self.render_editing_row(port, cx).into_any_element()
                } else {
                    self.render_port_row(port, cx).into_any_element()
                }
            })
            .collect();

        let empty = match self.status {
            Status::Connecting => "Waiting for the host",
            _ => "The host isn't sharing any ports yet",
        };

        Card::new()
            .w_full()
            .header(
                CardHeader::new()
                    .title(CardTitle::new("Forwarded ports"))
                    .description(CardDescription::new(
                        "Open these addresses to reach the host's ports",
                    )),
            )
            .content(CardContent::new().child(if rows.is_empty() {
                empty_state(empty, cx).into_any_element()
            } else {
                v_flex().gap_1p5().children(rows).into_any_element()
            }))
    }

    fn render_port_row(&self, port: &RemotePort, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let id = port.forward.id;
        let remote = port.forward.port.number;
        let local = self.local_port(remote);
        let tcp = port.forward.port.protocol == Protocol::Tcp;

        let (state, color) = match &port.state {
            PortState::Starting => ("Opening", theme.warning),
            PortState::Listening => ("Ready", theme.success),
            PortState::Failed(_) => ("Failed", theme.danger),
            PortState::Unsupported => ("Unsupported", theme.muted_foreground),
        };

        let mut details = Vec::new();
        if let Some(name) = services::find(remote).map(|service| service.name) {
            details.push(name.to_string());
        }
        if local != remote {
            details.push(format!("Host port {remote}"));
        }
        match port.streams {
            0 => {}
            1 => details.push("1 connection".to_string()),
            streams => details.push(format!("{streams} connections")),
        }
        let detail = (!details.is_empty()).then(|| details.join(" · "));

        let address = if tcp {
            copyable(
                SharedString::from(format!("address-{id}")),
                format!("localhost:{local}"),
                "Address copied to clipboard",
                cx,
            )
            .flex_none()
            .text_sm()
            .text_color(theme.foreground)
            .hover(|style| style.text_color(theme.primary))
            .into_any_element()
        } else {
            div()
                .font_family(theme.mono_font_family.clone())
                .text_color(theme.muted_foreground)
                .child(remote.to_string())
                .into_any_element()
        };

        v_flex()
            .gap_1p5()
            .child(
                list_row(cx)
                    .child(service_tile(remote, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(h_flex().child(address))
                            .when_some(detail, |this, detail| {
                                this.child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(detail),
                                )
                            }),
                    )
                    .child(
                        Tag::secondary()
                            .small()
                            .rounded_full()
                            .child(port.forward.port.protocol.to_string().to_uppercase()),
                    )
                    .child(status_label(state, color).w(px(72.)))
                    .child(
                        Button::new(SharedString::from(format!("edit-port-{id}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Pencil)
                            .tooltip("Change local port")
                            .when(!tcp, |button| button.invisible())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_editing(id, window, cx)
                            })),
                    ),
            )
            .when_some(
                match &port.state {
                    PortState::Failed(error) => Some(error.clone()),
                    _ => None,
                },
                |this, error| this.child(error_text(error, cx).px_1()),
            )
    }

    fn render_editing_row(&self, port: &RemotePort, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let remote = port.forward.port.number;

        v_flex()
            .gap_1p5()
            .child(
                list_row(cx)
                    .child(service_tile(remote, cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .child(
                                div()
                                    .flex_none()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child("localhost:"),
                            )
                            .child(
                                Input::new(&self.local_input)
                                    .small()
                                    .w(px(88.))
                                    .font_family(theme.mono_font_family.clone())
                                    .bg(theme.background),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("for host port {remote}")),
                            ),
                    )
                    .child(
                        Button::new("save-local-port")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Check)
                            .tooltip("Save")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_local_port(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("cancel-local-port")
                            .ghost()
                            .xsmall()
                            .icon(IconName::X)
                            .tooltip("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_editing(cx))),
                    ),
            )
            .when_some(self.edit_error.clone(), |this, error| {
                this.child(error_text(error, cx).px_1())
            })
    }
}

impl Render for ConnectPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let not_allowed = matches!(
            self.status,
            Status::Failed {
                not_allowed: true,
                ..
            }
        );

        v_flex()
            .w_full()
            .gap_4()
            .child(self.render_header(cx))
            .child(self.render_remote(cx))
            .when(
                matches!(self.status, Status::Connecting | Status::Connected),
                |this| this.child(self.render_ports(cx)),
            )
            .when(not_allowed, |this| {
                this.child(IdentityCard::new(Identity::Ready(self.computer.id())))
            })
    }
}
