use sendly_web::theme::Palette;
use sendly_web::ui;

fn approx(left: f32, right: f32) -> bool {
    (left - right).abs() < 0.01
}

#[test]
fn desktop_heading_scales_up_to_32px() {
    assert_eq!(Palette::heading().size, 28.0);
    let medium = Palette::desktop_heading(1000.0);
    assert!(approx(medium.size, 30.0));
    assert!(approx(medium.line_height, medium.size * 1.05));
    assert!(approx(medium.tracking, -medium.size * 0.03));
    assert_eq!(Palette::desktop_heading(1440.0).size, 32.0);
    assert_eq!(Palette::desktop_heading(2560.0).size, 32.0);
    assert_eq!(Palette::desktop_heading_size(320.0), 28.0);
}

#[test]
fn desktop_lead_and_sidebar_nav_use_site_metrics() {
    assert_eq!(Palette::lead().size, 18.0);
    assert_eq!(Palette::lead().line_height, 25.2);
    assert_eq!(Palette::sidebar_nav().size, 15.0);
    assert_eq!(Palette::sidebar_nav().line_height, 20.0);
}

#[test]
fn narrow_header_controls_match_two_line_menu_metrics() {
    assert_eq!(ui::MENU_BUTTON_SIZE, 44.0);
    assert_eq!(ui::MENU_LINE_WIDTH, 16.0);
    assert_eq!(ui::MENU_LINE_HEIGHT, 1.5);
    assert_eq!(ui::MENU_LINE_TOP, 21.5);
    assert_eq!(ui::MENU_LINE_OFFSET, 3.5);
    assert_eq!(ui::HEADER_CONTROL_RIGHT_INSET, 12.0);
    assert_eq!(ui::GITHUB_BUTTON_SIZE, 40.0);
    assert_eq!(ui::GITHUB_ICON_SIZE, 24.0);
    assert_eq!(ui::GITHUB_CORNER_ICON_SIZE, 20.0);
    assert_eq!(ui::GITHUB_CORNER_INSET, 17.5);
    assert_eq!(ui::HEADER_CONTROL_GAP, 2.0);
    assert_eq!(ui::MENU_LINE_TOP - ui::MENU_LINE_OFFSET, 18.0);
    assert_eq!(ui::MENU_LINE_TOP + ui::MENU_LINE_OFFSET, 25.0);
}

#[test]
fn notifications_pin_below_the_top_right_header() {
    assert_eq!(ui::NOTIFICATION_TOP_INSET, 64.0);
    assert_eq!(ui::NOTIFICATION_RIGHT_INSET, 16.0);
    assert_eq!(ui::NOTIFICATION_MAX_WIDTH, 360.0);
    assert_eq!(ui::NOTIFICATION_GAP, 8.0);
}

#[test]
fn responsive_helpers_keep_1728px_frame_and_numbered_nav() {
    assert_eq!(ui::PAGE_MAX_WIDTH, 1728.0);
    assert_eq!(ui::CONTENT_MAX_WIDTH, 560.0);
    assert_eq!(ui::SIDEBAR_NAV_STEP, 32.0);
    assert_eq!(ui::page_width(2200.0), 1728.0);
    assert_eq!(ui::page_width(1440.0), 1440.0);
    assert_eq!(ui::sidebar_width(2200.0), ui::sidebar_width(1728.0));
    assert_eq!(
        ui::sidebar_width(1440.0),
        24.0 + (1440.0 - 48.0 - 64.0) / 5.0
    );
    assert_eq!(ui::nav_index(1), "[1]");
    assert_eq!(ui::nav_index(4), "[4]");
    assert_eq!(ui::support_style(1440.0).size, 18.0);
    assert_eq!(ui::support_style(320.0).size, 12.0);
}
