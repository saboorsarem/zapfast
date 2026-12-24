//! Touch-first conversation view: bubbles, quotes, media, reactions, ticks,
//! reply/edit composer, sample photos, and file-path attachments.

use egui::{Color32, Layout, RichText, Sense, Stroke, TextFormat, text::LayoutJob, vec2};

use super::chat_list::truncate_to_width;
use super::theme::{self, Palette};
use super::{AndroidAppUi, UiAction};
use crate::demo::DEMO_PHOTOS;
use crate::model::{Content, Message};
use crate::parse::{parse_styled_spans, SpanStyle};

impl AndroidAppUi {
    pub(crate) fn draw_conversation(&mut self, ui: &mut egui::Ui, chat_id: &str) {
        let pal = self.palette();
        let full = ui.max_rect();

        // If chat was deleted or never existed locally, still show an empty chat scaffold.
        let chat = self.active_store().data.chats.get(chat_id).cloned();
        let chat_name = chat.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| chat_id.to_owned());
        let is_group = chat.as_ref().map(|c| c.is_group).unwrap_or(false);

        // Bottom area height (composer + optional reply/edit/attachment bars).
        let mut bottom_h = 62.0;
        if self.reply_target.is_some() || self.edit_target.is_some() {
            bottom_h += 52.0;
        }
        if self.attach_menu_open {
            bottom_h += 218.0;
        }
        let header_h = 60.0;
        let body_rect = egui::Rect::from_min_max(
            egui::pos2(full.left(), full.top() + header_h),
            egui::pos2(full.right(), full.bottom() - bottom_h),
        );
        let header_rect = egui::Rect::from_min_max(full.min, egui::pos2(full.right(), full.top() + header_h));
        let bottom_rect = egui::Rect::from_min_max(egui::pos2(full.left(), full.bottom() - bottom_h), full.max);

        // ---------------- Header ----------------
        ui.painter().rect_filled(header_rect, 0.0, pal.header);
        let back_rect = egui::Rect::from_min_size(egui::pos2(header_rect.left() + 6.0, header_rect.top() + 7.0), vec2(44.0, 44.0));
        let back_resp = ui.interact(back_rect, ui.id().with("conv-back"), Sense::click());
        ui.painter().text(back_rect.center(), egui::Align2::CENTER_CENTER, "←", egui::FontId::proportional(25.0), pal.header_text);

        let av_center = egui::pos2(back_rect.right() + 22.0, header_rect.center().y);
        let av_rect = egui::Rect::from_center_size(av_center, vec2(40.0, 40.0));
        theme::paint_avatar(ui, av_rect, &chat_name, chat.as_ref().map(|c| c.avatar_tone).unwrap_or(0));

        // Info click area over avatar + name.
        let info_rect = egui::Rect::from_min_max(
            egui::pos2(av_rect.right() + 8.0, header_rect.top()),
            egui::pos2(header_rect.right() - 60.0, header_rect.bottom()),
        );
        let info_resp = ui.interact(info_rect, ui.id().with("conv-info"), Sense::click());
        ui.painter().text(
            egui::pos2(info_rect.left(), info_rect.top() + 21.0),
            egui::Align2::LEFT_CENTER,
            truncate_to_width(ui, &chat_name, 17.5, info_rect.width()),
            theme::font_bold(17.5),
            pal.header_text,
        );
        let subtitle = self.subtitle_for_chat(chat_id, is_group, &pal);
        ui.painter().text(
            egui::pos2(info_rect.left(), info_rect.top() + 43.0),
            egui::Align2::LEFT_CENTER,
            truncate_to_width(ui, &subtitle.0, 12.5, info_rect.width()),
            egui::FontId::proportional(12.5),
            subtitle.1,
        );

        // Info button on far right.
        let info_btn_rect = egui::Rect::from_min_max(egui::pos2(header_rect.right() - 52.0, header_rect.top() + 8.0), egui::pos2(header_rect.right() - 6.0, header_rect.bottom() - 8.0));
        let info_btn = ui.interact(info_btn_rect, ui.id().with("conv-info-btn"), Sense::click());
        ui.painter().circle_stroke(info_btn_rect.center(), 11.0, Stroke::new(1.8, pal.accent));
        ui.painter().text(info_btn_rect.center() + vec2(0.0, -0.5), egui::Align2::CENTER_CENTER, "i", theme::font_bold(14.0), pal.accent);

        if back_resp.clicked() {
            self.pending_actions.push(UiAction::Back);
        }
        if info_resp.clicked() || info_btn.clicked() {
            self.pending_actions.push(UiAction::OpenChatInfo);
        }

        // ---------------- Messages body (wallpaper + bubbles) ----------------
        ui.painter().rect_filled(body_rect, 0.0, pal.wallpaper);
        paint_wallpaper_pattern(ui, body_rect, &pal);

        // Top-to-bottom bar inside bottom_rect with reply/edit strip and composer/attachment panel.
        ui.painter().rect_filled(bottom_rect, 0.0, pal.bg);
        self.draw_bottom_area(ui, bottom_rect, chat_id);

        // Messages ScrollArea inside body_rect (clipped to body_rect so bubbles never draw under header).
        let mut scroll_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(body_rect.shrink2(vec2(0.0, 8.0)))
                .layout(Layout::top_down(egui::Align::Min)),
        );
        scroll_ui.set_clip_rect(body_rect);
        let msgs: Vec<Message> = self.active_store().messages(chat_id).to_vec();
        let typing_info = self.typing.get(chat_id).cloned();

        egui::ScrollArea::vertical()
            .id_salt(("conv-scroll", chat_id))
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(&mut scroll_ui, |ui| {
                ui.set_width(body_rect.width());
                ui.add_space(8.0);
                let mut last_day = i64::MIN;
                for m in &msgs {
                    let day = m.timestamp.div_euclid(86_400);
                    if day != last_day {
                        last_day = day;
                        draw_date_pill(ui, m.timestamp, self.locale(), &pal);
                    }
                    self.draw_bubble(ui, chat_id, m, is_group, body_rect.width(), &pal);
                }
                if let Some((sender, typing, recording, _)) = typing_info {
                    if typing || recording {
                        ui.add_space(4.0);
                        let (r, _) = ui.allocate_exact_size(vec2(180.0, 32.0), Sense::hover());
                        ui.painter().rect_filled(r, egui::CornerRadius::same(16), pal.bubble_in);
                        ui.painter().text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            if recording { "Recording voice…" } else { "typing…" },
                            egui::FontId::proportional(13.0),
                            pal.text_muted,
                        );
                    }
                }
                ui.add_space(10.0);
            });

        // Mark read receipts if new messages arrived while chat open (throttled via worker command).
        if msgs.iter().any(|m| !m.from_me) && self.link.is_connected() && !self.is_demo() {
            // UI clears unread locally; backend only sends receipts when unread existed.
            if self.active_store().data.chats.get(chat_id).map(|c| c.unread).unwrap_or(0) > 0 {
                self.backend.send(crate::backend::Command::MarkRead { chat: chat_id.to_owned() });
            }
        }
    }

    fn subtitle_for_chat(&self, chat_id: &str, is_group: bool, pal: &Palette) -> (String, Color32) {
        if let Some((sender, typing, recording, at)) = self.typing.get(chat_id) {
            if at.elapsed().as_secs() < 12 && (*typing || *recording) {
                let who = if is_group {
                    format!("{sender} is ")
                } else {
                    String::new()
                };
                let what = if *recording { "recording audio…" } else { "typing…" };
                return (format!("{who}{what}"), pal.accent);
            }
        }
        if !is_group {
            if let Some((online, last_seen)) = self.presence.get(chat_id) {
                if *online {
                    return (self.tr("online").into_owned(), pal.accent);
                }
                if let Some(ts) = last_seen {
                    return (format!("last seen {}", theme::format_chat_time(*ts, self.locale())), pal.text_muted);
                }
            }
        }
        let chat = self.active_store().data.chats.get(chat_id);
        if is_group {
            (self.tr("Group chat").into_owned(), pal.text_muted)
        } else {
            (crate::backend::format_jid_user(chat_id), pal.text_muted)
        }
    }

    fn draw_bottom_area(&mut self, ui: &mut egui::Ui, rect: egui::Rect, chat_id: &str) {
        let pal = self.palette();
        ui.painter().line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, pal.divider));
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::top_down(egui::Align::Min)));

        // Reply / edit preview strip.
        if let Some((msg_id, _)) = self.edit_target.clone() {
            bui.horizontal(|ui| {
                ui.colored_label(pal.accent, format!("{}…", self.tr("Edit message").chars().take(14).collect::<String>()));
                ui.label(RichText::new(format!("Editing {msg_id}")).size(12.0).color(pal.text_muted));
                if ui.button("×").clicked() {
                    self.edit_target = None;
                    self.composer.clear();
                }
            });
        } else if let Some(q) = self.reply_target.clone() {
            egui::Frame::default()
                .fill(pal.surface_alt)
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(&mut bui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.colored_label(pal.accent, q.sender_name.clone().unwrap_or_else(|| crate::backend::format_jid_user(&q.sender)));
                            let s: String = q.summary.chars().take(80).collect();
                            ui.colored_label(pal.text_muted, s);
                        });
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("×").clicked() {
                                self.reply_target = None;
                            }
                        });
                    });
                });
        }

        // Composer row.
        bui.horizontal(|ui| {
            // Attachment "+" button.
            if ui
                .add(
                    egui::Button::new(RichText::new(if self.attach_menu_open { "×" } else { "＋" }).size(22.0).color(pal.accent))
                        .frame(false)
                        .min_size(vec2(42.0, 42.0)),
                )
                .clicked()
            {
                self.pending_actions.push(UiAction::ToggleAttachMenu);
            }

            // Text input box.
            let avail_for_send = ui.available_width() - 56.0;
            let msg_hint = self.tr("Message").into_owned();
            let edit = egui::TextEdit::multiline(&mut self.composer)
                .hint_text(msg_hint)
                .desired_width(avail_for_send)
                .desired_rows(1)
                .margin(egui::Margin::symmetric(12, 9));
            let resp = ui.add(edit);
            let _ = resp.changed();
            // Enter to send (Shift+Enter newline) when desktop keyboard is attached; mobile IME uses Send button.
            if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift && i.modifiers.ctrl) {
                self.pending_actions.push(UiAction::SendComposer);
            }

            // Send button (circular green with vector paper-plane icon).
            let (send_rect, send_resp) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::click());
            let center = send_rect.center();
            ui.painter().circle_filled(center, 21.0, theme::BRAND);
            theme::paint_send_icon(ui, center, Color32::WHITE);
            if send_resp.clicked() {
                self.pending_actions.push(UiAction::SendComposer);
            }
        });

        // Attachment menu panel.
        if self.attach_menu_open {
            ui.add_space(6.0);
            egui::Frame::default()
                .fill(pal.surface_alt)
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(&mut bui, |ui| {
                    ui.colored_label(pal.text, "Send a photo — pick a bundled photo or enter a file path on this device:");
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for (asset, _) in DEMO_PHOTOS.iter().take(4) {
                            let key = format!("demo:{asset}");
                            if let Some(tex) = self.ensure_media_texture(&key) {
                                let img = egui::Image::new(egui::load::SizedTexture::new(tex.id(), vec2(64.0, 64.0))).corner_radius(egui::CornerRadius::same(6));
                                let btn = ui.add(egui::Button::image(img));
                                if btn.clicked() {
                                    self.pending_actions.push(UiAction::SendSamplePhoto {
                                        chat: chat_id.to_owned(),
                                        asset: (*asset).to_owned(),
                                        caption: self.attach_caption.clone(),
                                    });
                                }
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.attach_caption)
                            .hint_text("Optional caption")
                            .desired_width(ui.available_width()),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.attach_path)
                                .hint_text("/storage/emulated/0/DCIM/photo.jpg")
                                .desired_width(ui.available_width() - 120.0),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let enabled = !self.attach_path.trim().is_empty();
                        if ui.add_enabled(enabled, egui::Button::new("Send photo from path")).clicked() {
                            self.pending_actions.push(UiAction::SendImageFromPath {
                                chat: chat_id.to_owned(),
                                path: self.attach_path.trim().to_owned(),
                                caption: self.attach_caption.clone(),
                            });
                        }
                        if ui.add_enabled(enabled, egui::Button::new("Send as document")).clicked() {
                            self.pending_actions.push(UiAction::SendDocumentFromPath {
                                chat: chat_id.to_owned(),
                                path: self.attach_path.trim().to_owned(),
                                caption: self.attach_caption.clone(),
                            });
                        }
                    });
                });
        }
    }

    fn draw_bubble(&mut self, ui: &mut egui::Ui, chat_id: &str, m: &Message, is_group: bool, avail_w: f32, pal: &Palette) {
        let row_h_pad = 4.0;
        let max_bubble_w = avail_w * 0.80;
        let side_margin = 10.0;
        let inner_pad_x = 11.0;

        let is_revoked = matches!(m.content, Content::Revoked);
        let text_color = if m.from_me { pal.bubble_out_text } else { pal.bubble_text };
        let bubble_color = if is_revoked {
            pal.surface_alt
        } else if m.from_me {
            pal.bubble_out
        } else {
            pal.bubble_in
        };

        // Text body (for text or media caption or descriptive label for non-media types).
        let body_text: Option<String> = match &m.content {
            Content::Text { text } => Some(text.clone()),
            Content::Image(info) | Content::Video(info) | Content::Document(info) => info.caption.clone().filter(|c| !c.is_empty()),
            Content::Revoked => Some(format!("🚫 {}", m.content.summary())),
            Content::Audio(info) => {
                let secs = info.seconds.unwrap_or(0);
                let kind = if info.is_voice { "Voice message" } else { "Audio" };
                Some(format!("🎵 {kind} ({:02}:{:02})", secs / 60, secs % 60))
            }
            Content::Sticker(_) => Some("Sticker".to_owned()),
            Content::Location { latitude, longitude, name, address } => {
                let mut s = format!("📍 {}", name.clone().unwrap_or_else(|| "Location".into()));
                if let Some(a) = address {
                    s.push_str(&format!("\n{a}"));
                }
                s.push_str(&format!("\n{latitude:.4}, {longitude:.4}"));
                Some(s)
            }
            Content::Poll { question, options } => {
                let mut s = format!("📊 {question}");
                for o in options.iter().take(4) {
                    s.push_str(&format!("\n• {o}"));
                }
                Some(s)
            }
            Content::Contact { name, .. } => Some(format!("👤 {name}")),
            Content::Call { missed, video, .. } => Some(if *video {
                if *missed { "📹 Missed video call".into() } else { "📹 Video call".into() }
            } else if *missed {
                "📞 Missed voice call".into()
            } else {
                "📞 Voice call".into()
            }),
            Content::System(s) => Some(s.clone()),
            Content::Unsupported(kind) => Some(format!("[{kind}]")),
        };

        // Lay out styled body text into a galley to measure exact height.
        let max_text_w = max_bubble_w - inner_pad_x * 2.0;
        let body_galley = body_text.as_ref().and_then(|t| {
            if t.is_empty() {
                None
            } else {
                Some(build_styled_galley(ui, t, 15.5, text_color, max_text_w))
            }
        });
        let body_w = body_galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
        let body_h = body_galley.as_ref().map(|g| g.size().y).unwrap_or(0.0);

        // Document row height / media image size.
        let mut doc_line = None;
        let mut doc_h = 0.0;
        if let Content::Document(info) = &m.content {
            let name = info.file_name.clone().unwrap_or_else(|| "Document".into());
            let line = format!("📄 {}  ({})", name, info.file_length.map(theme::size_label).unwrap_or_default());
            let g = ui.painter().layout(line, egui::FontId::proportional(14.5), text_color, max_text_w);
            doc_h = g.size().y;
            doc_line = Some(g);
        }

        // Image dimensions.
        let mut img_size: Option<egui::Vec2> = None;
        if let Content::Image(info) = &m.content {
            let w = (max_bubble_w - 10.0).min(250.0).max(150.0);
            let h = match (info.width, info.height) {
                (Some(iw), Some(ih)) if iw > 0 && ih > 0 => {
                    let ratio = (iw as f32 / ih as f32).clamp(0.55, 1.9);
                    (w / ratio).clamp(110.0, 290.0)
                }
                _ => 180.0,
            };
            img_size = Some(vec2(w, h));
        }

        // Quote galley measurement.
        let quote_galley = m.quoted.as_ref().map(|q| {
            let qtext = format!("{}: {}", q.sender_name.clone().unwrap_or_else(|| crate::backend::format_jid_user(&q.sender)), q.text);
            ui.painter().layout(qtext, egui::FontId::proportional(12.5), pal.text_muted, max_text_w - 10.0)
        });
        let quote_w = quote_galley.as_ref().map(|g| g.size().x + 12.0).unwrap_or(0.0);
        let quote_h = quote_galley.as_ref().map(|g| g.size().y + 12.0).unwrap_or(0.0);

        let sender_galley = if is_group && !m.from_me && !is_revoked {
            let name = m.sender_name.clone().unwrap_or_else(|| crate::backend::format_jid_user(&m.sender));
            Some(ui.painter().layout(name, theme::font_bold(13.0), pal.accent, max_text_w))
        } else {
            None
        };

        // Compute bubble inner content width.
        let mut content_w = body_w.max(quote_w).max(110.0);
        if let Some(g) = &doc_line {
            content_w = content_w.max(g.size().x);
        }
        if let Some(sz) = img_size {
            content_w = content_w.max(sz.x);
        }
        if let Some(g) = &sender_galley {
            content_w = content_w.max(g.size().x);
        }
        content_w = content_w.min(max_text_w);

        // Download / open button reserve for media not yet downloaded.
        let needs_download_row = match &m.content {
            Content::Image(info) => info.local_path.is_none() && info.demo_asset.is_none(),
            Content::Audio(info) | Content::Video(info) | Content::Document(info) | Content::Sticker(info) => {
                info.local_path.is_none() && info.demo_asset.is_none()
            }
            _ => false,
        };
        let dl_row_h = if needs_download_row { 32.0 } else { 0.0 };

        let sender_h = sender_galley.as_ref().map(|g| g.size().y + 3.0).unwrap_or(0.0);
        let img_h_total = img_size.map(|s| s.y + 6.0).unwrap_or(0.0);
        let doc_h_total = if doc_h > 0.0 { doc_h + 4.0 } else { 0.0 };
        let text_h_total = if body_h > 0.0 { body_h + 3.0 } else { 0.0 };
        let meta_h = 23.0;
        let reaction_h = if m.reactions.is_empty() { 0.0 } else { 26.0 };
        let bottom_stack_h = meta_h + reaction_h + dl_row_h;
        let bubble_h = (sender_h + quote_h + img_h_total + doc_h_total + text_h_total + bottom_stack_h + 12.0).max(52.0);
        let bubble_w = (content_w + inner_pad_x * 2.0).min(max_bubble_w);

        // Position bubble rect left or right.
        let (row_rect, row_resp) = ui.allocate_exact_size(vec2(avail_w, bubble_h + row_h_pad * 2.0), Sense::click());
        let bubble_x = if m.from_me {
            row_rect.right() - side_margin - bubble_w
        } else {
            row_rect.left() + side_margin
        };
        let bubble_rect = egui::Rect::from_min_size(
            egui::pos2(bubble_x, row_rect.top() + row_h_pad),
            vec2(bubble_w, bubble_h),
        );

        // Bubble background with soft shadow for light mode.
        if !pal.dark {
            ui.painter().rect_filled(bubble_rect.translate(vec2(0.0, 1.2)), egui::CornerRadius::same(12), Color32::from_black_alpha(14));
        }
        ui.painter().rect_filled(bubble_rect, egui::CornerRadius::same(12), bubble_color);

        // Inner child UI for content widgets.
        let inner_rect = bubble_rect.shrink2(vec2(inner_pad_x, 6.0));
        let mut iui = ui.new_child(egui::UiBuilder::new().max_rect(inner_rect).layout(Layout::top_down(egui::Align::Min)));
        iui.set_clip_rect(bubble_rect);

        if let Some(g) = &sender_galley {
            iui.painter().galley(iui.cursor().min, g.clone(), pal.accent);
            let _ = iui.allocate_exact_size(vec2(g.size().x, g.size().y + 3.0), Sense::hover());
        }

        if let Some(qg) = &quote_galley {
            let (qr_rect, _qr_resp) = iui.allocate_exact_size(vec2(content_w.min(qg.size().x + 14.0), quote_h), Sense::click());
            iui.painter().rect_filled(qr_rect, egui::CornerRadius::same(6), Color32::from_black_alpha(if pal.dark { 38 } else { 14 }));
            iui.painter().rect_filled(
                egui::Rect::from_min_max(qr_rect.min, egui::pos2(qr_rect.left() + 3.0, qr_rect.bottom())),
                0.0,
                pal.accent,
            );
            iui.painter().galley(qr_rect.left_top() + vec2(9.0, 6.0), qg.clone(), pal.text_muted);

        }

        // Image content: texture or placeholder box.
        if let Content::Image(info) = &m.content {
            if let Some(sz) = img_size {
                let (img_rect, img_resp) = iui.allocate_exact_size(sz, Sense::click());
                let tex_key = if let Some(demo) = &info.demo_asset {
                    if let Some(path) = demo.strip_prefix("file:") {
                        let _ = path;
                        None
                    } else {
                        Some(format!("demo:{demo}"))
                    }
                } else if let Some(local) = &info.local_path {
                    Some(format!("path:{local}"))
                } else {
                    None
                };

                let tex = tex_key.as_ref().and_then(|k| self.ensure_media_texture(k));
                if let Some(tex) = tex {
                    let uv_img = egui::Image::new(egui::load::SizedTexture::new(tex.id(), sz)).corner_radius(egui::CornerRadius::same(8));
                    iui.put(img_rect, uv_img);
                } else {
                    iui.painter().rect_filled(img_rect, egui::CornerRadius::same(8), pal.surface_alt);
                    iui.painter().text(img_rect.center(), egui::Align2::CENTER_CENTER, "🖼 Photo", egui::FontId::proportional(14.0), pal.text_muted);
                }
                if img_resp.clicked() {
                    // Clicking a photo with download ref opens download/full view action.
                    if info.download.is_some() && info.demo_asset.is_none() {
                        self.pending_actions.push(UiAction::DownloadMedia { chat: chat_id.to_owned(), msg_id: m.id.clone() });
                    } else {
                        self.pending_actions.push(UiAction::SelectMessage(chat_id.to_owned(), m.id.clone()));
                    }
                }
            }
        }

        if let Some(g) = &doc_line {
            iui.painter().galley(iui.cursor().min, g.clone(), text_color);
            let _ = iui.allocate_exact_size(vec2(g.size().x, doc_h_total), Sense::hover());
        }

        if let Some(g) = &body_galley {
            iui.painter().galley(iui.cursor().min, g.clone(), text_color);
            let _ = iui.allocate_exact_size(vec2(g.size().x, g.size().y + 3.0), Sense::hover());
        }

        // Reactions pills row (drawn inline above meta row if any).
        if !m.reactions.is_empty() {
            let pills = m.reactions_sorted();
            let pill_y = bubble_rect.bottom() - bottom_stack_h + meta_h + 1.0;
            let mut px = bubble_rect.left() + inner_pad_x;
            for (emoji, count, mine) in pills.iter().take(5) {
                let label = format!("{emoji} {count}");
                let bg = if *mine { pal.accent.linear_multiply(0.25) } else { pal.surface_alt };
                let w = 42.0_f32.max(label.len() as f32 * 7.0);
                let r = egui::Rect::from_min_size(egui::pos2(px, pill_y), vec2(w, 20.0));
                if r.right() < bubble_rect.right() - 4.0 {
                    ui.painter().rect_filled(r, egui::CornerRadius::same(10), bg);
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(11.0), text_color);
                    px += w + 4.0;
                }
            }
        }

        // Metadata row (time + edited + ticks) at bottom-right.
        let meta_y = bubble_rect.bottom() - 13.0;
        let time_str = theme::format_message_time(m.timestamp);
        let meta_x_right = bubble_rect.right() - inner_pad_x;
        if m.from_me {
            theme::paint_ticks(ui, egui::pos2(meta_x_right - 8.0, meta_y), m.status, pal.text_muted, Color32::from_rgb(0x53, 0xBD, 0xEC));
            ui.painter().text(
                egui::pos2(meta_x_right - 20.0, meta_y),
                egui::Align2::RIGHT_CENTER,
                time_str,
                egui::FontId::proportional(11.0),
                pal.text_muted,
            );
        } else {
            ui.painter().text(
                egui::pos2(meta_x_right, meta_y),
                egui::Align2::RIGHT_CENTER,
                time_str,
                egui::FontId::proportional(11.0),
                pal.text_muted,
            );
        }
        if m.edited {
            ui.painter().text(
                egui::pos2(meta_x_right - if m.from_me { 62.0 } else { 44.0 }, meta_y),
                egui::Align2::RIGHT_CENTER,
                self.tr("edited").into_owned(),
                egui::FontId::proportional(10.5),
                pal.text_muted,
            );
        }

        // Download action link inside bubble (above meta row).
        if needs_download_row {
            let dl_rect = egui::Rect::from_min_size(
                egui::pos2(bubble_rect.left() + inner_pad_x, bubble_rect.bottom() - bottom_stack_h),
                vec2((bubble_w - inner_pad_x * 2.0).min(180.0), 26.0),
            );
            let loading = self.loading_media.contains(&m.id);
            let btn_label = if loading { "Downloading…" } else { "⬇ Download attachment" };
            let r = ui.put(dl_rect, egui::Button::new(RichText::new(btn_label).size(12.0).color(pal.accent)).fill(pal.surface_alt));
            if r.clicked() && !loading {
                self.pending_actions.push(UiAction::DownloadMedia { chat: chat_id.to_owned(), msg_id: m.id.clone() });
            }
        }

        // Bubble interaction: click toggles action sheet; secondary click also opens action sheet.
        if row_resp.clicked() {
            self.pending_actions.push(UiAction::SelectMessage(chat_id.to_owned(), m.id.clone()));
        }
        if row_resp.secondary_clicked() {
            self.pending_actions.push(UiAction::SelectMessage(chat_id.to_owned(), m.id.clone()));
        }
    }
}

fn build_styled_galley(ui: &egui::Ui, text: &str, size: f32, color: Color32, wrap_width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.break_on_newline = true;
    for span in parse_styled_spans(text) {
        let SpanStyle { bold, italic, strikethrough, monospace, link } = span.style;
        let font_id = if monospace {
            egui::FontId::monospace(size - 1.0)
        } else if bold {
            theme::font_bold(size)
        } else {
            egui::FontId::proportional(size)
        };
        let fmt = TextFormat {
            font_id,
            color: if link { Color32::from_rgb(0x2E, 0x8B, 0xFF) } else { color },
            italics: italic,
            strikethrough: if strikethrough { Stroke::new(1.0, color) } else { Stroke::NONE },
            underline: if link { Stroke::new(1.0, Color32::from_rgb(0x2E, 0x8B, 0xFF)) } else { Stroke::NONE },
            ..Default::default()
        };
        job.append(&span.text, 0.0, fmt);
    }
    ui.painter().layout_job(job)
}

fn draw_date_pill(ui: &mut egui::Ui, ts: i64, locale: crate::shared::i18n::Locale, pal: &Palette) {
    let label = theme::format_chat_time(ts, locale);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let center = rect.center();
    let w = (label.chars().count() as f32 * 8.0 + 26.0).max(80.0);
    let pill = egui::Rect::from_center_size(center, vec2(w, 26.0));
    ui.painter().rect_filled(pill, egui::CornerRadius::same(12), pal.surface);
    ui.painter().text(center, egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(12.0), pal.text_muted);
}

fn paint_wallpaper_pattern(ui: &egui::Ui, rect: egui::Rect, pal: &Palette) {
    let col = if pal.dark { Color32::from_white_alpha(6) } else { Color32::from_black_alpha(8) };
    let step = 56.0;
    let mut y = rect.top() + 18.0;
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.left() + if row % 2 == 0 { 16.0 } else { 44.0 };
        while x < rect.right() {
            let p = egui::pos2(x, y);
            ui.painter().circle_stroke(p, 6.0, Stroke::new(1.2, col));
            ui.painter().line_segment([p + vec2(-10.0, 8.0), p + vec2(10.0, 8.0)], Stroke::new(1.2, col));
            x += step;
        }
        y += step;
        row += 1;
    }
}
