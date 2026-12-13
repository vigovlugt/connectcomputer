use connectcomputer_core::update::Update;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
};
use gpui_kit::*;

#[derive(IntoElement)]
pub struct UpdateNotice {
    update: Update,
}

impl UpdateNotice {
    pub fn new(update: Update) -> Self {
        Self { update }
    }
}

impl RenderOnce for UpdateNotice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let url = self.update.url;

        h_flex()
            .w_full()
            .justify_center()
            .gap_1p5()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(format!("Version {} is available", self.update.latest))
            .child("·")
            .child(
                Button::new("download-update")
                    .link()
                    .xsmall()
                    .text_xs()
                    .label("Download")
                    .child(Icon::new(IconName::ExternalLink).xsmall())
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
    }
}
