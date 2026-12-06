mod components;
mod config;
mod fonts;
mod pages;
mod theme;

use std::{error::Error as StdError, path::PathBuf};

use clap::Parser;

use components::{ConnectCard, HostCard, Identity, IdentityCard, MAX_WIDTH, Navbar};
use connect_computer_core::Computer;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::*;
use pages::{HostPage, HostPageEvent};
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
}

struct ConnectComputer {
    runtime: Runtime,
    computer: Option<Computer>,
    identity: Identity,
    page: Page,
    connect_card: Entity<ConnectCard>,
    host_page: Option<Entity<HostPage>>,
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

        cx.spawn(async move |this, cx| {
            let result = bind.await;
            let _ = this.update(cx, |this, cx| {
                this.identity = match result {
                    Ok(Ok(computer)) => {
                        let id = computer.id();
                        this.computer = Some(computer);
                        Identity::Ready(id)
                    }
                    Ok(Err(error)) => Identity::Failed(describe(&error).into()),
                    Err(error) => Identity::Failed(describe(&error).into()),
                };
                cx.notify();
            });
        })
        .detach();

        Self {
            runtime,
            computer: None,
            identity: Identity::Starting,
            page: Page::Home,
            connect_card: cx.new(|cx| ConnectCard::new(window, cx)),
            host_page: None,
            _subscriptions: Vec::new(),
        }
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
            .into_any_element()
    }
}

impl Render for ConnectComputer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .child(Navbar::new())
            .child(
                div()
                    .id("content")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(h_flex().w_full().justify_center().p_5().child(
                        div().w_full().max_w(px(MAX_WIDTH)).child(match &self.page {
                            Page::Host => match &self.host_page {
                                Some(host_page) => host_page.clone().into_any_element(),
                                None => self.render_home(cx),
                            },
                            Page::Home => self.render_home(cx),
                        }),
                    )),
            )
    }
}

fn describe(error: &dyn StdError) -> String {
    let mut description = error.to_string();
    let mut source = error.source();
    while let Some(error) = source {
        description.push_str(&format!(": {error}"));
        source = error.source();
    }
    description
}

fn main() {
    let args = Args::parse();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            config::init(cx);
            fonts::init(cx);
            let bounds = Bounds::centered(None, size(px(720.), px(520.)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| ConnectComputer::new(args.endpoint_key_file, window, cx)),
            )
            .expect("failed to open window");
        });
}
