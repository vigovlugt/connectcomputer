mod components;
mod fonts;
mod theme;

use std::error::Error as StdError;

use components::{ConnectCard, HostCard, Identity, IdentityCard, MAX_WIDTH, Navbar};
use connect_computer_core::Application;
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::*;
use tokio::runtime::Runtime;

struct ConnectComputer {
    _runtime: Runtime,
    application: Option<Application>,
    identity: Identity,
    connect_card: Entity<ConnectCard>,
}

impl ConnectComputer {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let runtime = Runtime::new().expect("failed to start async runtime");
        let bind = runtime.spawn(async {
            let mut application = Application::new();
            application.bind(None).await.map(|()| application)
        });

        cx.spawn(async move |this, cx| {
            let result = bind.await;
            let _ = this.update(cx, |this, cx| {
                this.identity = match result {
                    Ok(Ok(application)) => match application.endpoint() {
                        Ok(endpoint) => {
                            let id = endpoint.id();
                            this.application = Some(application);
                            Identity::Ready(id)
                        }
                        Err(error) => Identity::Failed(describe(&error).into()),
                    },
                    Ok(Err(error)) => Identity::Failed(describe(&error).into()),
                    Err(error) => Identity::Failed(describe(&error).into()),
                };
                cx.notify();
            });
        })
        .detach();

        Self {
            _runtime: runtime,
            application: None,
            identity: Identity::Starting,
            connect_card: cx.new(|cx| ConnectCard::new(window, cx)),
        }
    }
}

impl Render for ConnectComputer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .child(Navbar::new(self.identity.clone()))
            .child(
                v_flex().flex_1().items_center().p_5().child(
                    v_flex()
                        .w_full()
                        .max_w(px(MAX_WIDTH))
                        .gap_4()
                        .child(HostCard::new())
                        .child(self.connect_card.clone())
                        .child(IdentityCard::new(self.identity.clone())),
                ),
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
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            fonts::init(cx);
            let bounds = Bounds::centered(None, size(px(720.), px(520.)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| ConnectComputer::new(window, cx)),
            )
            .expect("failed to open window");
        });
}
