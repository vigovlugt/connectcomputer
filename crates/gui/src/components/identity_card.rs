use connect_computer_core::EndpointId;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme, Icon, Sizable, button::Button, h_flex};
use gpui_kit::*;

use super::{Card, CardContent, CardHeader, CardTitle};

#[derive(Clone)]
pub enum Identity {
    Starting,
    Ready(EndpointId),
    Failed(SharedString),
}

#[derive(IntoElement)]
pub struct IdentityCard {
    identity: Identity,
}

impl IdentityCard {
    pub fn new(identity: Identity) -> Self {
        Self { identity }
    }
}

impl RenderOnce for IdentityCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let mut header = CardHeader::new().title(CardTitle::new("Your computer ID"));

        let value = match self.identity {
            Identity::Starting => div()
                .text_color(theme.muted_foreground)
                .child("Starting...")
                .into_any_element(),
            Identity::Ready(id) => {
                let id = SharedString::from(id.to_string());
                let copied = id.clone();
                header = header.action(
                    Button::new("copy-id")
                        .outline()
                        .small()
                        .h_7()
                        .px_3()
                        .text_xs()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(Icon::new(IconName::Copy).small())
                                .child("Copy"),
                        )
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()))
                        }),
                );
                div()
                    .font_family(theme.mono_font_family.clone())
                    .line_height(relative(1.6))
                    .child(id)
                    .into_any_element()
            }
            Identity::Failed(error) => h_flex()
                .gap_2()
                .text_color(theme.danger)
                .child(Icon::new(IconName::CircleAlert).small())
                .child(error)
                .into_any_element(),
        };

        Card::new()
            .w_full()
            .gap_2()
            .header(header)
            .content(CardContent::new().child(value))
    }
}
