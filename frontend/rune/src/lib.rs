pub mod app;
pub mod archive;
pub mod crypto;
pub mod locale;
pub mod model;
pub mod platform;
pub mod qr;
pub mod recovery;
pub mod theme;
pub mod ui;
pub mod validation;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start_web() {
    app::start();
}
