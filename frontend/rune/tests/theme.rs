use rune::{hex, Color, Family, Shadow, TextStyle};
use sendly_web::theme::Palette;
use sendly_web::ui;

fn color(value: &str) -> Color {
    hex(value).expect("valid hex")
}

fn srgb_encode(channel: f32) -> f64 {
    let linear = channel as f64;
    if linear <= 0.0031308 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

fn srgb_decode(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(color: Color) -> f64 {
    let red = srgb_decode(srgb_encode(color.r));
    let green = srgb_decode(srgb_encode(color.g));
    let blue = srgb_decode(srgb_encode(color.b));
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn contrast_ratio(foreground: Color, background: Color) -> f64 {
    let first = relative_luminance(foreground);
    let second = relative_luminance(background);
    let lighter = first.max(second);
    let darker = first.min(second);
    (lighter + 0.05) / (darker + 0.05)
}

fn assert_style(
    style: TextStyle,
    family: Family,
    size: f32,
    weight: f32,
    line_height: f32,
    tracking: f32,
) {
    assert_eq!(style.family, family);
    assert_eq!(style.size, size);
    assert_eq!(style.weight, weight);
    assert_eq!(style.line_height, line_height);
    assert_eq!(style.tracking, tracking);
}

fn shadow(y: f32, blur: f32, spread: f32, color: Color) -> Shadow {
    Shadow {
        x: 0.0,
        y,
        blur,
        spread,
        color,
        inset: false,
    }
}

#[test]
fn light_palette_matches_opencode_tokens() {
    let palette = Palette::new(false);
    assert!(!palette.is_dark);
    assert_eq!(palette.canvas, color("#fbfbfb"));
    assert_eq!(palette.surface, color("#ffffff"));
    assert_eq!(palette.surface_hover, color("#f5f5f5"));
    assert_eq!(palette.surface_pressed, color("#eeeeee"));
    assert_eq!(palette.ink, color("#161616"));
    assert_eq!(palette.muted, color("#5c5c5c"));
    assert_eq!(palette.faint, color("#888888"));
    assert_eq!(palette.border, color("#e0e0e0"));
    assert_eq!(palette.border_strong, color("#d2d2d2"));
    assert_eq!(palette.border_muted, color("#eeeeee"));
    assert_eq!(palette.accent, color("#3b5cf6"));
    assert_eq!(palette.on_accent, color("#ffffff"));
    assert_eq!(palette.primary, color("#161616"));
    assert_eq!(palette.primary_hover, color("#3a3a3a"));
    assert_eq!(palette.primary_pressed, color("#5c5c5c"));
    assert_eq!(palette.on_primary, color("#ffffff"));
    assert_eq!(palette.danger, color("#b82d35"));
    assert_eq!(palette.danger_surface, color("#fceceb"));
    assert_eq!(palette.danger_border, color("#f2bbb7"));
    assert_eq!(palette.warning_surface, color("#fefaec"));
    assert_eq!(palette.warning_border, color("#f7e5b5"));
    assert_eq!(palette.warning_ink, color("#68552b"));
    assert_eq!(palette.info_surface, color("#f5f5f5"));
    assert_eq!(palette.info_border, color("#e0e0e0"));
    assert_eq!(palette.info_ink, color("#161616"));
    assert_eq!(palette.success, color("#198b43"));
    assert_eq!(palette.qr_light, color("#ffffff"));
    assert_eq!(palette.qr_dark, color("#161616"));
    assert_eq!(palette.scrim, color("#00000066"));
    assert_eq!(palette.disabled, color("#888888"));
    assert_eq!(palette.white, color("#ffffff"));
}

#[test]
fn dark_palette_matches_opencode_tokens() {
    let palette = Palette::new(true);
    assert!(palette.is_dark);
    assert_eq!(palette.canvas, color("#0c0c0c"));
    assert_eq!(palette.surface, color("#161616"));
    assert_eq!(palette.surface_hover, color("#1a1a1a"));
    assert_eq!(palette.surface_pressed, color("#242424"));
    assert_eq!(palette.ink, color("#fafafa"));
    assert_eq!(palette.muted, color("#aeaeae"));
    assert_eq!(palette.faint, color("#6a6a6a"));
    assert_eq!(palette.border, color("#2e2e2e"));
    assert_eq!(palette.border_strong, color("#4b4b4b"));
    assert_eq!(palette.border_muted, color("#242424"));
    assert_eq!(palette.accent, color("#4f8bff"));
    assert_eq!(palette.on_accent, color("#ffffff"));
    assert_eq!(palette.primary, color("#ffffff"));
    assert_eq!(palette.primary_hover, color("#dbdbdb"));
    assert_eq!(palette.primary_pressed, color("#aeaeae"));
    assert_eq!(palette.on_primary, color("#0c0c0c"));
    assert_eq!(palette.danger, color("#f17471"));
    assert_eq!(palette.danger_surface, color("#461516"));
    assert_eq!(palette.danger_border, color("#97252b"));
    assert_eq!(palette.warning_surface, color("#4b4025"));
    assert_eq!(palette.warning_border, color("#ac8833"));
    assert_eq!(palette.warning_ink, color("#f2cf76"));
    assert_eq!(palette.info_surface, color("#1a1a1a"));
    assert_eq!(palette.info_border, color("#2e2e2e"));
    assert_eq!(palette.info_ink, color("#fafafa"));
    assert_eq!(palette.success, color("#6bd586"));
    assert_eq!(palette.qr_light, color("#ffffff"));
    assert_eq!(palette.qr_dark, color("#161616"));
    assert_eq!(palette.scrim, color("#00000099"));
    assert_eq!(palette.disabled, color("#6a6a6a"));
    assert_eq!(palette.white, color("#ffffff"));
}

#[test]
fn typography_matches_sendly_scale() {
    let openmono = Family::Named("OpenMono");
    let inter_text = Family::Named("Inter Text");
    let inter = Family::Sans;
    assert_style(Palette::heading(), openmono, 28.0, 400.0, 34.0, -0.5);
    assert_style(Palette::section(), openmono, 15.0, 400.0, 20.0, 0.0);
    assert_style(Palette::body(), inter, 13.0, 400.0, 20.0, -0.04);
    assert_style(Palette::label(), inter, 13.0, 500.0, 16.0, -0.04);
    assert_style(Palette::small(), inter, 12.0, 400.0, 16.0, 0.0);
    assert_style(Palette::button(), openmono, 13.0, 500.0, 20.0, -0.04);
    assert_style(Palette::brand(), openmono, 15.0, 700.0, 20.0, 0.0);
    assert_style(Palette::mobile_brand(), openmono, 20.0, 700.0, 25.0, 0.0);
    assert_style(Palette::nav(), openmono, 13.0, 400.0, 20.0, 0.0);
    assert_style(Palette::field(), inter_text.clone(), 15.0, 440.0, 24.0, 0.0);
    assert_style(
        Palette::menu_item(),
        inter_text.clone(),
        13.0,
        440.0,
        16.0,
        -0.04,
    );
    assert_style(
        Palette::password_action(),
        inter_text,
        12.0,
        500.0,
        16.0,
        0.0,
    );
    assert_style(Palette::command(), openmono, 14.0, 400.0, 20.0, 0.0);
    assert_eq!(Palette::body_token(), rune::tok::type_::BODY);
}

#[test]
fn sendly_theme_helpers_match_design_tokens() {
    let light = Palette::new(false);
    assert_eq!(light.card_fill(), color("#ffffff"));
    assert_eq!(light.input_focus(), light.accent);
    assert_eq!(light.input_hover(), color("#f5f5f5"));
    assert_eq!(light.command_icon(), light.muted);
    assert_eq!(light.field_fill(), color("#ffffff"));
    assert_eq!(light.placeholder(), color("#808080"));
    assert_eq!(light.field_hover(), light.surface_hover);
    assert_eq!(light.secondary_fill(), color("#ffffff"));

    let dark = Palette::new(true);
    assert_eq!(dark.card_fill(), color("#131313"));
    assert_eq!(dark.input_focus(), color("#6b8fff"));
    assert_eq!(dark.input_hover(), color("#2d2d2d"));
    assert_eq!(dark.command_icon(), color("#8f8f8f"));
    assert_eq!(dark.field_fill(), color("#242424"));
    assert_eq!(dark.placeholder(), color("#808080"));
    assert_eq!(dark.field_hover(), color("#313131"));
    assert_eq!(dark.secondary_fill(), color("#111111"));
}

#[test]
fn field_shadows_match_sendly_elevation_tokens() {
    let light = Palette::new(false);
    assert_eq!(
        light.field_shadows(false),
        vec![
            shadow(0.0, 0.0, 0.5, color("#0000001f")),
            shadow(1.0, 2.0, -1.0, color("#00000014")),
            shadow(2.0, 4.0, 0.0, color("#0000000a")),
        ]
    );
    assert_eq!(
        light.field_shadows(true),
        vec![
            shadow(0.0, 0.0, 0.5, color("#0000001f")),
            shadow(4.0, 8.0, -1.0, color("#00000014")),
            shadow(8.0, 16.0, 0.0, color("#0000000a")),
        ]
    );
    let dark = Palette::new(true);
    assert_eq!(
        dark.field_shadows(false),
        vec![
            shadow(-0.5, 0.0, 0.0, color("#ffffff0f")),
            shadow(0.0, 0.0, 0.5, color("#ffffff29")),
            shadow(1.0, 2.0, 0.0, color("#0000004d")),
            shadow(2.0, 4.0, 0.0, color("#0000004d")),
        ]
    );
    assert_eq!(
        dark.field_shadows(true),
        vec![
            shadow(-0.5, 0.0, 0.0, color("#ffffff0f")),
            shadow(0.0, 0.0, 0.5, color("#ffffff29")),
            shadow(4.0, 8.0, 0.0, color("#0000004d")),
            shadow(8.0, 16.0, 0.0, color("#0000004d")),
        ]
    );
}

#[test]
fn bundled_fonts_register_openmono_bold_and_inter_text() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts");
    for name in [
        "OpenMono-Regular.ttf",
        "OpenMono-Bold.ttf",
        "InterText-Regular.ttf",
    ] {
        let bytes = std::fs::read(root.join(name)).expect("bundled font");
        assert!(bytes.len() > 20_000, "{name} subset is unexpectedly small");
    }
    assert_eq!(
        sendly_web::theme::register_fonts(),
        vec!["OpenMono", "OpenMono", "Inter Text"]
    );
    let style = Palette::heading();
    let (latin_width, latin_height) = rune::text::measure("SENDLY", &[], style, None);
    let (cyrillic_width, cyrillic_height) =
        rune::text::measure("Отправить по ссылке", &[], style, None);
    assert!(latin_width > 0.0 && latin_height > 0.0);
    assert!(cyrillic_width > 0.0 && cyrillic_height > 0.0);
}

#[test]
fn core_text_pairs_meet_wcag_aa_contrast() {
    for dark in [false, true] {
        let palette = Palette::new(dark);
        let pairs = [
            ("ink on canvas", palette.ink, palette.canvas),
            ("ink on surface", palette.ink, palette.surface),
            ("ink on card fill", palette.ink, palette.card_fill()),
            ("muted on canvas", palette.muted, palette.canvas),
            ("on_primary on primary", palette.on_primary, palette.primary),
            (
                "danger on danger_surface",
                palette.danger,
                palette.danger_surface,
            ),
            (
                "warning_ink on warning_surface",
                palette.warning_ink,
                palette.warning_surface,
            ),
            (
                "info_ink on info_surface",
                palette.info_ink,
                palette.info_surface,
            ),
        ];
        for (label, foreground, background) in pairs {
            let ratio = contrast_ratio(foreground, background);
            assert!(
                ratio >= 4.5,
                "{label} (dark={dark}) contrast {ratio:.2} is below 4.5"
            );
        }
    }
}

#[test]
fn shadows_match_opencode_elevation_tokens() {
    let light = Palette::new(false);
    assert_eq!(
        light.card_shadow(),
        Shadow {
            x: 0.0,
            y: 1.0,
            blur: 2.0,
            spread: 0.0,
            color: color("#00000014"),
            inset: false,
        }
    );
    let dark = Palette::new(true);
    assert_eq!(
        dark.card_shadow(),
        Shadow {
            x: 0.0,
            y: 1.0,
            blur: 2.0,
            spread: 0.0,
            color: color("#00000040"),
            inset: false,
        }
    );
    let popover = Shadow {
        x: 0.0,
        y: 8.0,
        blur: 24.0,
        spread: 0.0,
        color: color("#00000033"),
        inset: false,
    };
    assert_eq!(light.popover_shadow(), popover);
    assert_eq!(dark.popover_shadow(), popover);
}

#[test]
fn layout_metrics_match_sendly_scale() {
    assert_eq!(ui::CARD_RADIUS, 12.0);
    assert_eq!(ui::CONTROL_RADIUS, 4.0);
    assert_eq!(ui::ROW_RADIUS, 6.0);
    assert_eq!(ui::INPUT_RADIUS, 6.0);
    assert_eq!(ui::DIALOG_RADIUS, 12.0);
    assert_eq!(ui::STATUS_RADIUS, 6.0);
    assert_eq!(ui::BUTTON_HEIGHT, 40.0);
    assert_eq!(ui::INPUT_HEIGHT, 40.0);
    assert_eq!(ui::NAV_HEIGHT, 36.0);
    assert_eq!(ui::CONTENT_MAX_WIDTH, 560.0);
    assert_eq!(ui::NAV_HEIGHT, 36.0);
}

#[test]
fn card_and_form_compose_children_and_keys() {
    let palette = Palette::new(false);
    let card = ui::card(vec![rune::text("body")], &palette);
    assert_eq!(card.children.len(), 1);
    let form = ui::form(
        vec![rune::text("field"), rune::el().key("action").role("button")],
        &palette,
    );
    assert_eq!(form.key.as_deref(), Some("primary-form"));
    assert_eq!(form.children.len(), 2);
    assert_eq!(form.children[0].children.len(), 1);
    assert_eq!(form.children[1].key.as_deref(), Some("action"));
}
