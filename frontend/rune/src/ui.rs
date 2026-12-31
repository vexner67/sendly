use crate::locale::text;
use crate::theme::Palette;
use rune::{col, el, Align, Color, El};

pub const CARD_RADIUS: f32 = 12.0;
pub const CONTROL_RADIUS: f32 = 4.0;
pub const ROW_RADIUS: f32 = 6.0;
pub const INPUT_RADIUS: f32 = 6.0;
pub const DIALOG_RADIUS: f32 = 12.0;
pub const STATUS_RADIUS: f32 = 6.0;
pub const BUTTON_HEIGHT: f32 = 40.0;
pub const INPUT_HEIGHT: f32 = 40.0;
pub const NAV_HEIGHT: f32 = 36.0;
pub const DESKTOP_BREAKPOINT: f32 = 960.0;
pub const DESKTOP_EDGE: f32 = 24.0;
pub const GUTTER: f32 = 16.0;
pub const TOPBAR_HEIGHT: f32 = 56.0;
pub const HEADER_CONTROL_RIGHT_INSET: f32 = 12.0;
pub const HEADER_CONTROL_GAP: f32 = 2.0;
pub const GITHUB_BUTTON_SIZE: f32 = 40.0;
pub const GITHUB_ICON_SIZE: f32 = 24.0;
pub const GITHUB_CORNER_ICON_SIZE: f32 = 20.0;
pub const GITHUB_CORNER_INSET: f32 = 17.5;
pub const MENU_BUTTON_SIZE: f32 = 44.0;
pub const MENU_LINE_WIDTH: f32 = 16.0;
pub const MENU_LINE_HEIGHT: f32 = 1.5;
pub const MENU_LINE_TOP: f32 = 21.5;
pub const MENU_LINE_OFFSET: f32 = 3.5;
pub const CONTENT_MAX_WIDTH: f32 = 560.0;
pub const PAGE_MAX_WIDTH: f32 = 1728.0;
pub const SIDEBAR_NAV_STEP: f32 = 32.0;
pub const NOTIFICATION_TOP_INSET: f32 = 64.0;
pub const NOTIFICATION_RIGHT_INSET: f32 = 16.0;
pub const NOTIFICATION_MAX_WIDTH: f32 = 360.0;
pub const NOTIFICATION_GAP: f32 = 8.0;

pub fn page_width(window_width: f32) -> f32 {
    window_width.min(PAGE_MAX_WIDTH)
}

pub fn sidebar_width(window_width: f32) -> f32 {
    let page_width = page_width(window_width);
    DESKTOP_EDGE + (page_width - 2.0 * DESKTOP_EDGE - 4.0 * GUTTER) / 5.0
}

pub fn nav_index(index: usize) -> String {
    format!("[{index}]")
}

#[derive(Clone, Copy)]
struct ButtonColors {
    fill: Color,
    ink: Color,
    hover_fill: Color,
    press_fill: Color,
    border: Color,
    hover_border: Color,
}

pub fn card(children: Vec<El>, palette: &Palette) -> El {
    col()
        .w_full()
        .gap(12.0)
        .padding(24.0)
        .radius(CARD_RADIUS)
        .fill(palette.card_fill())
        .box_shadows_slice(&palette.field_shadows(false))
        .children(children)
}

pub fn heading(content: impl Into<String>, palette: &Palette, window_width: f32) -> El {
    let style = if window_width > DESKTOP_BREAKPOINT {
        Palette::desktop_heading(window_width)
    } else {
        Palette::heading()
    };
    text(content.into())
        .h(if window_width < 520.0 { 68.0 } else { 40.0 })
        .role("heading")
        .font(style)
        .color(palette.ink)
        .wrap()
}

pub fn support_style(window_width: f32) -> rune::TextStyle {
    if window_width > DESKTOP_BREAKPOINT {
        Palette::lead()
    } else {
        Palette::small()
    }
}

pub fn support_text(content: impl Into<String>, palette: &Palette, window_width: f32) -> El {
    text(content.into())
        .font(support_style(window_width))
        .color(palette.muted)
        .wrap()
}

pub fn section_title(content: impl Into<String>, palette: &Palette) -> El {
    text(content.into())
        .font(Palette::section())
        .color(palette.ink)
        .wrap()
}

pub fn body_text(content: impl Into<String>, palette: &Palette) -> El {
    text(content.into())
        .font(Palette::body())
        .color(palette.ink)
        .wrap()
}

pub fn muted_text(content: impl Into<String>, palette: &Palette) -> El {
    text(content.into())
        .font(Palette::small())
        .color(palette.muted)
        .wrap()
}

fn styled_button(key: &str, colors: ButtonColors, palette: &Palette) -> El {
    el().key(key)
        .role("button")
        .press_scale(0.985)
        .focusable(true)
        .h(BUTTON_HEIGHT)
        .px(12.0)
        .center()
        .radius(CONTROL_RADIUS)
        .fill(colors.fill)
        .hover_fill(colors.hover_fill)
        .press_fill(colors.press_fill)
        .border(1.0, colors.border)
        .hover_border(colors.hover_border)
        .focus_ring(2.0, 2.0, palette.accent)
        .focus_ring_radius(CONTROL_RADIUS)
}

fn button_base(key: &str, label: &str, colors: ButtonColors, palette: &Palette) -> El {
    styled_button(key, colors, palette)
        .label(crate::locale::translate(label))
        .child(
            text(crate::locale::translate(label).to_uppercase())
                .font(Palette::button())
                .color(colors.ink)
                .wrap()
                .max_w_full()
                .align(Align::Center),
        )
}

pub fn primary_button(key: &str, label: &str, palette: &Palette) -> El {
    let colors = ButtonColors {
        fill: palette.primary,
        ink: palette.on_primary,
        hover_fill: palette.primary_hover,
        press_fill: palette.primary_pressed,
        border: palette.primary,
        hover_border: palette.primary_hover,
    };
    button_base(key, label, colors, palette)
        .w(200.0)
        .max_w_full()
        .self_end()
}

fn surface_button(key: &str, label: &str, palette: &Palette) -> El {
    let colors = ButtonColors {
        fill: palette.secondary_fill(),
        ink: palette.ink,
        hover_fill: palette.surface_hover,
        press_fill: palette.surface_pressed,
        border: palette.border,
        hover_border: palette.border_strong,
    };
    button_base(key, label, colors, palette)
}

pub fn secondary_button(key: &str, label: &str, palette: &Palette) -> El {
    surface_button(key, label, palette)
}

pub fn neutral_button(key: &str, label: &str, palette: &Palette) -> El {
    surface_button(key, label, palette)
}

pub fn danger_button(key: &str, label: &str, palette: &Palette) -> El {
    let colors = ButtonColors {
        fill: palette.secondary_fill(),
        ink: palette.danger,
        hover_fill: palette.danger_surface,
        press_fill: palette.danger_surface,
        border: palette.border,
        hover_border: palette.danger_border,
    };
    button_base(key, label, colors, palette)
}

fn status_container(key: &str, message: &str, colors: (Color, Color, Color)) -> El {
    let (fill, border, ink) = colors;
    el().key(key)
        .role("status")
        .w_full()
        .padding(12.0)
        .radius(STATUS_RADIUS)
        .fill(fill)
        .border(1.0, border)
        .child(
            text(message.to_string())
                .font(Palette::body())
                .color(ink)
                .wrap(),
        )
}

pub fn status_box(message: &str, error: bool, palette: &Palette) -> El {
    let colors = if error {
        (
            palette.danger_surface,
            palette.danger_border,
            palette.danger,
        )
    } else {
        (palette.info_surface, palette.info_border, palette.info_ink)
    };
    status_container("status", message, colors)
}

pub fn warning_box(message: &str, palette: &Palette) -> El {
    let colors = (
        palette.warning_surface,
        palette.warning_border,
        palette.warning_ink,
    );
    status_container("status", message, colors)
}

pub fn inline_error(message: &str, palette: &Palette) -> El {
    text(message.to_string())
        .font(Palette::small())
        .color(palette.danger)
        .wrap()
}

pub fn style_input(element: El, invalid: bool, palette: &Palette) -> El {
    let field = element
        .h(INPUT_HEIGHT)
        .px(12.0)
        .py(8.0)
        .radius(INPUT_RADIUS)
        .fill(palette.field_fill())
        .box_shadows_slice(&palette.field_shadows(false))
        .focus_ring(
            1.0,
            -1.0,
            if invalid {
                palette.danger
            } else {
                palette.input_focus()
            },
        )
        .focus_ring_always()
        .focus_ring_radius(INPUT_RADIUS)
        .color(palette.ink);
    if invalid {
        field.border(1.0, palette.danger_border)
    } else {
        field
            .hover_fill(palette.input_hover())
            .focus_fill(palette.field_fill())
    }
}

pub fn form(mut children: Vec<El>, palette: &Palette) -> El {
    let action = children
        .pop()
        .expect("form action")
        .w(200.0)
        .max_w_full()
        .self_end();
    let body = col().w_full().gap(16.0).children(children);
    card(vec![body, action], palette)
        .key("primary-form")
        .gap(20.0)
}
