//! ZapFast/Android color palette, font loading, and vector icon painters.

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Stroke, Ui, Vec2, vec2};

use crate::settings::ThemeChoice;

pub const BRAND: Color32 = Color32::from_rgb(0x00, 0xA8, 0x84);
pub const BRAND_DARK: Color32 = Color32::from_rgb(0x00, 0x80, 0x69);
pub const TEAL_DEEP: Color32 = Color32::from_rgb(0x00, 0x5C, 0x4B);

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface_alt: Color32,
    pub header: Color32,
    pub header_text: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub bubble_in: Color32,
    pub bubble_out: Color32,
    pub bubble_text: Color32,
    pub bubble_out_text: Color32,
    pub wallpaper: Color32,
    pub divider: Color32,
    pub input_bg: Color32,
    pub unread_badge: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                bg: Color32::from_rgb(0x11, 0x1B, 0x21),
                surface: Color32::from_rgb(0x1F, 0x2C, 0x34),
                surface_alt: Color32::from_rgb(0x18, 0x24, 0x2B),
                header: Color32::from_rgb(0x1F, 0x2C, 0x34),
                header_text: Color32::from_rgb(0xE9, 0xED, 0xEF),
                text: Color32::from_rgb(0xE9, 0xED, 0xEF),
                text_muted: Color32::from_rgb(0x86, 0x96, 0xA0),
                accent: BRAND,
                bubble_in: Color32::from_rgb(0x1F, 0x2C, 0x34),
                bubble_out: Color32::from_rgb(0x00, 0x5C, 0x4B),
                bubble_text: Color32::from_rgb(0xE9, 0xED, 0xEF),
                bubble_out_text: Color32::from_rgb(0xE9, 0xED, 0xEF),
                wallpaper: Color32::from_rgb(0x0B, 0x14, 0x1A),
                divider: Color32::from_rgb(0x23, 0x2D, 0x34),
                input_bg: Color32::from_rgb(0x1F, 0x2C, 0x34),
                unread_badge: Color32::from_rgb(0x25, 0xD3, 0x66),
            }
        } else {
            Self {
                dark: false,
                bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface_alt: Color32::from_rgb(0xF0, 0xF2, 0xF5),
                header: Color32::from_rgb(0xF0, 0xF2, 0xF5),
                header_text: Color32::from_rgb(0x11, 0x1B, 0x21),
                text: Color32::from_rgb(0x11, 0x1B, 0x21),
                text_muted: Color32::from_rgb(0x66, 0x75, 0x80),
                accent: BRAND_DARK,
                bubble_in: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                bubble_out: Color32::from_rgb(0xD9, 0xFD, 0xD3),
                bubble_text: Color32::from_rgb(0x11, 0x1B, 0x21),
                bubble_out_text: Color32::from_rgb(0x11, 0x1B, 0x21),
                wallpaper: Color32::from_rgb(0xEF, 0xEA, 0xE2),
                divider: Color32::from_rgb(0xEC, 0xEE, 0xF0),
                input_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                unread_badge: Color32::from_rgb(0x25, 0xD3, 0x66),
            }
        }
    }

    pub fn avatar_color(tone: u8) -> Color32 {
        const TONES: [(u8, u8, u8); 6] = [
            (0x00, 0x80, 0x69),
            (0x00, 0x91, 0xFF),
            (0x7B, 0x61, 0xFF),
            (0xD3, 0x39, 0x6D),
            (0xD4, 0x8B, 0x11),
            (0x26, 0x8F, 0xA8),
        ];
        let (r, g, b) = TONES[(tone as usize) % TONES.len()];
        Color32::from_rgb(r, g, b)
    }
}

pub fn apply_theme(ctx: &egui::Context, choice: ThemeChoice, scale_percent: u32) {
    let dark = match choice {
        ThemeChoice::Dark => true,
        ThemeChoice::Light => false,
        ThemeChoice::System => ctx.system_theme().unwrap_or(egui::Theme::Dark) == egui::Theme::Dark,
    };
    if dark {
        let mut v = egui::Visuals::dark();
        v.panel_fill = Palette::new(true).bg;
        v.window_fill = Palette::new(true).surface;
        v.extreme_bg_color = Palette::new(true).input_bg;
        v.selection.bg_fill = BRAND.linear_multiply(0.35);
        ctx.set_visuals(v);
    } else {
        let mut v = egui::Visuals::light();
        v.panel_fill = Palette::new(false).bg;
        v.window_fill = Palette::new(false).surface;
        v.extreme_bg_color = Palette::new(false).input_bg;
        v.selection.bg_fill = BRAND.linear_multiply(0.22);
        ctx.set_visuals(v);
    }
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(14.0, 10.0);
        style.spacing.interact_size.y = 40.0;
        style.text_styles.insert(
            egui::TextStyle::Body,
            FontId::new(15.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(15.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            FontId::new(12.5, FontFamily::Proportional),
        );
    });
    let factor = (scale_percent as f32 / 100.0).clamp(0.5, 2.0);
    let ppp = ctx.native_pixels_per_point().unwrap_or(1.0) * factor;
    if (ctx.pixels_per_point() - ppp).abs() > 0.001 {
        ctx.set_pixels_per_point(ppp);
    }
}

/// Loads Android's system fonts for CJK fallback and real bold weight, purely
/// through Rust `std::fs::read` (no C/fontconfig code). Gracefully skips missing paths.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let mut regular_bytes: Option<Vec<u8>> = None;
    let mut bold_bytes: Option<Vec<u8>> = None;
    for p in [
        "/system/fonts/NotoSans-Regular.ttf",
        "/system/fonts/Roboto-Regular.ttf",
    ] {
        if let Ok(b) = std::fs::read(p) {
            regular_bytes = Some(b);
            break;
        }
    }
    for p in [
        "/system/fonts/NotoSans-Bold.ttf",
        "/system/fonts/Roboto-Bold.ttf",
        "/system/fonts/Roboto-Medium.ttf",
    ] {
        if let Ok(b) = std::fs::read(p) {
            bold_bytes = Some(b);
            break;
        }
    }

    let has_bold_face = bold_bytes.is_some();
    if let Some(b) = regular_bytes {
        fonts.font_data.insert("android-regular".to_owned(), FontData::from_owned(b).into());
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "android-regular".to_owned());
    }
    if let Some(b) = bold_bytes {
        fonts.font_data.insert("zap-bold".to_owned(), FontData::from_owned(b).into());
    }

    // CJK font fallback for Chinese/Japanese/Korean locales (supports .ttc via index 0).
    for (path, index) in [
        ("/system/fonts/NotoSansCJK-Regular.ttc", 0u32),
        ("/system/fonts/DroidSansFallbackFull.ttf", 0u32),
        ("/system/fonts/NotoSerifCJK-Regular.ttc", 0u32),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            if !bytes.is_empty() {
                let mut fd = FontData::from_owned(bytes);
                fd.index = index;
                fonts.font_data.insert("android-cjk".to_owned(), fd.into());
                break;
            }
        }
    }

    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        if fonts.font_data.contains_key("android-cjk") {
            list.push("android-cjk".to_owned());
        }
    }
    // Bold family: real bold face if available, else proportional fallback (egui simulates weight).
    let mut bold_family: Vec<String> = Vec::new();
    if has_bold_face {
        bold_family.push("zap-bold".to_owned());
    }
    if let Some(default_prop) = fonts.families.get(&FontFamily::Proportional) {
        for name in default_prop {
            if !name.contains("bold") && name != "zap-bold" {
                bold_family.push(name.clone());
            }
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("zap-bold".into()), bold_family);

    ctx.set_fonts(fonts);
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("zap-bold".into()))
}

/// Draws the ZapFast logo (green circle with chat-bubble mark, matching docs/assets/images/logo.svg).
pub fn paint_logo(ui: &Ui, center: Pos2, radius: f32) {
    let painter = ui.painter();
    painter.circle_filled(center, radius, Color32::from_rgb(0x00, 0x6B, 0x55));
    painter.circle_filled(center, radius * 0.88, Color32::from_rgb(0x00, 0xA8, 0x84));
    painter.circle_filled(center + vec2(0.0, -radius * 0.12), radius * 0.72, Color32::from_rgb(0x00, 0xB8, 0x92));

    // Chat bubble outline inside logo.
    let r = radius * 0.44;
    let bubble_center = center + vec2(0.0, -r * 0.08);
    let stroke = Stroke::new((radius * 0.11).max(1.5), Color32::from_rgb(0x0B, 0x1E, 0x17));
    painter.circle_stroke(bubble_center, r, stroke);
    painter.line_segment(
        [bubble_center + vec2(-r * 0.85, r * 0.55), bubble_center + vec2(-r * 1.2, r * 1.15)],
        stroke,
    );
    painter.line_segment(
        [bubble_center + vec2(-r * 1.2, r * 1.15), bubble_center + vec2(-r * 0.4, r * 0.92)],
        stroke,
    );
}

pub fn paint_avatar(ui: &Ui, rect: Rect, label: &str, tone: u8) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    ui.painter().circle_filled(c, r, Palette::avatar_color(tone));
    let initials = avatar_initials(label);
    ui.painter().text(
        c,
        egui::Align2::CENTER_CENTER,
        initials,
        font_bold(r * 0.85),
        Color32::WHITE,
    );
}

fn avatar_initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter_map(|w| w.chars().next());
    let first = words.next();
    let second = words.next();
    match (first, second) {
        (Some(a), Some(b)) if a.is_alphanumeric() && b.is_alphanumeric() => {
            format!("{}{}", a.to_uppercase(), b.to_uppercase())
        }
        _ => first
            .filter(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "•".to_owned()),
    }
}

/// Draws WhatsApp-style delivery ticks with vector lines (no glyph dependency).
pub fn paint_ticks(ui: &Ui, center: Pos2, status: crate::model::Delivery, color: Color32, read_color: Color32) {
    if status == crate::model::Delivery::Pending {
        // Small clock circle.
        ui.painter().circle_stroke(center, 5.0, Stroke::new(1.4, color));
        ui.painter().line_segment([center, center + vec2(0.0, -3.0)], Stroke::new(1.4, color));
        ui.painter().line_segment([center, center + vec2(2.5, 0.5)], Stroke::new(1.4, color));
        return;
    }
    if status == crate::model::Delivery::Failed {
        ui.painter().text(center, egui::Align2::CENTER_CENTER, "!", font_bold(13.0), Color32::from_rgb(0xEF, 0x44, 0x44));
        return;
    }
    let stroke = Stroke::new(1.7, if status == crate::model::Delivery::Read { read_color } else { color });
    let draw_check = |offset: f32| {
        ui.painter().line_segment(
            [
                center + vec2(-5.0 + offset, 0.0),
                center + vec2(-2.0 + offset, 3.5),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                center + vec2(-2.0 + offset, 3.5),
                center + vec2(4.5 + offset, -3.5),
            ],
            stroke,
        );
    };
    if status == crate::model::Delivery::Sent {
        draw_check(0.0);
    } else {
        draw_check(-2.0);
        draw_check(3.0);
    }
}

/// Draws a paper-plane send icon.
pub fn paint_send_icon(ui: &Ui, center: Pos2, color: Color32) {
    let pts = vec![
        center + vec2(-8.0, -7.0),
        center + vec2(10.0, 0.0),
        center + vec2(-8.0, 7.0),
        center + vec2(-4.5, 0.0),
        center + vec2(-8.0, -7.0),
    ];
    ui.painter().add(egui::Shape::closed_line(pts, Stroke::new(2.0, color)));
}

pub fn format_message_time(ts: i64) -> String {
    format_timestamp_local(ts, false)
}

pub fn format_chat_time(ts: i64, locale: crate::shared::i18n::Locale) -> String {
    use crate::shared::i18n::gettext;
    if ts <= 0 {
        return String::new();
    }
    let now = now_ts();
    let day_now = now.div_euclid(86_400);
    let day_ts = ts.div_euclid(86_400);
    if day_now == day_ts {
        format_timestamp_local(ts, false)
    } else if day_now - day_ts == 1 {
        gettext(locale, "Yesterday").into_owned()
    } else {
        let days_ago = day_now - day_ts;
        if days_ago < 7 {
            // Weekday name fallback: date string is locale-neutral & clear.
            format_day_month(ts)
        } else {
            format_day_month(ts)
        }
    }
}

fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn format_timestamp_local(ts: i64, with_date: bool) -> String {
    // Convert Unix seconds to local civil time via pure-Rust jiff (device timezone on Android).
    let dt = jiff::Timestamp::from_second(ts).ok().map(|t| t.to_zoned_datetime(local_tz()));
    match dt {
        Some(z) => {
            let h = z.hour();
            let m = z.minute();
            if with_date {
                format!("{:04}-{:02}-{:02} {:02}:{:02}", z.year(), z.month(), z.day(), h, m)
            } else {
                format!("{:02}:{:02}", h, m)
            }
        }
        None => "--:--".to_owned(),
    }
}

fn format_day_month(ts: i64) -> String {
    let dt = jiff::Timestamp::from_second(ts).ok().map(|t| t.to_zoned_datetime(local_tz()));
    match dt {
        Some(z) => format!("{:02}/{:02}/{:02}", z.day(), z.month(), z.year() % 100),
        None => String::new(),
    }
}

/// Formats full local civil timestamp for message tooltips (with AM/PM-free 24h).
pub fn format_full_time(ts: i64) -> String {
    format_timestamp_local(ts, true)
}

pub fn size_label(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64)
    } else if bytes >= 1 << 10 {
        format!("{:.0} KB", bytes as f64 / (1u64 << 10) as f64)
    } else {
        format!("{bytes} B")
    }
}

pub fn divider_line(ui: &mut Ui, color: Color32) {
    let rect = ui.available_rect_before_wrap();
    let y = ui.cursor().top();
    ui.painter().line_segment(
        [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
        Stroke::new(1.0, color),
    );
}

fn local_tz() -> jiff::tz::TimeZone {
    #[cfg(target_os = "android")]
    {
        if let Some(name) = crate::settings::android_tz() {
            if let Ok(tz) = jiff::tz::TimeZone::get(&name) {
                return tz;
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        return jiff::tz::TimeZone::system();
    }
    jiff::tz::TimeZone::UTC
}
