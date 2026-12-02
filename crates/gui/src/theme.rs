use gpui_kit::component::{Colorize, Theme, ThemeMode};
use gpui_kit::*;

const PRIMARY: u32 = 0xff2056;
const PRIMARY_FOREGROUND: u32 = 0xfff1f2;
const BACKGROUND: u32 = 0x0a0a0a;
const FOREGROUND: u32 = 0xfafafa;
const CARD: u32 = 0x171717;
const SECONDARY: u32 = 0x262626;
const MUTED_FOREGROUND: u32 = 0xa1a1a1;
const DESTRUCTIVE: u32 = 0xff6467;
const RING: u32 = 0x737373;

pub fn card() -> Hsla {
    rgb(CARD).into()
}

pub fn init(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        let primary: Hsla = rgb(PRIMARY).into();
        let primary_foreground: Hsla = rgb(PRIMARY_FOREGROUND).into();
        let background: Hsla = rgb(BACKGROUND).into();
        let foreground: Hsla = rgb(FOREGROUND).into();
        let card = card();
        let secondary: Hsla = rgb(SECONDARY).into();
        let muted_foreground: Hsla = rgb(MUTED_FOREGROUND).into();
        let destructive: Hsla = rgb(DESTRUCTIVE).into();
        let border = white().opacity(0.1);
        let input = white().opacity(0.15);

        theme.background = background;
        theme.foreground = foreground;
        theme.border = border;
        theme.input = input;
        theme.ring = rgb(RING).into();

        theme.primary = primary;
        theme.primary_hover = primary.opacity(0.9);
        theme.primary_active = primary.opacity(0.8);
        theme.primary_foreground = primary_foreground;
        theme.button_primary = primary;
        theme.button_primary_hover = primary.opacity(0.9);
        theme.button_primary_active = primary.opacity(0.8);
        theme.button_primary_foreground = primary_foreground;

        theme.secondary = secondary;
        theme.secondary_hover = secondary.lighten(0.1);
        theme.secondary_active = secondary.darken(0.1);
        theme.secondary_foreground = foreground;
        theme.muted = secondary;
        theme.muted_foreground = muted_foreground;
        theme.accent = secondary;
        theme.accent_foreground = foreground;

        theme.popover = card;
        theme.popover_foreground = foreground;
        theme.sidebar = card;
        theme.sidebar_border = border;
        theme.title_bar = background;
        theme.title_bar_border = border;

        theme.danger = destructive;
        theme.danger_hover = destructive.lighten(0.1);
        theme.danger_active = destructive.darken(0.1);
    });
}
