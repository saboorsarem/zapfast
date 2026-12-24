//! Welcome / link-your-phone screen: QR code pairing, phone-number pair code,
//! and local demo mode entry. Uses ZapFast's own `src/qr.rs` painter.

use egui::{Color32, RichText, Sense, vec2};

use super::{AndroidAppUi, UiAction};
use crate::backend::LinkStatus;
use crate::shared::i18n::gettext;
use crate::shared::qr::Qr;
use super::theme::{self, BRAND, BRAND_DARK};

impl AndroidAppUi {
    pub(crate) fn draw_welcome(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.bg);

        let locale = self.locale();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                let (rect, _) = ui.allocate_exact_size(vec2(92.0, 92.0), Sense::hover());
                theme::paint_logo(ui, rect.center(), 45.0);
                ui.add_space(12.0);
                ui.label(RichText::new("ZapFast").size(32.0).font(theme::font_bold(32.0)).color(pal.text));
                ui.label(
                    RichText::new(gettext(locale, "WhatsApp, native and fast.").into_owned())
                        .size(15.0)
                        .color(pal.text_muted),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Android · 100% Rust · egui + whatsapp-rust")
                        .size(11.5)
                        .color(BRAND_DARK),
                );
            });

            ui.add_space(18.0);

            // Segmented selector: QR / Phone number.
            ui.horizontal(|ui| {
                let half = (ui.available_width() - 8.0) / 2.0;
                let qr_sel = self.welcome_qr_tab;
                let phone_sel = !self.welcome_qr_tab;
                if ui
                    .add(
                        egui::Button::new(RichText::new(gettext(locale, "Link with QR code").into_owned()).color(if qr_sel { Color32::WHITE } else { pal.text }))
                            .fill(if qr_sel { BRAND } else { pal.surface_alt })
                            .min_size(vec2(half, 42.0)),
                    )
                    .clicked()
                {
                    self.pending_actions.push(UiAction::SwitchWelcomeTab(true));
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(gettext(locale, "Phone number").into_owned()).color(if phone_sel { Color32::WHITE } else { pal.text }))
                            .fill(if phone_sel { BRAND } else { pal.surface_alt })
                            .min_size(vec2(half, 42.0)),
                    )
                    .clicked()
                {
                    self.pending_actions.push(UiAction::SwitchWelcomeTab(false));
                }
            });

            ui.add_space(16.0);

            if self.welcome_qr_tab {
                self.draw_qr_panel(ui);
            } else {
                self.draw_pair_code_panel(ui);
            }

            // Non-fatal status messages / reconnect controls.
            match &self.link {
                LinkStatus::Disconnected(reason) => {
                    ui.add_space(6.0);
                    ui.colored_label(pal.text_muted, format!("Disconnected: {reason}"));
                    if ui.button(gettext(locale, "Reconnect").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::Reconnect);
                    }
                }
                LinkStatus::Failed(err) => {
                    ui.add_space(6.0);
                    ui.colored_label(Color32::from_rgb(0xD9, 0x39, 0x2E), err.clone());
                    if ui.button(gettext(locale, "Retry").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::CancelPair);
                    }
                }
                _ => {}
            }

            ui.add_space(20.0);
            // Demo card.
            egui::Frame::default()
                .fill(pal.surface_alt)
                .corner_radius(egui::CornerRadius::same(16))
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.label(RichText::new("Try ZapFast without an account").font(theme::font_bold(16.0)).color(pal.text));
                    ui.add_space(4.0);
                    ui.colored_label(pal.text_muted, "Explore sample chats, reactions, replies, themes, and 16 languages in local demo mode. Nothing touches your real WhatsApp account.");
                    ui.add_space(10.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Explore demo mode").color(Color32::WHITE).size(15.5))
                                .fill(BRAND)
                                .min_size(vec2(ui.available_width(), 44.0)),
                        )
                        .clicked()
                    {
                        self.pending_actions.push(UiAction::EnterDemo);
                    }
                });

            ui.add_space(18.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Unofficial WhatsApp client, not affiliated with Meta. Linking uses WhatsApp's companion-device protocol.")
                        .size(11.5)
                        .color(pal.text_muted),
                );
            });
            ui.add_space(24.0);
        });
    }

    fn draw_qr_panel(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        let locale = self.locale();

        match &self.link {
            LinkStatus::QrReady { code, expires_at } => {
                let code_c = code.clone();
                let expires = *expires_at;
                ui.vertical_centered(|ui| {
                    if let Some(qr) = Qr::encode(&code_c) {
                        let size = (ui.available_width() - 16.0).min(280.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(size + 24.0, size + 24.0), Sense::hover());
                        ui.painter().rect_filled(rect, egui::CornerRadius::same(16), Color32::WHITE);
                        qr.paint(ui, rect, Color32::from_rgb(0x11, 0x1B, 0x21), Color32::WHITE);
                    }
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let rem = (expires - now).max(0);
                    ui.colored_label(pal.text_muted, format!("QR refreshes in {rem}s"));
                });
            }
            LinkStatus::Pairing => {
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.colored_label(pal.accent, "Finishing link with your phone…");
                });
            }
            _ => {
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.colored_label(pal.text_muted, gettext(locale, "Loading QR code…").into_owned());
                    ui.add_space(8.0);
                    if ui.button(gettext(locale, "Refresh").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::Reconnect);
                    }
                });
            }
        }

        ui.add_space(12.0);
        ui.colored_label(
            pal.text,
            "1. Open WhatsApp on your phone.\n2. Open Settings → Linked devices.\n3. Tap “Link a device” and scan the QR code.\n\nYour chats then sync directly to this device.",
        );
    }

    fn draw_pair_code_panel(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        match self.link.clone() {
            LinkStatus::PairCodeReady { code, phone, expires_at } => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let rem = (expires_at - now).max(0);
                ui.vertical_centered(|ui| {
                    egui::Frame::default()
                        .fill(pal.surface_alt)
                        .corner_radius(egui::CornerRadius::same(14))
                        .inner_margin(egui::Margin::symmetric(20, 16))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("Enter this code on your phone").color(pal.text_muted));
                                let display = format_pair_code(&code);
                                ui.label(RichText::new(display).size(32.0).font(egui::FontId::monospace(32.0)).color(BRAND).extra_letter_spacing(2.0));
                                ui.label(RichText::new(format!("Phone: +{} · valid {}s", phone, rem)).size(12.0).color(pal.text_muted));
                            });
                        });
                });
                ui.add_space(10.0);
                ui.colored_label(
                    pal.text,
                    "On your phone:\n1. WhatsApp → Settings → Linked devices\n2. Tap “Link a device”\n3. Tap “Link with phone number instead”\n4. Enter the 8-character code above.",
                );
                ui.add_space(10.0);
                if ui.button("Cancel and use QR code instead").clicked() {
                    self.pending_actions.push(UiAction::CancelPair);
                    self.pending_actions.push(UiAction::SwitchWelcomeTab(true));
                }
            }
            _ => {
                ui.colored_label(pal.text, "Link by entering your phone number (include country code, digits only). WhatsApp will show an 8-character code to type on your phone.");
                ui.add_space(10.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.phone_input)
                        .hint_text("e.g. 15551234567")
                        .desired_width(f32::INFINITY)
                        .font(egui::FontId::proportional(18.0))
                        .margin(egui::Margin::symmetric(12, 10)),
                );
                ui.add_space(8.0);
                let ready = self.phone_input.chars().filter(|c| c.is_ascii_digit()).count() >= 7;
                if ui
                    .add_enabled(
                        ready,
                        egui::Button::new(RichText::new("Get pairing code").color(Color32::WHITE).size(15.5))
                            .fill(BRAND)
                            .min_size(vec2(ui.available_width(), 44.0)),
                    )
                    .clicked()
                {
                    self.pending_actions.push(UiAction::LinkWithPhone(self.phone_input.clone()));
                }
                if !matches!(self.link, LinkStatus::Pairing | LinkStatus::Connecting) {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Tip: scanning the QR code is faster and does not require typing a phone number.").size(12.0).color(pal.text_muted));
                }
            }
        }
    }
}

pub fn format_pair_code(code: &str) -> String {
    let clean: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.len() == 8 {
        format!("{}-{}", &clean[..4], &clean[4..])
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::format_pair_code;

    #[test]
    fn pair_code_groups_8_chars() {
        assert_eq!(format_pair_code("ABCD1234"), "ABCD-1234");
    }
}
