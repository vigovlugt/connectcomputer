use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit::*;

use super::{Card, CardContent, CardDescription, CardTitle};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct HostCard {
    disabled: bool,
    on_open: Option<ClickHandler>,
}

impl HostCard {
    pub fn new() -> Self {
        Self {
            disabled: false,
            on_open: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_open(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for HostCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();

        let mut button = Button::new("host")
            .primary()
            .large()
            .h_8()
            .px_4()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .label("Host")
            .child(Icon::new(IconName::ArrowRight).small())
            .disabled(self.disabled);
        if let Some(on_open) = self.on_open {
            button = button.on_click(move |event, window, cx| on_open(event, window, cx));
        }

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
                    .child(button),
            ),
        )
    }
}
