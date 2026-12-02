#![allow(dead_code)]

use gpui_kit::component::{ActiveTheme, Sizable, Size, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::theme::card;

fn spacing(size: Size) -> Pixels {
    match size {
        Size::XSmall | Size::Small => px(12.),
        _ => px(16.),
    }
}

fn is_small(size: Size) -> bool {
    matches!(size, Size::XSmall | Size::Small)
}

#[derive(IntoElement)]
pub struct Card {
    style: StyleRefinement,
    size: Size,
    header: Option<CardHeader>,
    contents: Vec<CardContent>,
    footer: Option<CardFooter>,
}

impl Card {
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            size: Size::default(),
            header: None,
            contents: Vec::new(),
            footer: None,
        }
    }

    pub fn header(mut self, header: CardHeader) -> Self {
        self.header = Some(header);
        self
    }

    pub fn content(mut self, content: CardContent) -> Self {
        self.contents.push(content);
        self
    }

    pub fn footer(mut self, footer: CardFooter) -> Self {
        self.footer = Some(footer);
        self
    }
}

impl Styled for Card {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Sizable for Card {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self
    }
}

impl RenderOnce for Card {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let spacing = spacing(self.size);
        let small = is_small(self.size);
        let has_footer = self.footer.is_some();

        v_flex()
            .gap(spacing)
            .overflow_hidden()
            .rounded_xl()
            .border_1()
            .border_color(theme.foreground.opacity(0.1))
            .bg(card())
            .pt(spacing)
            .when(!has_footer, |this| this.pb(spacing))
            .text_sm()
            .text_color(theme.foreground)
            .refine_style(&self.style)
            .children(
                self.header
                    .map(|header| header.spacing(spacing).small_title(small)),
            )
            .children(
                self.contents
                    .into_iter()
                    .map(|content| content.spacing(spacing)),
            )
            .children(self.footer.map(|footer| footer.spacing(spacing)))
    }
}

#[derive(IntoElement)]
pub struct CardHeader {
    style: StyleRefinement,
    spacing: Pixels,
    small_title: bool,
    title: Option<CardTitle>,
    description: Option<CardDescription>,
    children: Vec<AnyElement>,
    action: Option<AnyElement>,
}

impl CardHeader {
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            spacing: px(16.),
            small_title: false,
            title: None,
            description: None,
            children: Vec::new(),
            action: None,
        }
    }

    pub fn title(mut self, title: CardTitle) -> Self {
        self.title = Some(title);
        self
    }

    pub fn description(mut self, description: CardDescription) -> Self {
        self.description = Some(description);
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    fn spacing(mut self, spacing: Pixels) -> Self {
        self.spacing = spacing;
        self
    }

    fn small_title(mut self, small_title: bool) -> Self {
        self.small_title = small_title;
        self
    }
}

impl ParentElement for CardHeader {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for CardHeader {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CardHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let small_title = self.small_title;

        h_flex()
            .items_start()
            .gap_1()
            .px(self.spacing)
            .refine_style(&self.style)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .children(self.title.map(
                        |title| {
                            if small_title { title.small() } else { title }
                        },
                    ))
                    .children(self.description)
                    .children(self.children),
            )
            .children(
                self.action
                    .map(|action| div().flex_none().self_start().child(action)),
            )
    }
}

#[derive(IntoElement)]
pub struct CardTitle {
    style: StyleRefinement,
    size: Size,
    text: SharedString,
}

impl CardTitle {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            size: Size::default(),
            text: text.into(),
        }
    }
}

impl Sizable for CardTitle {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self
    }
}

impl Styled for CardTitle {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CardTitle {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .map(|this| {
                if is_small(self.size) {
                    this.text_sm()
                } else {
                    this.text_base()
                }
            })
            .line_height(relative(1.375))
            .font_weight(FontWeight::MEDIUM)
            .refine_style(&self.style)
            .child(self.text)
    }
}

#[derive(IntoElement)]
pub struct CardDescription {
    style: StyleRefinement,
    text: SharedString,
}

impl CardDescription {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            text: text.into(),
        }
    }
}

impl Styled for CardDescription {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CardDescription {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .refine_style(&self.style)
            .child(self.text)
    }
}

#[derive(IntoElement)]
pub struct CardContent {
    style: StyleRefinement,
    spacing: Pixels,
    children: Vec<AnyElement>,
}

impl CardContent {
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            spacing: px(16.),
            children: Vec::new(),
        }
    }

    fn spacing(mut self, spacing: Pixels) -> Self {
        self.spacing = spacing;
        self
    }
}

impl ParentElement for CardContent {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for CardContent {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CardContent {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .px(self.spacing)
            .refine_style(&self.style)
            .children(self.children)
    }
}

#[derive(IntoElement)]
pub struct CardFooter {
    style: StyleRefinement,
    spacing: Pixels,
    children: Vec<AnyElement>,
}

impl CardFooter {
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            spacing: px(16.),
            children: Vec::new(),
        }
    }

    fn spacing(mut self, spacing: Pixels) -> Self {
        self.spacing = spacing;
        self
    }
}

impl ParentElement for CardFooter {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for CardFooter {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CardFooter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();

        h_flex()
            .items_center()
            .rounded_b_xl()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.muted.opacity(0.5))
            .p(self.spacing)
            .refine_style(&self.style)
            .children(self.children)
    }
}
