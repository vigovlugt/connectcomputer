use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::*;

use super::{Identity, MAX_WIDTH};

#[derive(IntoElement)]
pub struct Navbar {
    identity: Identity,
}

impl Navbar {
    pub fn new(identity: Identity) -> Self {
        Self { identity }
    }
}

impl RenderOnce for Navbar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (label, color) = match self.identity {
            Identity::Starting => ("Connecting", theme.muted_foreground),
            Identity::Ready(_) => ("Online", theme.success),
            Identity::Failed(_) => ("Offline", theme.danger),
        };

        h_flex()
            .w_full()
            .justify_center()
            .px_5()
            .py_4()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                h_flex()
                    .w_full()
                    .max_w(px(MAX_WIDTH))
                    .justify_between()
                    .child(
                        h_flex()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.foreground)
                            .child("connect")
                            .child(div().text_color(theme.primary).child("computer")),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_sm()
                            .text_color(color)
                            .child(div().size_1p5().rounded_full().bg(color))
                            .child(label),
                    ),
            )
    }
}
