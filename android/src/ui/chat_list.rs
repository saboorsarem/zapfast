//! Main mobile shell: chat list with search and filters, Archived tab,
//! bottom navigation bar, and New Chat screen.

use egui::{Color32, Layout, RichText, Sense, Stroke, vec2};

use super::theme::{self, Palette};
use super::{AndroidAppUi, MainTab, Screen, UiAction};

use crate::store::ChatFilter;

impl AndroidAppUi {
    pub(crate) fn draw_main(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.bg);

        let bottom_h = 60.0;
        let header_h = 60.0;
        let body_rect = egui::Rect::from_min_max(
            egui::pos2(full.left(), full.top() + header_h),
            egui::pos2(full.right(), full.bottom() - bottom_h),
        );
        let header_rect = egui::Rect::from_min_max(full.min, egui::pos2(full.right(), full.top() + header_h));
        let bottom_rect = egui::Rect::from_min_max(
            egui::pos2(full.left(), full.bottom() - bottom_h),
            full.max,
        );

        // Header.
        let mut header_ui = ui.new_child(egui::UiBuilder::new().max_rect(header_rect.shrink2(vec2(14.0, 0.0))).layout(Layout::left_to_right(egui::Align::Center)));
        header_ui.painter().rect_filled(header_rect, 0.0, pal.header);
        if self.main_tab == MainTab::Chats {
            header_ui.label(RichText::new("ZapFast").size(23.0).font(theme::font_bold(23.0)).color(if pal.dark { Color32::WHITE } else { theme::BRAND_DARK }));
            if self.is_demo() {
                header_ui.label(
                    RichText::new("DEMO")
                        .size(11.0)
                        .color(Color32::WHITE)
                        .background_color(theme::BRAND),
                );
            }
        } else {
            header_ui.label(RichText::new(if self.main_tab == MainTab::Archived { self.tr("Archived") } else { self.tr("Settings") }).size(21.0).font(theme::font_bold(21.0)).color(pal.header_text));
        }

        // Right-side header buttons.
        header_ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if self.main_tab == MainTab::Chats {
                if ui.add(egui::Button::new(RichText::new("＋").size(22.0).color(pal.header_text)).frame(false).min_size(vec2(42.0, 42.0))).on_hover_text("New chat").clicked() {
                    self.pending_actions.push(UiAction::OpenScreen(Screen::NewChat));
                }
                let s_col = if self.show_search { pal.accent } else { pal.header_text };
                if ui.add(egui::Button::new(RichText::new("🔍").size(16.0).color(s_col)).frame(false).min_size(vec2(42.0, 42.0))).on_hover_text("Search").clicked() {
                    self.show_search = !self.show_search;
                    if !self.show_search {
                        self.search.clear();
                    }
                }
            }
            if self.is_demo() {
                if ui.add(egui::Button::new(RichText::new("Exit demo").size(13.0).color(pal.accent)).frame(false).min_size(vec2(68.0, 38.0))).clicked() {
                    self.pending_actions.push(UiAction::ExitDemo);
                }
            } else {
                // Compact connection dot indicator in header.
                let connected = self.link.is_connected();
                let dot_color = if connected { Color32::from_rgb(0x25, 0xD3, 0x66) } else { Color32::from_rgb(0xF5, 0xA6, 0x23) };
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, dot_color);
            }
        });

        // Body.
        let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
        match self.main_tab {
            MainTab::Chats => self.draw_chats_list_body(&mut body_ui),
            MainTab::Archived => self.draw_archived_body(&mut body_ui),
            MainTab::Settings => self.draw_settings_screen(&mut body_ui),
        }

        // Bottom navigation bar.
        ui.painter().rect_filled(bottom_rect, 0.0, pal.surface);
        ui.painter().line_segment(
            [bottom_rect.left_top(), bottom_rect.right_top()],
            Stroke::new(1.0, pal.divider),
        );
        let mut nav_ui = ui.new_child(egui::UiBuilder::new().max_rect(bottom_rect).layout(Layout::left_to_right(egui::Align::Center)));
        let third = bottom_rect.width() / 3.0;
        let unread_total = self.active_store().total_unread();
        let archived_count = self
            .active_store()
            .data
            .chats
            .values()
            .filter(|c| c.archived)
            .count();

        let items = [
            (MainTab::Chats, self.tr("Chats").into_owned(), unread_total as usize),
            (MainTab::Archived, self.tr("Archived").into_owned(), archived_count),
            (MainTab::Settings, self.tr("Settings").into_owned(), 0),
        ];
        for (tab, label, badge) in items {
            let selected = self.main_tab == tab;
            let col = if selected { pal.accent } else { pal.text_muted };
            let (rect, resp) = nav_ui.allocate_exact_size(vec2(third, bottom_h), Sense::click());
            let painter = nav_ui.painter();
            // Top indicator bar when selected.
            if selected {
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(rect.center().x - 22.0, rect.top()),
                        egui::pos2(rect.center().x + 22.0, rect.top() + 3.0),
                    ),
                    2.0,
                    col,
                );
            }
            let label_pos = egui::pos2(rect.center().x, rect.center().y + 8.0);
            painter.text(label_pos, egui::Align2::CENTER_CENTER, label, theme::font_bold(14.0), col);
            // Simple icon glyph line above label.
            painter.circle_stroke(egui::pos2(rect.center().x, rect.top() + 20.0), 7.0, Stroke::new(1.8, col));
            if badge > 0 {
                let bc = egui::pos2(rect.center().x + 22.0, rect.top() + 16.0);
                painter.circle_filled(bc, 10.0, theme::BRAND);
                painter.text(bc, egui::Align2::CENTER_CENTER, badge.min(99).to_string(), theme::font_bold(11.0), Color32::WHITE);
            }
            if resp.clicked() {
                self.pending_actions.push(UiAction::SwitchTab(tab));
            }
        }
    }

    fn draw_chats_list_body(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        ui.set_width(ui.max_rect().width());

        // Search input row.
        if self.show_search || !self.search.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let search_hint = self.tr("Search chats and contacts").into_owned();
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(search_hint)
                        .desired_width(ui.available_width() - 70.0)
                        .margin(egui::Margin::symmetric(12, 8)),
                );
                if ui.button("×").clicked() {
                    self.search.clear();
                    self.show_search = false;
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new(format!("🔍  {}", self.tr("Search"))).color(pal.text_muted).size(14.0))
                            .fill(pal.surface_alt)
                            .corner_radius(egui::CornerRadius::same(22))
                            .min_size(vec2(ui.available_width() - 12.0, 40.0)),
                    )
                    .clicked()
                {
                    self.show_search = true;
                }
            });
        }

        // Filter chips.
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let chips = [
                (ChatFilter::All, "All"),
                (ChatFilter::Unread, "Unread"),
                (ChatFilter::Groups, "Groups"),
                (ChatFilter::Starred, "Starred"),
            ];
            for (f, label) in chips {
                let selected = self.filter == f;
                let label_str = match f {
                    ChatFilter::All => self.tr("All").into_owned(),
                    ChatFilter::Unread => self.tr("Unread").into_owned(),
                    ChatFilter::Groups => self.tr("Groups").into_owned(),
                    ChatFilter::Starred => self.tr("Starred").into_owned(),
                    ChatFilter::Archived => label.to_owned(),
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(label_str).size(13.0).color(if selected { Color32::WHITE } else { pal.text }))
                            .fill(if selected { theme::BRAND } else { pal.surface_alt })
                            .corner_radius(egui::CornerRadius::same(18)),
                    )
                    .clicked()
                {
                    self.pending_actions.push(UiAction::SetFilter(f));
                }
            }
        });
        ui.add_space(4.0);

        let store = self.active_store();
        let chats = store.filtered_chats(self.filter, &self.search);
        let archived_rows = if self.filter == ChatFilter::All && self.search.is_empty() {
            store.data.chats.values().filter(|c| c.archived).count()
        } else {
            0
        };

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if archived_rows > 0 {
                self.draw_archived_shortcut(ui, archived_rows);
            }
            if chats.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    let msg = if self.filter == ChatFilter::Unread {
                        self.tr("No unread chats").into_owned()
                    } else if self.search.is_empty() {
                        self.tr("Your chats will appear here once your phone syncs.").into_owned()
                    } else {
                        self.tr("No chats match your search.").into_owned()
                    };
                    ui.colored_label(pal.text_muted, msg);
                });
            }
            for chat in chats {
                self.draw_chat_row(ui, &chat.id, &pal);
            }
        });
    }

    fn draw_archived_shortcut(&mut self, ui: &mut egui::Ui, count: usize) {
        let pal = self.palette();
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        ui.painter().rect_filled(rect, 0.0, pal.bg);
        ui.painter().text(
            egui::pos2(rect.left() + 24.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            format!("📥   {} ({})", self.tr("Archived"), count),
            egui::FontId::proportional(14.5),
            pal.accent,
        );
        if resp.clicked() {
            self.pending_actions.push(UiAction::SwitchTab(MainTab::Archived));
        }
    }

    fn draw_archived_body(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        let saved_filter = self.filter;
        self.filter = ChatFilter::Archived;
        let chats = self.active_store().filtered_chats(ChatFilter::Archived, "");
        self.filter = saved_filter;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if chats.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.colored_label(pal.text_muted, self.tr("No archived chats").into_owned());
                });
            }
            for c in chats {
                self.draw_chat_row(ui, &c.id, &pal);
            }
        });
    }

    pub(crate) fn draw_chat_row(&mut self, ui: &mut egui::Ui, chat_id: &str, pal: &Palette) {
        let Some(chat) = self.active_store().data.chats.get(chat_id).cloned() else {
            return;
        };
        let w = ui.available_width();
        let h = 74.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());

        let bg = if resp.hovered() { pal.surface_alt } else { pal.bg };
        ui.painter().rect_filled(rect, 0.0, bg);

        // Avatar.
        let av_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 38.0, rect.center().y),
            vec2(52.0, 52.0),
        );
        theme::paint_avatar(ui, av_rect, &chat.name, chat.avatar_tone);

        // Right action (menu) button zone: last 44 px.
        let menu_rect = egui::Rect::from_min_max(
            egui::pos2(rect.right() - 42.0, rect.top()),
            rect.max,
        );
        let menu_resp = ui.interact(menu_rect, ui.id().with(("chat-menu", &chat.id)), Sense::click());

        // Text area.
        let text_left = rect.left() + 76.0;
        let text_right = rect.right() - 48.0;

        // Name + time.
        ui.painter().text(
            egui::pos2(text_left, rect.top() + 24.0),
            egui::Align2::LEFT_CENTER,
            &chat.name,
            theme::font_bold(16.0),
            pal.text,
        );
        let time_str = theme::format_chat_time(chat.last_timestamp, self.locale());
        let time_col = if chat.unread > 0 && !chat.muted { pal.accent } else { pal.text_muted };
        ui.painter().text(
            egui::pos2(text_right - 4.0, rect.top() + 24.0),
            egui::Align2::RIGHT_CENTER,
            time_str,
            egui::FontId::proportional(12.0),
            time_col,
        );

        // Preview + ticks + badges.
        let preview_x = if chat.last_from_me {
            theme::paint_ticks(ui, egui::pos2(text_left + 10.0, rect.top() + 49.0), chat.last_status, pal.text_muted, Color32::from_rgb(0x53, 0xBD, 0xEC));
            text_left + 24.0
        } else {
            text_left
        };
        let summary: String = chat.last_summary.chars().take(64).collect();
        let avail_summary_w = (text_right - preview_x - if chat.unread > 0 { 34.0 } else { 0.0 }).max(40.0);
        let truncated = truncate_to_width(ui, &summary, 13.5, avail_summary_w);
        ui.painter().text(
            egui::pos2(preview_x, rect.top() + 49.0),
            egui::Align2::LEFT_CENTER,
            truncated,
            egui::FontId::proportional(13.5),
            pal.text_muted,
        );

        if chat.unread > 0 && !chat.muted {
            let c = egui::pos2(text_right - 14.0, rect.top() + 50.0);
            ui.painter().circle_filled(c, 11.0, pal.unread_badge);
            ui.painter().text(c, egui::Align2::CENTER_CENTER, chat.unread.min(99).to_string(), theme::font_bold(11.5), Color32::WHITE);
        }

        // Pin / mute tiny indicators.
        let mut tags = String::new();
        if chat.pinned {
            tags.push_str("📌 ");
        }
        if chat.muted {
            tags.push_str("🔇");
        }
        if !tags.is_empty() {
            ui.painter().text(
                egui::pos2(text_right - 2.0, rect.top() + 68.0),
                egui::Align2::RIGHT_CENTER,
                tags,
                egui::FontId::proportional(11.0),
                pal.text_muted,
            );
        }

        // Menu "⋮" indicator.
        ui.painter().text(menu_rect.center(), egui::Align2::CENTER_CENTER, "⋮", theme::font_bold(18.0), pal.text_muted);

        // Divider line.
        ui.painter().line_segment(
            [egui::pos2(text_left, rect.bottom()), egui::pos2(rect.right(), rect.bottom())],
            Stroke::new(1.0, pal.divider),
        );

        if menu_resp.clicked() {
            self.pending_actions.push(UiAction::OpenChatMenu(chat.id.clone()));
        } else if resp.clicked() && !menu_resp.clicked() {
            self.pending_actions.push(UiAction::OpenChat(chat.id.clone()));
        }
        if resp.secondary_clicked() {
            self.pending_actions.push(UiAction::OpenChatMenu(chat.id.clone()));
        }
    }

    pub(crate) fn draw_new_chat(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.bg);

        // Header with back button.
        let header_h = 58.0;
        let header_rect = egui::Rect::from_min_max(full.min, egui::pos2(full.right(), full.top() + header_h));
        ui.painter().rect_filled(header_rect, 0.0, pal.header);
        let back_hit = egui::Rect::from_min_size(egui::pos2(full.left() + 8.0, full.top() + 6.0), vec2(46.0, 46.0));
        let back_click = ui.interact(back_hit, ui.id().with("newchat-back"), Sense::click());
        ui.painter().text(back_hit.center(), egui::Align2::CENTER_CENTER, "←", egui::FontId::proportional(24.0), pal.header_text);
        ui.painter().text(
            egui::pos2(back_hit.right() + 8.0, header_rect.center().y),
            egui::Align2::LEFT_CENTER,
            self.tr("New chat").into_owned(),
            theme::font_bold(20.0),
            pal.header_text,
        );
        if back_click.clicked() {
            self.pending_actions.push(UiAction::Back);
        }

        let body = egui::Rect::from_min_max(egui::pos2(full.left(), header_rect.bottom()), full.max);
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink2(vec2(16.0, 12.0))));
        bui.colored_label(pal.text, "Start a chat by phone number (with country code, e.g. 15551234567):");
        bui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_chat_phone)
                    .hint_text("Country code + phone number")
                    .desired_width(ui.available_width() - 100.0)
                    .margin(egui::Margin::symmetric(10, 8)),
            );
            if ui.add(egui::Button::new("Start").fill(theme::BRAND).min_size(vec2(86.0, 40.0))).clicked() {
                self.pending_actions.push(UiAction::StartChatByPhone(self.new_chat_phone.clone()));
            }
        });
        bui.add_space(14.0);
        bui.separator();
        bui.colored_label(pal.text_muted, "Existing chats and contacts");
        let chats = self.active_store().filtered_chats(ChatFilter::All, "");
        egui::ScrollArea::vertical().max_height(body.height() - 180.0).show(&mut bui, |ui| {
            for c in chats.iter().take(80) {
                let row = ui.add(egui::Button::new(format!("{}   ·   {}", c.name, if c.is_group { "Group" } else { "Chat" })).min_size(vec2(ui.available_width(), 44.0)));
                if row.clicked() {
                    self.pending_actions.push(UiAction::OpenChat(c.id.clone()));
                }
            }
        });
    }

    pub(crate) fn draw_chat_info(&mut self, ui: &mut egui::Ui, chat_id: &str) {
        let pal = self.palette();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.bg);

        let back_hit = egui::Rect::from_min_size(egui::pos2(full.left() + 8.0, full.top() + 6.0), vec2(46.0, 46.0));
        let back_click = ui.interact(back_hit, ui.id().with("info-back"), Sense::click());
        ui.painter().rect_filled(
            egui::Rect::from_min_max(full.min, egui::pos2(full.right(), full.top() + 58.0)),
            0.0,
            pal.header,
        );
        ui.painter().text(back_hit.center(), egui::Align2::CENTER_CENTER, "←", egui::FontId::proportional(24.0), pal.header_text);
        ui.painter().text(egui::pos2(back_hit.right() + 8.0, full.top() + 29.0), egui::Align2::LEFT_CENTER, self.tr("Chat info").into_owned(), theme::font_bold(20.0), pal.header_text);
        if back_click.clicked() {
            self.pending_actions.push(UiAction::Back);
        }

        let Some(chat) = self.active_store().data.chats.get(chat_id).cloned() else { return; };
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(egui::pos2(full.left(), full.top() + 66.0), full.max).shrink2(vec2(16.0, 10.0))));
        bui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
            theme::paint_avatar(ui, rect, &chat.name, chat.avatar_tone);
            ui.add_space(10.0);
            ui.label(RichText::new(&chat.name).size(22.0).font(theme::font_bold(22.0)).color(pal.text));
            ui.label(RichText::new(&chat.id).size(13.0).color(pal.text_muted));
        });
        bui.add_space(16.0);
        bui.horizontal_wrapped(|ui| {
            if ui.button(if chat.pinned { self.tr("Unpin") } else { self.tr("Pin") }).clicked() {
                self.pending_actions.push(UiAction::ChatPinToggle(chat.id.clone()));
            }
            if ui.button(if chat.muted { self.tr("Unmute") } else { self.tr("Mute") }).clicked() {
                self.pending_actions.push(UiAction::ChatMuteToggle(chat.id.clone()));
            }
            if ui.button(if chat.archived { self.tr("Unarchive") } else { self.tr("Archive") }).clicked() {
                self.pending_actions.push(UiAction::ChatArchiveToggle(chat.id.clone()));
            }
        });
        bui.add_space(8.0);
        bui.horizontal_wrapped(|ui| {
            if ui.button(self.tr("Clear messages").into_owned()).clicked() {
                self.pending_actions.push(UiAction::ChatClear(chat.id.clone()));
            }
            if ui.button(RichText::new(self.tr("Delete chat").into_owned()).color(Color32::from_rgb(0xE0, 0x3B, 0x2E))).clicked() {
                self.pending_actions.push(UiAction::ChatDelete(chat.id.clone()));
            }
        });
        bui.add_space(14.0);
        bui.separator();
        bui.colored_label(pal.text_muted, format!("{} message(s) stored locally on this device", self.active_store().messages(chat_id).len()));
    }
}

pub(crate) fn truncate_to_width(ui: &egui::Ui, text: &str, size: f32, max_w: f32) -> String {
    if text.is_empty() {
        return String::new();
    }
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(size), Color32::WHITE);
    if galley.size().x <= max_w {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let cand = format!("{out}{ch}…");
        let g = ui.painter().layout_no_wrap(cand, egui::FontId::proportional(size), Color32::WHITE);
        if g.size().x > max_w {
            out.push('…');
            return out;
        }
        out.push(ch);
    }
    out
}
