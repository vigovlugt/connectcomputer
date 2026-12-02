use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit::*;

use super::{Card, CardContent, CardDescription, CardTitle};

#[derive(IntoElement)]
pub struct HostCard;

impl HostCard {
    pub fn new() -> Self {
        Self
    }
}

impl RenderOnce for HostCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();

        Card::new().w_full().content(
            CardContent::new().child(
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
                            .child(Icon::new(IconName::Monitor).small()),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(CardTitle::new("Host this computer"))
                            .child(CardDescription::new("Share ports with devices you trust")),
                    )
                    .child(
                        Button::new("host")
                            .primary()
                            .large()
                            .h_8()
                            .px_4()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .label("Host")
                            .child(Icon::new(IconName::ArrowRight).small()),
                    ),
            ),
        )
    }
}
