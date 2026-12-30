use std::path::Path;

#[test]
fn bundled_font_ttf_license_is_ofl_with_derivation_note() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fonts")
        .join("LICENSE");
    let text = std::fs::read_to_string(&path).expect("frontend/fonts/LICENSE must exist");
    assert!(!text.contains("MIT License"));
    assert!(text.contains("SIL OPEN FONT LICENSE Version 1.1"));
    assert!(text.contains("Copyright (c) 2015-2026, Renzhi Li"));
    assert!(text.contains("OpenMono-Regular.ttf"));
    assert!(text.contains("derived from OpenMono 1.001"));
    assert!(text.contains("Inter Text (static subset at weight 440)"));
    assert!(text.contains("Copyright 2016 The Inter Project Authors"));
}
