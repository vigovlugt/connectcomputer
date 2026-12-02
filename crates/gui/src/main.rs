use gpui_kit::component::{button::*, label::Label};
use gpui_kit::*;

struct ConnectComputer;

impl Render for ConnectComputer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .child(Label::new(format!(
                "connect.computer ({})",
                String::from_utf8_lossy(connect_computer_core::ALPN)
            )))
    }
}

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(640.), px(480.)), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| ConnectComputer),
        )
        .expect("failed to open window");
    });
}
