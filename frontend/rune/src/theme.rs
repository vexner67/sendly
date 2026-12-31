use rune::{hex, tok::type_, Color, Family, Shadow, TextStyle};

pub const BRAND_FONT_FAMILY: &str = "OpenMono";
pub const BRAND_FONT: &[u8] = include_bytes!("../fonts/OpenMono-Regular.ttf");

pub fn register_fonts() -> Vec<String> {
    let mut fonts = rune::text::add_static_font(BRAND_FONT);
    fonts.extend(rune::text::add_static_font(include_bytes!(
        "../fonts/OpenMono-Bold.ttf"
    )));
    fonts.extend(rune::text::add_static_font(include_bytes!(
        "../fonts/InterText-Regular.ttf"
    )));
    fonts
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub canvas: Color,
    pub surface: Color,
    pub surface_hover: Color,
    pub surface_pressed: Color,
    pub ink: Color,
    pub muted: Color,
    pub faint: Color,
    pub border: Color,
    pub border_strong: Color,
    pub border_muted: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub primary: Color,
    pub primary_hover: Color,
    pub primary_pressed: Color,
    pub on_primary: Color,
    pub danger: Color,
    pub danger_surface: Color,
    pub danger_border: Color,
    pub warning_surface: Color,
    pub warning_border: Color,
    pub warning_ink: Color,
    pub info_surface: Color,
    pub info_border: Color,
    pub info_ink: Color,
    pub success: Color,
    pub qr_light: Color,
    pub qr_dark: Color,
    pub scrim: Color,
    pub disabled: Color,
    pub white: Color,
}

fn token(value: &str) -> Color {
    hex(value).expect("valid palette hex")
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    fn light() -> Self {
        Self {
            is_dark: false,
            canvas: token("#fbfbfb"),
            surface: token("#ffffff"),
            surface_hover: token("#f5f5f5"),
            surface_pressed: token("#eeeeee"),
            ink: token("#161616"),
            muted: token("#5c5c5c"),
            faint: token("#888888"),
            border: token("#e0e0e0"),
            border_strong: token("#d2d2d2"),
            border_muted: token("#eeeeee"),
            accent: token("#3b5cf6"),
            on_accent: token("#ffffff"),
            primary: token("#161616"),
            primary_hover: token("#3a3a3a"),
            primary_pressed: token("#5c5c5c"),
            on_primary: token("#ffffff"),
            danger: token("#b82d35"),
            danger_surface: token("#fceceb"),
            danger_border: token("#f2bbb7"),
            warning_surface: token("#fefaec"),
            warning_border: token("#f7e5b5"),
            warning_ink: token("#68552b"),
            info_surface: token("#f5f5f5"),
            info_border: token("#e0e0e0"),
            info_ink: token("#161616"),
            success: token("#198b43"),
            qr_light: token("#ffffff"),
            qr_dark: token("#161616"),
            scrim: token("#00000066"),
            disabled: token("#888888"),
            white: token("#ffffff"),
        }
    }

    fn dark() -> Self {
        Self {
            is_dark: true,
            canvas: token("#0c0c0c"),
            surface: token("#161616"),
            surface_hover: token("#1a1a1a"),
            surface_pressed: token("#242424"),
            ink: token("#fafafa"),
            muted: token("#aeaeae"),
            faint: token("#6a6a6a"),
            border: token("#2e2e2e"),
            border_strong: token("#4b4b4b"),
            border_muted: token("#242424"),
            accent: token("#4f8bff"),
            on_accent: token("#ffffff"),
            primary: token("#ffffff"),
            primary_hover: token("#dbdbdb"),
            primary_pressed: token("#aeaeae"),
            on_primary: token("#0c0c0c"),
            danger: token("#f17471"),
            danger_surface: token("#461516"),
            danger_border: token("#97252b"),
            warning_surface: token("#4b4025"),
            warning_border: token("#ac8833"),
            warning_ink: token("#f2cf76"),
            info_surface: token("#1a1a1a"),
            info_border: token("#2e2e2e"),
            info_ink: token("#fafafa"),
            success: token("#6bd586"),
            qr_light: token("#ffffff"),
            qr_dark: token("#161616"),
            scrim: token("#00000099"),
            disabled: token("#6a6a6a"),
            white: token("#ffffff"),
        }
    }

    pub fn card_shadow(&self) -> Shadow {
        Shadow {
            x: 0.0,
            y: 1.0,
            blur: 2.0,
            spread: 0.0,
            color: if self.is_dark {
                token("#00000040")
            } else {
                token("#00000014")
            },
            inset: false,
        }
    }

    pub fn popover_shadow(&self) -> Shadow {
        Shadow {
            x: 0.0,
            y: 8.0,
            blur: 24.0,
            spread: 0.0,
            color: token("#00000033"),
            inset: false,
        }
    }

    pub fn heading() -> TextStyle {
        TextStyle::new(28.0, 400.0)
            .lh(34.0)
            .tracking(-0.5)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn desktop_heading_size(width: f32) -> f32 {
        (width * 0.030).clamp(28.0, 32.0)
    }

    pub fn desktop_heading(width: f32) -> TextStyle {
        let size = Self::desktop_heading_size(width);
        TextStyle::new(size, 400.0)
            .lh(size * 1.05)
            .tracking(-size * 0.03)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn lead() -> TextStyle {
        TextStyle::new(18.0, 400.0).lh(25.2)
    }

    pub fn section() -> TextStyle {
        TextStyle::new(15.0, 400.0)
            .lh(20.0)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn body() -> TextStyle {
        TextStyle::new(13.0, 400.0).lh(20.0).tracking(-0.04)
    }

    pub fn label() -> TextStyle {
        TextStyle::new(13.0, 500.0).lh(16.0).tracking(-0.04)
    }

    pub fn small() -> TextStyle {
        TextStyle::new(12.0, 400.0).lh(16.0)
    }

    pub fn button() -> TextStyle {
        TextStyle::new(13.0, 500.0)
            .lh(20.0)
            .tracking(-0.04)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn field() -> TextStyle {
        TextStyle::new(15.0, 440.0)
            .lh(24.0)
            .family(Family::Named("Inter Text"))
    }

    pub fn menu_item() -> TextStyle {
        TextStyle::new(13.0, 440.0)
            .lh(16.0)
            .tracking(-0.04)
            .family(Family::Named("Inter Text"))
    }

    pub fn password_action() -> TextStyle {
        TextStyle::new(12.0, 500.0)
            .lh(16.0)
            .family(Family::Named("Inter Text"))
    }

    pub fn command() -> TextStyle {
        TextStyle::new(14.0, 400.0)
            .lh(20.0)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn card_fill(&self) -> Color {
        if self.is_dark {
            token("#131313")
        } else {
            self.white
        }
    }

    pub fn input_focus(&self) -> Color {
        if self.is_dark {
            token("#6b8fff")
        } else {
            self.accent
        }
    }

    pub fn input_hover(&self) -> Color {
        if self.is_dark {
            token("#2d2d2d")
        } else {
            token("#f5f5f5")
        }
    }

    pub fn command_icon(&self) -> Color {
        if self.is_dark {
            token("#8f8f8f")
        } else {
            self.muted
        }
    }

    pub fn field_fill(&self) -> Color {
        if self.is_dark {
            token("#242424")
        } else {
            self.white
        }
    }

    pub fn placeholder(&self) -> Color {
        token("#808080")
    }

    pub fn field_hover(&self) -> Color {
        if self.is_dark {
            token("#313131")
        } else {
            self.surface_hover
        }
    }

    pub fn secondary_fill(&self) -> Color {
        if self.is_dark {
            token("#111111")
        } else {
            self.white
        }
    }

    pub fn field_shadows(&self, menu: bool) -> Vec<Shadow> {
        let shadow = |y, blur, spread, color| Shadow {
            x: 0.0,
            y,
            blur,
            spread,
            color: token(color),
            inset: false,
        };
        let depth = if menu { 4.0 } else { 1.0 };
        if self.is_dark {
            vec![
                shadow(-0.5, 0.0, 0.0, "#ffffff0f"),
                shadow(0.0, 0.0, 0.5, "#ffffff29"),
                shadow(depth, 2.0 * depth, 0.0, "#0000004d"),
                shadow(2.0 * depth, 4.0 * depth, 0.0, "#0000004d"),
            ]
        } else {
            vec![
                shadow(0.0, 0.0, 0.5, "#0000001f"),
                shadow(depth, 2.0 * depth, -1.0, "#00000014"),
                shadow(2.0 * depth, 4.0 * depth, 0.0, "#0000000a"),
            ]
        }
    }

    pub fn brand() -> TextStyle {
        TextStyle::new(15.0, 700.0)
            .lh(20.0)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn mobile_brand() -> TextStyle {
        TextStyle::new(20.0, 700.0)
            .lh(25.0)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn nav() -> TextStyle {
        TextStyle::new(13.0, 400.0)
            .lh(20.0)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn sidebar_nav() -> TextStyle {
        TextStyle::new(15.0, 400.0)
            .lh(20.0)
            .family(Family::Named(BRAND_FONT_FAMILY))
    }

    pub fn body_token() -> TextStyle {
        type_::BODY
    }
}
