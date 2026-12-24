//! ZapFast for Android — 100% Rust native WhatsApp client.
//!
//! Entry point for `android.app.NativeActivity` (provided by the Android OS, so
//! the APK contains zero Java/Kotlin bytecode and zero `classes.dex`). All UI is
//! rendered by Rust `egui` + `glow` on OpenGL ES, and all WhatsApp protocol work
//! runs on a Tokio runtime thread using `whatsapp-rust` (the exact revision
//! pinned by ZapFast).

pub mod backend;
pub mod demo;
pub mod model;
pub mod parse;
pub mod settings;
#[path = "../../src/i18n.rs"]
pub mod i18n;
#[path = "../../src/qr.rs"]
pub mod qr;
#[path = "../../src/transport.rs"]
pub mod transport;
#[path = "../../src/proxy.rs"]
pub mod proxy;
#[path = "../../src/safety.rs"]
pub mod safety;
#[path = "../../src/geo.rs"]
pub mod geo;
pub mod shared;
pub mod store;
pub mod ui;
pub mod worker;

pub fn init_logging() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        #[cfg(target_os = "android")]
        {
            android_logger::init_once(
                android_logger::Config::default()
                    .with_max_level(log::LevelFilter::Info)
                    .with_tag("ZapFast"),
            );
        }
        #[cfg(not(target_os = "android"))]
        {
            // Keep host test output quiet by default.
        }
        crate::proxy::https_ready();
    });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    init_logging();
    log::info!("ZapFast Android starting native activity");

    let data_dir = app
        .internal_data_path()
        .unwrap_or_else(|| std::env::temp_dir().join("zapfast"));

    let native_options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("ZapFast")
            .with_inner_size([420.0, 860.0])
            .with_min_inner_size([320.0, 480.0])
            .with_resizable(true),
        ..Default::default()
    };

    let result = eframe::run_native(
        "ZapFast",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(crate::ui::AndroidAppUi::new(cc, data_dir.clone())))
        }),
    );
    if let Err(err) = result {
        log::error!("ZapFast Android eframe exited with error: {err}");
    }
}
