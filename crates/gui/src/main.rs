#![cfg_attr(windows, windows_subsystem = "windows")]

mod components;
mod config;
mod error;
mod fonts;
mod pages;
mod services;
mod theme;

use std::{borrow::Cow, path::PathBuf};

use clap::Parser;

use components::{
    ConnectCard, ConnectCardEvent, HostCard, Identity, IdentityCard, MAX_WIDTH, PADDING,
    UpdateNotice,
};
use connectcomputer_core::{Computer, EndpointId, update::Update};
use error::describe;
use gpui_kit::assets::AllAssets;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::*;
use pages::{ConnectPage, ConnectPageEvent, HostPage, HostPageEvent};
use tokio::runtime::Runtime;

#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[arg(
        long,
        value_name = "PATH",
        help = "File to load the endpoint key from, created if it does not exist"
    )]
    endpoint_key_file: Option<PathBuf>,
}

enum Page {
    Home,
    Host,
    Connect,
}

struct ConnectComputer {
    runtime: Runtime,
    computer: Option<Computer>,
    identity: Identity,
    update: Option<Update>,
    page: Page,
    connect_card: Entity<ConnectCard>,
    host_page: Option<Entity<HostPage>>,
    connect_page: Option<(Entity<ConnectPage>, Subscription)>,
    _subscriptions: Vec<Subscription>,
}

impl ConnectComputer {
    fn new(
        endpoint_key_file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let runtime = Runtime::new().expect("failed to start async runtime");
        let bind = runtime.spawn(async move { Computer::bind(endpoint_key_file.as_deref()).await });

        let check = runtime.spawn(connectcomputer_core::update::check_for_update());
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(update))) = check.await {
                let _ = this.update(cx, |this, cx| {
                    this.update = Some(update);
                    cx.notify();
                });
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let result = bind.await;
            let _ = this.update(cx, |this, cx| {
                this.identity = match result {
                    Ok(Ok(computer)) => {
                        let id = computer.id();
                        this.computer = Some(computer);
                        this.connect_card
                            .update(cx, |card, cx| card.set_ready(true, cx));
                        Identity::Ready(id)
                    }
                    Ok(Err(error)) => Identity::Failed(describe(&error).into()),
                    Err(error) => Identity::Failed(describe(&error).into()),
                };
                cx.notify();
            });
        })
        .detach();

        let connect_card = cx.new(|cx| ConnectCard::new(window, cx));
        let subscriptions = vec![cx.subscribe_in(
            &connect_card,
            window,
            |this, _, event: &ConnectCardEvent, window, cx| match event {
                ConnectCardEvent::Connect(host_id) => this.open_connect(*host_id, window, cx),
            },
        )];

        Self {
            runtime,
            computer: None,
            identity: Identity::Starting,
            update: None,
            page: Page::Home,
            connect_card,
            host_page: None,
            connect_page: None,
            _subscriptions: subscriptions,
        }
    }

    fn open_connect(&mut self, host_id: EndpointId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(computer) = self.computer.clone() else {
            return;
        };
        let runtime = self.runtime.handle().clone();
        let connect_page = cx.new(|cx| ConnectPage::new(computer, runtime, host_id, window, cx));
        let subscription =
            cx.subscribe(
                &connect_page,
                |this, _, event: &ConnectPageEvent, cx| match event {
                    ConnectPageEvent::Closed => {
                        this.connect_page = None;
                        this.page = Page::Home;
                        cx.notify();
                    }
                },
            );
        self.connect_page = Some((connect_page, subscription));
        self.page = Page::Connect;
        cx.notify();
    }

    fn open_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(computer) = self.computer.clone() else {
            return;
        };
        if self.host_page.is_none() {
            let runtime = self.runtime.handle().clone();
            let host_page = cx.new(|cx| HostPage::new(computer, runtime, window, cx));
            self._subscriptions.push(cx.subscribe(
                &host_page,
                |this, _, event: &HostPageEvent, cx| match event {
                    HostPageEvent::Stopped => {
                        this.page = Page::Home;
                        cx.notify();
                    }
                },
            ));
            self.host_page = Some(host_page);
        } else if let Some(host_page) = &self.host_page {
            host_page.update(cx, |host_page, cx| {
                if !host_page.is_hosting() {
                    host_page.start(window, cx);
                }
            });
        }
        self.page = Page::Host;
        cx.notify();
    }

    fn render_home(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .w_full()
            .gap_4()
            .child(
                HostCard::new()
                    .disabled(self.computer.is_none())
                    .on_open(cx.listener(|this, _, window, cx| this.open_host(window, cx))),
            )
            .child(self.connect_card.clone())
            .child(IdentityCard::new(self.identity.clone()))
            .children(self.update.clone().map(UpdateNotice::new))
            .into_any_element()
    }
}

impl Render for ConnectComputer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .child(
                div()
                    .id("content")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(h_flex().w_full().justify_center().p(px(PADDING)).child(
                        div().w_full().max_w(px(MAX_WIDTH)).child(match &self.page {
                            Page::Host => match &self.host_page {
                                Some(host_page) => host_page.clone().into_any_element(),
                                None => self.render_home(cx),
                            },
                            Page::Connect => match &self.connect_page {
                                Some((connect_page, _)) => connect_page.clone().into_any_element(),
                                None => self.render_home(cx),
                            },
                            Page::Home => self.render_home(cx),
                        }),
                    )),
            )
    }
}

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match services::image(path) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        AllAssets.list(path)
    }
}

fn main() {
    let args = Args::parse();
    gpui_kit::application().with_assets(Assets).run(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        config::init(cx);
        fonts::init(cx);
        let width = MAX_WIDTH + PADDING * 2.;
        let bounds = Bounds::centered(None, size(px(width), px(width * 4. / 3.)), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("connectcomputer".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| ConnectComputer::new(args.endpoint_key_file, window, cx)),
        )
        .expect("failed to open window");
    });
}
