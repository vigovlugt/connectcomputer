use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputState},
    v_flex,
};
use gpui_kit::*;

use super::{Card, CardContent, CardDescription, CardHeader, CardTitle};

pub struct ConnectCard {
    computer_id: Entity<InputState>,
}

impl ConnectCard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            computer_id: cx
                .new(|cx| InputState::new(window, cx).placeholder("Paste a computer ID")),
        }
    }
}

impl Render for ConnectCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        Card::new()
            .w_full()
            .header(
                CardHeader::new().child(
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
                                .child(Icon::new(IconName::Link).small()),
                        )
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(CardTitle::new("Connect to a computer"))
                                .child(CardDescription::new("Use the ID someone shared with you")),
                        ),
                ),
            )
            .content(
                CardContent::new().child(
                    v_flex()
                        .gap_3()
                        .child(
                            Input::new(&self.computer_id)
                                .h_9()
                                .text_sm()
                                .font_family(theme.mono_font_family.clone())
                                .bg(theme.background),
                        )
                        .child(
                            Button::new("connect")
                                .primary()
                                .large()
                                .w_full()
                                .h_10()
                                .px_4()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .label("Connect")
                                .child(Icon::new(IconName::ArrowRight).small()),
                        ),
                ),
            )
    }
}
