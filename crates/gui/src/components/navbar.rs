use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::*;

use super::{MAX_WIDTH, PADDING};

#[derive(IntoElement)]
pub struct Navbar;

impl Navbar {
    pub fn new() -> Self {
        Self
    }
}

impl RenderOnce for Navbar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();

        h_flex()
            .w_full()
            .justify_center()
            .px(px(PADDING))
            .py_4()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                h_flex().w_full().max_w(px(MAX_WIDTH)).child(
                    h_flex()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.foreground)
                        .child("connect")
                        .child(div().text_color(theme.primary).child("computer")),
                ),
            )
    }
}
