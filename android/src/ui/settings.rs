//! Settings screen: profile, theme, 16 ZapFast locales, app lock, proxy,
//! font size, demo toggle, logout/unlink, and account-safety disclosures.

use egui::{Color32, RichText, Sense, vec2};

use super::theme::{self, BRAND};
use super::{AndroidAppUi, UiAction};
use crate::backend::format_jid_user;
use crate::settings::ThemeChoice;
use crate::shared::i18n::Locale;

impl AndroidAppUi {
    pub(crate) fn draw_settings_screen(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        let loc = self.locale();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(8.0);

            // Profile card.
            card(ui, pal.surface, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(58.0, 58.0), Sense::hover());
                    theme::paint_avatar(ui, rect, &self.me_push_name, 0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(if self.is_demo() { "ZapFast Demo" } else { &self.me_push_name }).size(18.0).font(theme::font_bold(18.0)).color(pal.text));
                        let sub = if self.is_demo() {
                            "Local demo account (no WhatsApp link)".to_owned()
                        } else if let Some(jid) = &self.me_jid {
                            format!("{} · {}", format_jid_user(jid), if self.link.is_connected() { self.tr("Connected") } else { self.tr("Offline / linking") })
                        } else {
                            self.tr("Not linked to WhatsApp yet").into_owned()
                        };
                        ui.label(RichText::new(sub).size(13.0).color(pal.text_muted));
                    });
                });
                if !self.is_demo() && !self.link.is_connected() {
                    ui.add_space(8.0);
                    if ui.button(self.tr("Reconnect to WhatsApp").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::Reconnect);
                    }
                }
            });

            // Demo banner if active.
            if self.is_demo() {
                card(ui, Color32::from_rgb(0x00, 0x6B, 0x55), |ui| {
                    ui.label(RichText::new("Demo mode is active").size(16.0).font(theme::font_bold(16.0)).color(Color32::WHITE));
                    ui.label(RichText::new("Messages you send here are simulated locally. Your real WhatsApp session and archive are kept separate.").size(12.5).color(Color32::from_rgb(0xD8, 0xFF, 0xF5)));
                    ui.add_space(6.0);
                    if ui.add(egui::Button::new(RichText::new("Exit demo mode").color(Color32::WHITE)).fill(BRAND).min_size(vec2(ui.available_width(), 40.0))).clicked() {
                        self.pending_actions.push(UiAction::ExitDemo);
                    }
                });
            }

            // Appearance section.
            section_header(ui, &self.tr("Appearance").into_owned(), pal.text_muted);
            card(ui, pal.surface, |ui| {
                ui.label(RichText::new(self.tr("Theme").into_owned()).color(pal.text));
                ui.horizontal(|ui| {
                    for (choice, label) in [(ThemeChoice::System, "System"), (ThemeChoice::Light, "Light"), (ThemeChoice::Dark, "Dark")] {
                        let sel = self.settings.theme == choice;
                        if ui
                            .add(
                                egui::Button::new(RichText::new(label).color(if sel { Color32::WHITE } else { pal.text }))
                                    .fill(if sel { BRAND } else { pal.surface_alt })
                                    .min_size(vec2(92.0, 38.0)),
                            )
                            .clicked()
                        {
                            self.pending_actions.push(UiAction::SetTheme(choice));
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new("Font size").color(pal.text));
                ui.horizontal(|ui| {
                    for pct in [90u32, 100, 115, 130] {
                        let sel = self.settings.font_scale_percent == pct;
                        if ui
                            .add(
                                egui::Button::new(format!("{pct}%")).fill(if sel { BRAND } else { pal.surface_alt })
                                    .min_size(vec2(72.0, 36.0)),
                            )
                            .clicked()
                        {
                            self.pending_actions.push(UiAction::SetFontScale(pct));
                        }
                    }
                });
                ui.colored_label(pal.text_muted, RichText::new("Note: theme accent is fixed per mode; larger text applies to composer and list sizes.").size(11.0));
            });

            // Language section — all 16 ZapFast locales with live switching.
            section_header(ui, &self.tr("Language").into_owned(), pal.text_muted);
            card(ui, pal.surface, |ui| {
                for locale in Locale::ALL {
                    let selected = locale == loc;
                    let marker = if selected { "●" } else { "○" };
                    let label = format!("{marker}  {}", locale.label());
                    if ui
                        .add(
                            egui::Button::new(RichText::new(label).color(if selected { pal.accent } else { pal.text }))
                                .frame(false)
                                .min_size(vec2(ui.available_width(), 36.0)),
                        )
                        .clicked()
                    {
                        self.pending_actions.push(UiAction::SetLocale(locale));
                    }
                }
            });

            // App Lock section.
            section_header(ui, &self.tr("App lock").into_owned(), pal.text_muted);
            card(ui, pal.surface, |ui| {
                if self.settings.lock_hash.is_some() {
                    ui.colored_label(pal.text, "App lock is enabled. ZapFast will require your PIN on launch.");
                    ui.add_space(6.0);
                    if ui.button("Turn off app lock").clicked() {
                        self.pending_actions.push(UiAction::ClearPin);
                    }
                } else {
                    self.show_set_pin = true;
                    ui.colored_label(pal.text, "Protect ZapFast with a 4–16 digit PIN (salted PBKDF2-SHA256).");
                    ui.add_space(6.0);
                    ui.add(egui::TextEdit::singleline(&mut self.pin_input).password(true).hint_text("New PIN").desired_width(f32::INFINITY));
                    ui.add_space(4.0);
                    ui.add(egui::TextEdit::singleline(&mut self.pin_confirm).password(true).hint_text("Confirm PIN").desired_width(f32::INFINITY));
                    ui.add_space(6.0);
                    if ui.add(egui::Button::new(RichText::new("Enable PIN lock").color(Color32::WHITE)).fill(BRAND).min_size(vec2(ui.available_width(), 40.0))).clicked() {
                        if self.pin_input == self.pin_confirm {
                            self.pending_actions.push(UiAction::SetPin(self.pin_input.clone()));
                        } else {
                            self.show_toast("PIN and confirmation do not match".into());
                        }
                    }
                }
            });

            // Proxy section (uses ZapFast's proxy.rs for WhatsApp WebSocket and HTTP).
            section_header(ui, &self.tr("Proxy settings").into_owned(), pal.text_muted);
            card(ui, pal.surface, |ui| {
                ui.colored_label(pal.text, "Route WhatsApp connection through SOCKS5 or HTTP CONNECT proxy.");
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.proxy_input)
                        .hint_text("socks5://127.0.0.1:9050 or http://host:port")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(egui::Button::new(RichText::new(self.tr("Save").into_owned()).color(Color32::WHITE)).fill(BRAND).min_size(vec2(110.0, 38.0))).clicked() {
                        self.pending_actions.push(UiAction::SaveProxy(self.proxy_input.trim().to_owned()));
                    }
                    if ui.button("Clear proxy").clicked() {
                        self.pending_actions.push(UiAction::SaveProxy(String::new()));
                    }
                });
                ui.add_space(6.0);
                if ui.button("Fill local Tor SOCKS5 preset (127.0.0.1:9050)").clicked() {
                    self.proxy_input = "socks5://127.0.0.1:9050".into();
                }
            });

            // Demo & Storage section.
            section_header(ui, &self.tr("Data and storage").into_owned(), pal.text_muted);
            card(ui, pal.surface, |ui| {
                ui.colored_label(pal.text, format!("Data folder: {}", self.data_dir.display()));
                let msg_count: usize = self.active_store().data.messages.values().map(|v| v.len()).sum();
                ui.colored_label(pal.text_muted, format!("{} chats · {} messages in current view", self.active_store().data.chats.len(), msg_count));
                ui.add_space(8.0);
                if !self.is_demo() {
                    if ui.add(egui::Button::new("Explore demo mode").min_size(vec2(ui.available_width(), 40.0))).clicked() {
                        self.pending_actions.push(UiAction::EnterDemo);
                    }
                }
            });

            // Logout.
            if !self.is_demo() {
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new(self.tr("Log out / unlink this device").into_owned()).color(Color32::from_rgb(0xE0, 0x3B, 0x2E)))
                            .min_size(vec2(ui.available_width(), 44.0)),
                    )
                    .clicked()
                {
                    self.pending_actions.push(UiAction::LogoutRequest);
                }
            }

            // About & account safety.
            section_header(ui, &self.tr("About ZapFast").into_owned(), pal.text_muted);
            card(ui, pal.surface, |ui| {
                ui.label(RichText::new(format!("ZapFast for Android {}", env!("CARGO_PKG_VERSION"))).font(theme::font_bold(15.0)).color(pal.text));
                ui.colored_label(pal.text_muted, "Pure Rust application (egui + whatsapp-rust). NativeActivity host from Android OS; zero Java/Kotlin/DEX bytecode in this APK.");
                ui.add_space(6.0);
                ui.colored_label(
                    Color32::from_rgb(0xD0, 0x88, 0x20),
                    "Account safety: ZapFast is an unofficial client and is not affiliated with WhatsApp or Meta. Using an unofficial client may be against WhatsApp's terms of service and could get an account suspended. Use it at your own risk.",
                );
                ui.add_space(6.0);
                ui.colored_label(pal.text_muted, "License: MIT · Original project: crmne/zapfast · Android port fork: saboorsarem/zapfast");
            });

            ui.add_space(24.0);
        });
    }
}

fn card(ui: &mut egui::Ui, fill: Color32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::default()
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(14))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(8.0);
}

fn section_header(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(RichText::new(text).size(13.0).color(color).font(theme::font_bold(13.0)));
    });
}
