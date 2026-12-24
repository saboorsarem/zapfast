//! Tokio worker: owns the `whatsapp-rust` bot, session store, local archive,
//! and translates protocol events into UI events.

use std::path::PathBuf;
#[cfg(target_os = "android")]
use std::sync::Arc;

use tokio::sync::mpsc;

use crate::backend::{Command, Event};
#[cfg(target_os = "android")]
use crate::settings::AppSettings;
#[cfg(target_os = "android")]
use crate::store::ArchiveStore;

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub async fn run(
    data_dir: PathBuf,
    cmd_rx: mpsc::UnboundedReceiver<Command>,
    event_tx: std::sync::mpsc::Sender<Event>,
    egui_ctx: egui::Context,
) {
    #[cfg(target_os = "android")]
    {
        imp::run(data_dir, cmd_rx, event_tx, egui_ctx).await;
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (data_dir, egui_ctx);
        run_host_idle(cmd_rx, event_tx).await;
    }
}

#[cfg(not(target_os = "android"))]
async fn run_host_idle(
    mut cmd_rx: mpsc::UnboundedReceiver<Command>,
    event_tx: std::sync::mpsc::Sender<Event>,
) {
    // Host builds run unit tests only; the real device backend is Android.
    let _ = event_tx.send(Event::Link(crate::backend::LinkStatus::Unlinked));
    while let Some(cmd) = cmd_rx.recv().await {
        if matches!(cmd, Command::Shutdown) {
            break;
        }
    }
}

#[cfg(target_os = "android")]
mod imp {
    use super::*;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use anyhow::Context as _;
    use whatsapp_rust::bot::{Bot, BotHandle};
    use whatsapp_rust::download::{DownloadLimits, MediaType};
    use whatsapp_rust::features::PresencePolicy;
    use whatsapp_rust::http::UreqHttpClient;
    use whatsapp_rust::media::{
        DocumentOptions, ImageOptions, document_message, image_message,
    };
    use whatsapp_rust::pair_code::PairCodeOptions;
    use whatsapp_rust::prelude::MessageBuilderExt as _;
    use whatsapp_rust::store::SqliteStore;
    use whatsapp_rust::types::events as wa_events;
    use whatsapp_rust::types::presence::{ChatActivity, PresenceStatus};
    use whatsapp_rust::upload::UploadOptions;
    use whatsapp_rust::wacore::history_sync::{HistorySyncStream, MAX_DECOMPRESSED};
    use whatsapp_rust::wacore::proto_helpers::MessageExt;
    use whatsapp_rust::wacore::store::DevicePropsOverride;
    use whatsapp_rust::waproto::whatsapp as wa;
    use whatsapp_rust::{EditOptions, Jid, MessageRef, RevokeType};

    use crate::backend::LinkStatus;
    use crate::model::{
        ChatId, Content, Delivery, MediaInfo, Message, ReplyTarget, is_group_jid,
    };
    use crate::parse::{self, Classified, MediaKind};
    use crate::shared::{proxy, transport};
    use crate::store::{ArchiveStore, default_chat_name};

    fn device_app_version() -> wa::device_props::AppVersion {
        let mut parts = env!("CARGO_PKG_VERSION")
            .split('.')
            .map(|p| p.parse::<u32>().ok());
        let mut proto = wa::device_props::AppVersion::default();
        proto.primary = parts.next().flatten();
        proto.secondary = parts.next().flatten();
        proto.tertiary = parts.next().flatten();
        proto
    }

    struct UiEvents {
        tx: mpsc::UnboundedSender<(u64, Arc<wa_events::Event>)>,
        generation: u64,
    }

    impl wa_events::EventHandler for UiEvents {
        fn handle_event(&self, event: Arc<wa_events::Event>) {
            let _ = self.tx.send((self.generation, event));
        }
    }

    struct Worker {
        data_dir: PathBuf,
        store: ArchiveStore,
        settings: AppSettings,
        settings_path: PathBuf,
        client: Option<Arc<whatsapp_rust::client::Client>>,
        bot_handle: Option<BotHandle>,
        link: LinkStatus,
        generation: u64,
        pair_phone: Option<String>,
        foreground: bool,
        wa_tx: mpsc::UnboundedSender<(u64, Arc<wa_events::Event>)>,
        event_tx: std::sync::mpsc::Sender<Event>,
        egui_ctx: egui::Context,
        raw_messages: HashMap<(ChatId, String), wa::Message>,
        typing_deadlines: HashMap<(ChatId, String), Instant>,
        last_flush: Instant,
        open_chat: Option<ChatId>,
    }

    pub async fn run(
        data_dir: PathBuf,
        mut cmd_rx: mpsc::UnboundedReceiver<Command>,
        event_tx: std::sync::mpsc::Sender<Event>,
        egui_ctx: egui::Context,
    ) {
        std::fs::create_dir_all(&data_dir).ok();
        std::fs::create_dir_all(data_dir.join("media")).ok();

        let settings_path = data_dir.join("settings.json");
        let settings = AppSettings::load(&settings_path);
        proxy::configure(&settings.proxy);

        let (wa_tx, mut wa_rx) = mpsc::unbounded_channel::<(u64, Arc<wa_events::Event>)>();
        let store = ArchiveStore::open(&data_dir);

        let mut worker = Worker {
            data_dir: data_dir.clone(),
            store,
            settings,
            settings_path,
            client: None,
            bot_handle: None,
            link: LinkStatus::Starting,
            generation: 0,
            pair_phone: None,
            foreground: true,
            wa_tx,
            event_tx,
            egui_ctx,
            raw_messages: HashMap::new(),
            typing_deadlines: HashMap::new(),
            last_flush: Instant::now(),
            open_chat: None,
        };

        worker.emit(Event::Link(LinkStatus::Starting));
        worker.start_bot(None).await;

        let mut tick = tokio::time::interval(Duration::from_millis(400));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                maybe_cmd = cmd_rx.recv() => {
                    match maybe_cmd {
                        Some(cmd) => {
                            if matches!(cmd, Command::Shutdown) {
                                worker.flush_all();
                                worker.stop_bot();
                                break;
                            }
                            worker.handle_command(cmd).await;
                        }
                        None => {
                            worker.flush_all();
                            worker.stop_bot();
                            break;
                        }
                    }
                }
                maybe_ev = wa_rx.recv() => {
                    if let Some((bot_gen, ev)) = maybe_ev {
                        if bot_gen == worker.generation {
                            worker.handle_wa_event(ev.as_ref()).await;
                        }
                    }
                }
                _ = tick.tick() => {
                    // Debounce archive persistence (~1.2s max latency).
                    if worker.last_flush.elapsed() >= Duration::from_millis(1200) {
                        if let Err(e) = worker.store.flush() {
                            log::warn!("archive flush failed: {e}");
                        }
                        worker.last_flush = Instant::now();
                    }
                    // Expire stale "typing..." indicators after 10s.
                    let now = Instant::now();
                    let expired: Vec<(ChatId, String)> = worker
                        .typing_deadlines
                        .iter()
                        .filter(|(_, deadline)| **deadline <= now)
                        .map(|(k, _)| k.clone())
                        .collect();
                    for (chat, sender) in expired {
                        worker.typing_deadlines.remove(&(chat.clone(), sender.clone()));
                        worker.emit(Event::Typing { chat, sender, typing: false, recording: false });
                    }
                }
            }
        }
    }

    impl Worker {
        fn emit(&self, ev: Event) {
            let _ = self.event_tx.send(ev);
            self.egui_ctx.request_repaint();
        }

        fn set_link(&mut self, status: LinkStatus) {
            self.link = status.clone();
            self.emit(Event::Link(status));
        }

        fn reload_settings_from_disk(&mut self) {
            self.settings = AppSettings::load(&self.settings_path);
        }

        fn flush_all(&mut self) {
            if let Err(e) = self.store.flush() {
                log::warn!("archive flush on shutdown failed: {e}");
            }
            let _ = self.settings.save(&self.settings_path);
        }

        fn stop_bot(&mut self) {
            if let Some(handle) = self.bot_handle.take() {
                handle.abort();
            }
            self.client = None;
        }

        async fn start_bot(&mut self, pair_phone: Option<String>) {
            self.stop_bot();
            self.generation = self.generation.wrapping_add(1);
            let generation = self.generation;
            self.pair_phone = pair_phone.clone();

            self.settings = AppSettings::load(&self.settings_path);
            proxy::configure(&self.settings.proxy);

            let session_path = self.data_dir.join("session.db");
            if let Some(parent) = session_path.parent() {
                std::fs::create_dir_all(parent).ok();
            }
            let store = match SqliteStore::open(&session_path.to_string_lossy()).await {
                Ok(s) => s,
                Err(e) => {
                    self.set_link(LinkStatus::Failed(format!(
                        "Could not open session database: {e}"
                    )));
                    return;
                }
            };

            let builder = Bot::builder()
                .with_backend(store)
                .with_presence_policy(PresencePolicy::Manual)
                .with_device_props(
                    DevicePropsOverride::new()
                        .with_os("Android")
                        .with_version(device_app_version())
                        .with_platform_type(wa::device_props::PlatformType::DESKTOP),
                )
                .with_event_handler(UiEvents {
                    tx: self.wa_tx.clone(),
                    generation,
                });

            // Same transport selection as ZapFast's worker (Happy Eyeballs or proxy).
            let builder = match proxy::for_whatsapp() {
                Some(p) => builder
                    .with_transport_factory(proxy::ProxyTransportFactory::new(p))
                    .with_http_client(UreqHttpClient::with_agent(proxy::agent())),
                None => builder.with_transport_factory(transport::HappyEyeballsTransportFactory::new()),
            };

            let builder = if let Some(phone) = pair_phone.filter(|p| !p.is_empty()) {
                builder.with_pair_code(PairCodeOptions {
                    phone_number: phone,
                    custom_code: None,
                    ..Default::default()
                })
            } else {
                builder
            };

            self.set_link(LinkStatus::Connecting);
            match builder.build().await {
                Ok(bot) => {
                    let handle = bot.spawn();
                    let client = handle.client();
                    self.client = Some(client);
                    self.bot_handle = Some(handle);
                    self.emit_me_info();
                }
                Err(e) => {
                    self.set_link(LinkStatus::Failed(format!("Could not start WhatsApp: {e}")));
                }
            }
        }

        fn emit_me_info(&self) {
            if let Some(client) = self.client.as_ref() {
                let me_jid = client.pn().map(|j| format!("{}@s.whatsapp.net", j.user_base()));
                self.emit(Event::MeInfo {
                    jid: me_jid.clone(),
                    lid: client.lid().map(|l| l.to_string()),
                    push_name: client.push_name(),
                });
            }
        }

        fn emit_store_snapshot(&self) {
            let mut chats: Vec<_> = self.store.data.chats.values().cloned().collect();
            chats.sort_by(|a, b| b.sort_key().cmp(&a.sort_key()));
            let messages_by_chat = self
                .store
                .data
                .messages
                .iter()
                .map(|(k, v)| {
                    let start = v.len().saturating_sub(400);
                    (k.clone(), v[start..].to_vec())
                })
                .collect();
            self.emit(Event::StoreSnapshot {
                chats,
                messages_by_chat,
                drafts: self
                    .store
                    .data
                    .drafts
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            });
        }

        fn emit_chat(&self, chat_id: &str) {
            if let Some(chat) = self.store.data.chats.get(chat_id).cloned() {
                self.emit(Event::ChatUpsert(chat));
            }
        }

        async fn handle_command(&mut self, cmd: Command) {
            match cmd {
                Command::LinkWithPhone { phone_digits } => {
                    if phone_digits.len() < 7 {
                        self.emit(Event::Toast("Enter phone number with country code".into()));
                        return;
                    }
                    self.start_bot(Some(phone_digits)).await;
                }
                Command::CancelPair => {
                    self.start_bot(None).await;
                }
                Command::Reconnect => {
                    let phone = self.pair_phone.clone();
                    self.start_bot(phone).await;
                }
                Command::Logout => {
                    if let Some(client) = self.client.as_ref() {
                        let _ = client.logout().await;
                    }
                    self.stop_bot();
                    for suffix in ["session.db", "session.db-wal", "session.db-shm"] {
                        let _ = std::fs::remove_file(self.data_dir.join(suffix));
                    }
                    self.store.data = Default::default();
                    let _ = self.store.flush();
                    self.raw_messages.clear();
                    self.emit_store_snapshot();
                    self.emit(Event::Link(LinkStatus::LoggedOut));
                    self.start_bot(None).await;
                }
                Command::SendText { chat, text, quote } => {
                    self.send_text(chat, text, quote).await;
                }
                Command::SendReaction { chat, msg_id, emoji } => {
                    self.send_reaction(chat, msg_id, emoji).await;
                }
                Command::EditMessage { chat, msg_id, text } => {
                    self.edit_message(chat, msg_id, text).await;
                }
                Command::RevokeMessage { chat, msg_id } => {
                    self.revoke_message(chat, msg_id).await;
                }
                Command::ForwardMessage { from_chat, msg_id, to_chat } => {
                    self.forward_message(from_chat, msg_id, to_chat).await;
                }
                Command::SendImagePath { chat, path, caption } => {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            let file_name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "photo.jpg".into());
                            self.send_image_bytes(chat, bytes, file_name, caption).await;
                        }
                        Err(e) => self.emit(Event::Toast(format!("Could not read image: {e}"))),
                    }
                }
                Command::SendImageBytes { chat, bytes, file_name, caption } => {
                    self.send_image_bytes(chat, bytes, file_name, caption).await;
                }
                Command::SendDocumentPath { chat, path, caption } => {
                    self.send_document_path(chat, path, caption).await;
                }
                Command::DownloadMedia { chat, msg_id } => {
                    self.download_media(chat, msg_id).await;
                }
                Command::MarkRead { chat } => {
                    self.open_chat = Some(chat.clone());
                    self.mark_read(&chat).await;
                }
                Command::Typing { chat, active } => {
                    if let (Some(client), Ok(jid)) = (self.client.as_ref(), chat.parse::<Jid>()) {
                        let state = if active { ChatActivity::Typing } else { ChatActivity::Idle };
                        let _ = client.chatstate().send(&jid, state).await;
                    }
                }
                Command::SetChatFlags { chat, pin, mute, archive } => {
                    self.set_chat_flags(&chat, pin, mute, archive).await;
                }
                Command::ToggleStar { chat, msg_id } => {
                    self.toggle_star(&chat, &msg_id).await;
                }
                Command::OpenChat { chat } => {
                    self.open_chat(chat).await;
                }
                Command::DeleteChat { chat } => {
                    self.store.delete_chat(&chat);
                    self.emit(Event::ChatDeleted { chat });
                    let _ = self.store.flush();
                }
                Command::ClearChat { chat } => {
                    self.store.clear_chat(&chat);
                    self.emit(Event::ChatCleared { chat: chat.clone() });
                    self.emit_chat(&chat);
                    let _ = self.store.flush();
                }
                Command::SetForeground { foreground } => {
                    self.foreground = foreground;
                    if let Some(client) = self.client.as_ref() {
                        if client.is_socket_connected() {
                            if foreground {
                                let _ = client.presence().set_available().await;
                            } else {
                                let _ = client.presence().set_unavailable().await;
                            }
                        }
                    }
                }
                Command::SetProxy { proxy: proxy_url } => {
                    self.settings.proxy = proxy_url.trim().to_owned();
                    if let Err(e) = self.settings.save(&self.settings_path) {
                        self.emit(Event::Toast(format!("Could not save proxy setting: {e}")));
                        return;
                    }
                    proxy::configure(&self.settings.proxy);
                    self.emit(Event::Toast("Proxy saved — reconnecting".into()));
                    let phone = self.pair_phone.clone();
                    self.start_bot(phone).await;
                }
                Command::SetDraft { chat, text } => {
                    self.store.set_draft(&chat, &text);
                    self.emit(Event::DraftSaved { chat, text });
                }
                Command::Shutdown => {}
            }
        }

        fn connected_client(&self) -> Option<Arc<whatsapp_rust::client::Client>> {
            self.client.as_ref().filter(|c| c.is_socket_connected()).cloned()
        }

        async fn send_text(&mut self, chat: String, text: String, quote: Option<ReplyTarget>) {
            let text = text.trim().to_owned();
            if text.is_empty() {
                return;
            }
            let Some(client) = self.connected_client() else {
                self.emit(Event::Toast("Not connected — waiting for WhatsApp link".into()));
                return;
            };
            let Ok(jid) = chat.parse::<Jid>() else {
                self.emit(Event::Toast("Invalid chat JID".into()));
                return;
            };

            let temp_id = format!("local-{}", now_millis());
            let proto = parse::build_outgoing_text(&text, quote.as_ref());
            self.store.ensure_chat(&chat, None, None);
            let optimistic = Message {
                id: temp_id.clone(),
                chat: chat.clone(),
                sender: self.store.me_jid().unwrap_or_else(|| "me".into()),
                sender_name: None,
                from_me: true,
                timestamp: now_secs(),
                content: Content::Text { text: text.clone() },
                status: Delivery::Pending,
                quoted: quote.map(|q| crate::model::QuotedMessage {
                    id: q.id,
                    sender: q.sender,
                    sender_name: q.sender_name,
                    text: q.summary,
                }),
                reactions: Vec::new(),
                edited: false,
                starred: false,
                forwarded: false,
            };
            self.store.insert_message(optimistic.clone(), false);
            self.emit(Event::MessageUpsert(optimistic.clone()));
            self.emit_chat(&chat);

            match client.send_message(jid, proto).await {
                Ok(res) => {
                    let real_id = res.message_id.as_str().to_owned();
                    self.store.remove_local_message(&chat, &temp_id);
                    let stored = Message { id: real_id.clone(), status: Delivery::Sent, ..optimistic };
                    self.store.insert_message(stored.clone(), false);
                    self.raw_messages.insert((chat.clone(), real_id.clone()), res.message.as_ref().clone());
                    self.emit(Event::MessageUpsert(stored));
                    self.emit_chat(&chat);
                    let _ = self.store.flush();
                }
                Err(e) => {
                    if let Some(m) = self.store.find_message_mut(&chat, &temp_id) {
                        m.status = Delivery::Failed;
                    }
                    if let Some(m) = self.store.find_message(&chat, &temp_id).cloned() {
                        self.emit(Event::MessageUpsert(m));
                    }
                    self.emit_chat(&chat);
                    self.emit(Event::Toast(format!("Message not sent: {e}")));
                }
            }
        }

        async fn send_reaction(&mut self, chat: String, msg_id: String, emoji: String) {
            let Some(client) = self.connected_client() else {
                self.emit(Event::Toast("Offline — reaction not sent".into()));
                return;
            };
            let Some(existing) = self.store.find_message(&chat, &msg_id).cloned() else {
                return;
            };
            // Toggle semantics: remove if we already reacted with the same emoji.
            let mine_before: Vec<String> = existing
                .reactions
                .iter()
                .filter(|g| g.emoji == emoji)
                .flat_map(|g| g.reactors.iter().cloned())
                .collect();
            let already_mine = mine_before.iter().any(|r| Some(r.as_str()) == self.store.me_jid().as_deref() || r == crate::model::OWN_REACTOR);
            let wire_emoji = if already_mine { "" } else { emoji.as_str() };

            let Ok(jid) = chat.parse::<Jid>() else {
                self.emit(Event::Toast("Invalid chat address for reaction".into()));
                return;
            };
            let key = parse::message_key_for(&existing, is_group_jid(&chat));
            if let Err(e) = client.send_reaction_raw(jid, key, wire_emoji).await {
                self.emit(Event::Toast(format!("Reaction failed: {e}")));
                return;
            }
            if let Some(m) = self.store.find_message_mut(&chat, &msg_id) {
                m.toggle_reaction(&emoji);
            }
            if let Some(m) = self.store.find_message(&chat, &msg_id).cloned() {
                self.emit(Event::MessageUpsert(m));
            }
        }

        async fn edit_message(&mut self, chat: String, msg_id: String, text: String) {
            let text = text.trim().to_owned();
            if text.is_empty() {
                return;
            }
            if chat.starts_with("demo-") {
                self.store.apply_edit(&chat, &msg_id, text.clone());
                self.emit(Event::MessageEdited { chat, target_id: msg_id, text });
                return;
            }
            let Some(client) = self.connected_client() else {
                self.emit(Event::Toast("Offline — edit not sent".into()));
                return;
            };
            let Ok(jid) = chat.parse::<Jid>() else {
                self.emit(Event::Toast("Invalid chat address for edit".into()));
                return;
            };
            match client
                .edit_message_raw(jid, msg_id.clone(), wa::Message::text(&text), EditOptions::default())
                .await
            {
                Ok(_) => {
                    self.store.apply_edit(&chat, &msg_id, text.clone());
                    self.emit(Event::MessageEdited { chat: chat.clone(), target_id: msg_id, text });
                    self.emit_chat(&chat);
                    let _ = self.store.flush();
                }
                Err(e) => self.emit(Event::Toast(format!("Edit failed: {e}"))),
            }
        }

        async fn revoke_message(&mut self, chat: String, msg_id: String) {
            let Some(client) = self.connected_client() else {
                self.emit(Event::Toast("Offline — delete not sent".into()));
                return;
            };
            let Ok(jid) = chat.parse::<Jid>() else {
                self.emit(Event::Toast("Invalid chat address for delete".into()));
                return;
            };
            match client.revoke_message_raw(jid, msg_id.clone(), RevokeType::Sender).await {
                Ok(_) => {
                    self.store.apply_revoke(&chat, &msg_id);
                    self.emit(Event::MessageRevoked { chat: chat.clone(), target_id: msg_id });
                    self.emit_chat(&chat);
                    let _ = self.store.flush();
                }
                Err(e) => self.emit(Event::Toast(format!("Delete failed: {e}"))),
            }
        }

        async fn forward_message(&mut self, from_chat: String, msg_id: String, to_chat: String) {
            let Some(client) = self.connected_client() else {
                self.emit(Event::Toast("Offline — forward not sent".into()));
                return;
            };
            let Ok(jid) = to_chat.parse::<Jid>() else {
                self.emit(Event::Toast("Invalid target chat".into()));
                return;
            };
            let raw = self.raw_messages.get(&(from_chat.clone(), msg_id.clone())).cloned();
            let body = if let Some(raw) = raw {
                client.forward_message(jid, &raw).await.map(|r| r.message_id.as_str().to_owned())
            } else if let Some(m) = self.store.find_message(&from_chat, &msg_id) {
                let summary = m.content.summary();
                client.send_text(jid, summary).await.map(|r| r.message_id.as_str().to_owned())
            } else {
                Err(whatsapp_rust::SendError::InvalidRequest("Message no longer in local memory".into()))
            };
            match body {
                Ok(id) => {
                    if let Some(orig) = self.store.find_message(&from_chat, &msg_id).cloned() {
                        let mut copy = Message {
                            id: id.clone(),
                            chat: to_chat.clone(),
                            from_me: true,
                            timestamp: now_secs(),
                            status: Delivery::Sent,
                            forwarded: true,
                            ..orig
                        };
                        copy.id = id;
                        self.store.ensure_chat(&to_chat, None, None);
                        self.store.insert_message(copy.clone(), false);
                        self.emit(Event::MessageUpsert(copy));
                        self.emit_chat(&to_chat);
                    }
                    self.emit(Event::Toast("Forwarded".into()));
                }
                Err(e) => self.emit(Event::Toast(format!("Forward failed: {e}"))),
            }
        }

        async fn send_image_bytes(&mut self, chat: String, bytes: Vec<u8>, file_name: String, caption: String) {
            let Some(client) = self.connected_client() else {
                self.emit(Event::Toast("Offline — photo not sent".into()));
                return;
            };
            let Ok(jid) = chat.parse::<Jid>() else {
                self.emit(Event::Toast("Invalid chat JID".into()));
                return;
            };
            let encode_result = tokio::task::spawn_blocking(move || {
                let img = image::load_from_memory(&bytes).context("decode image")?;
                let resized = img.thumbnail(1600, 1600);
                let (width, height) = (resized.width(), resized.height());
                let mut jpeg = Vec::new();
                resized
                    .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
                    .context("encode JPEG")?;
                let thumb_img = img.thumbnail(96, 96);
                let mut thumb = Vec::new();
                thumb_img
                    .write_to(&mut std::io::Cursor::new(&mut thumb), image::ImageFormat::Jpeg)
                    .ok();
                Ok::<_, anyhow::Error>((jpeg, thumb, width, height))
            })
            .await;

            let (jpeg, thumb, width, height) = match encode_result {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => {
                    self.emit(Event::Toast(format!("Invalid image ({file_name}): {e}")));
                    return;
                }
                Err(e) => {
                    self.emit(Event::Toast(format!("Image task failed: {e}")));
                    return;
                }
            };

            let upload = match client.upload(jpeg.clone(), MediaType::Image, UploadOptions::default()).await {
                Ok(u) => u,
                Err(e) => {
                    self.emit(Event::Toast(format!("Photo upload failed: {e}")));
                    return;
                }
            };
            let mut options = ImageOptions::default().with_mimetype("image/jpeg");
            options.caption = if caption.trim().is_empty() { None } else { Some(caption.trim().to_owned()) };
            options.jpeg_thumbnail = if thumb.is_empty() { None } else { Some(thumb) };
            let proto = image_message(upload, options);

            match client.send_message(jid, proto).await {
                Ok(res) => {
                    let id = res.message_id.as_str().to_owned();
                    self.store.ensure_chat(&chat, None, None);
                    let local_path = self
                        .store_own_media(&id, &jpeg)
                        .map(|p| p.to_string_lossy().into_owned());
                    let msg = Message {
                        id: id.clone(),
                        chat: chat.clone(),
                        sender: self.store.me_jid().unwrap_or_else(|| "me".into()),
                        sender_name: None,
                        from_me: true,
                        timestamp: now_secs(),
                        content: Content::Image(MediaInfo {
                            mimetype: Some("image/jpeg".into()),
                            file_name: None,
                            file_length: Some(jpeg.len() as u64),
                            width: Some(width),
                            height: Some(height),
                            seconds: None,
                            is_voice: false,
                            caption: if caption.trim().is_empty() { None } else { Some(caption.clone()) },
                            local_path,
                            demo_asset: None,
                            download: None,
                        }),
                        status: Delivery::Sent,
                        quoted: None,
                        reactions: Vec::new(),
                        edited: false,
                        starred: false,
                        forwarded: false,
                    };
                    self.store.insert_message(msg.clone(), false);
                    self.emit(Event::MessageUpsert(msg));
                    self.emit_chat(&chat);
                    self.raw_messages.insert((chat, id), res.message.as_ref().clone());
                }
                Err(e) => self.emit(Event::Toast(format!("Photo send failed: {e}"))),
            }
        }

        async fn send_document_path(&mut self, chat: String, path: PathBuf, caption: String) {
            let Some(client) = self.connected_client() else {
                self.emit(Event::Toast("Offline — document not sent".into()));
                return;
            };
            let Ok(jid) = chat.parse::<Jid>() else {
                self.emit(Event::Toast("Invalid chat JID".into()));
                return;
            };
            let Ok(bytes) = std::fs::read(&path) else {
                self.emit(Event::Toast(format!("Could not read {}", path.display())));
                return;
            };
            let file_name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
            let size = bytes.len() as u64;
            let upload = match client.upload(bytes, MediaType::Document, UploadOptions::default()).await {
                Ok(u) => u,
                Err(e) => {
                    self.emit(Event::Toast(format!("Document upload failed: {e}")));
                    return;
                }
            };
            let mut options = DocumentOptions::default();
            options.file_name = Some(file_name.clone());
            options.caption = if caption.trim().is_empty() { None } else { Some(caption.clone()) };
            let proto = document_message(upload, options);
            match client.send_message(jid, proto).await {
                Ok(res) => {
                    let id = res.message_id.as_str().to_owned();
                    self.store.ensure_chat(&chat, None, None);
                    let msg = Message {
                        id: id.clone(),
                        chat: chat.clone(),
                        sender: self.store.me_jid().unwrap_or_else(|| "me".into()),
                        sender_name: None,
                        from_me: true,
                        timestamp: now_secs(),
                        content: Content::Document(MediaInfo {
                            mimetype: Some("application/octet-stream".into()),
                            file_name: Some(file_name),
                            file_length: Some(size),
                            caption: if caption.trim().is_empty() { None } else { Some(caption) },
                            local_path: Some(path.to_string_lossy().into_owned()),
                            ..Default::default()
                        }),
                        status: Delivery::Sent,
                        quoted: None,
                        reactions: Vec::new(),
                        edited: false,
                        starred: false,
                        forwarded: false,
                    };
                    self.store.insert_message(msg.clone(), false);
                    self.emit(Event::MessageUpsert(msg));
                    self.emit_chat(&chat);
                    self.raw_messages.insert((chat, id), res.message.as_ref().clone());
                }
                Err(e) => self.emit(Event::Toast(format!("Document send failed: {e}"))),
            }
        }

        fn store_own_media(&self, id: &str, bytes: &[u8]) -> Option<PathBuf> {
            let safe: String = id.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
            let path = self.data_dir.join("media").join(format!("{safe}.jpg"));
            std::fs::write(&path, bytes).ok().map(|_| path)
        }

        async fn download_media(&mut self, chat: String, msg_id: String) {
            let Some(client) = self.connected_client() else {
                self.emit(Event::Toast("Connect to WhatsApp to download media".into()));
                return;
            };
            let Some(msg) = self.store.find_message(&chat, &msg_id).cloned() else {
                return;
            };
            let (info, kind) = match &msg.content {
                Content::Image(m) => (m.clone(), MediaKind::Image),
                Content::Video(m) => (m.clone(), MediaKind::Video),
                Content::Document(m) => (m.clone(), MediaKind::Document),
                Content::Sticker(m) => (m.clone(), MediaKind::Sticker),
                _ => return,
            };

            if let Some(existing) = &info.local_path {
                let p = PathBuf::from(existing);
                if p.exists() {
                    let bytes = if kind == MediaKind::Image { std::fs::read(&p).ok() } else { None };
                    self.emit(Event::MediaReady { chat, msg_id, path: p, bytes });
                    return;
                }
            }

            let container = parse::rebuild_media_message(&info, kind);
            let limits = DownloadLimits::default();
            let result = match kind {
                MediaKind::Image => match container.image_message.as_option() {
                    Some(sub) => client.download(sub, limits).await,
                    None => return,
                },
                MediaKind::Video => match container.video_message.as_option() {
                    Some(sub) => client.download(sub, limits).await,
                    None => return,
                },
                MediaKind::Document => match container.document_message.as_option() {
                    Some(sub) => client.download(sub, limits).await,
                    None => return,
                },
                MediaKind::Sticker => match container.sticker_message.as_option() {
                    Some(sub) => client.download(sub, limits).await,
                    None => return,
                },
            };

            match result {
                Ok(bytes) if bytes.len() <= 64 * 1024 * 1024 => {
                    let ext = match kind {
                        MediaKind::Image => "jpg",
                        MediaKind::Video => "mp4",
                        MediaKind::Document => "bin",
                        MediaKind::Sticker => "webp",
                    };
                    let safe: String = msg_id.chars().filter(|c| c.is_alphanumeric() || *c == '-').collect();
                    let path = self.data_dir.join("media").join(format!("{safe}.{ext}"));
                    if std::fs::write(&path, &bytes).is_ok() {
                        let path_str = path.to_string_lossy().into_owned();
                        if let Some(m) = self.store.find_message_mut(&chat, &msg_id) {
                            match &mut m.content {
                                Content::Image(i) | Content::Video(i) | Content::Document(i) | Content::Sticker(i) => {
                                    i.local_path = Some(path_str);
                                }
                                _ => {}
                            }
                        }
                        if let Some(m) = self.store.find_message(&chat, &msg_id).cloned() {
                            self.emit(Event::MessageUpsert(m));
                        }
                        self.emit(Event::MediaReady {
                            chat,
                            msg_id,
                            path,
                            bytes: if kind == MediaKind::Image { Some(bytes) } else { None },
                        });
                        let _ = self.store.flush();
                    }
                }
                Ok(_) => self.emit(Event::MediaFailed {
                    chat,
                    msg_id,
                    error: "Attachment exceeds 64 MB mobile limit".into(),
                }),
                Err(e) => self.emit(Event::MediaFailed {
                    chat,
                    msg_id,
                    error: e.to_string(),
                }),
            }
        }

        async fn mark_read(&mut self, chat: &str) {
            let unread_ids = self.store.mark_chat_read(chat);
            if unread_ids.is_empty() {
                self.emit_chat(chat);
                return;
            }
            if let Some(ids) = self.store_unread_sender_groups(chat, &unread_ids) {
                if let (Some(client), Ok(chat_jid)) = (self.client.as_ref(), chat.parse::<Jid>()) {
                    if client.is_socket_connected() {
                        for (sender_opt, ids_for_sender) in ids {
                            let refs: Vec<&str> = ids_for_sender.iter().map(String::as_str).collect();
                            let _ = client
                                .mark_as_read(&chat_jid, sender_opt.as_ref(), &refs)
                                .await;
                        }
                    }
                }
            }
            self.emit(Event::MessagesRead { chat: chat.to_owned(), ids: unread_ids });
            self.emit_chat(chat);
            let _ = self.store.flush();
        }

        fn store_unread_sender_groups(&self, chat: &str, ids: &[String]) -> Option<Vec<(Option<Jid>, Vec<String>)>> {
            let mut by_sender: HashMap<String, Vec<String>> = HashMap::new();
            for id in ids {
                if let Some(m) = self.store.find_message(chat, id) {
                    by_sender.entry(m.sender.clone()).or_default().push(id.clone());
                }
            }
            Some(
                by_sender
                    .into_iter()
                    .map(|(s, v)| {
                        let parsed = if s == self.store.me_jid().unwrap_or_default() {
                            None
                        } else {
                            s.parse::<Jid>().ok()
                        };
                        (parsed, v)
                    })
                    .collect(),
            )
        }

        async fn set_chat_flags(&mut self, chat: &str, pin: Option<bool>, mute: Option<bool>, archive: Option<bool>) {
            let Ok(jid) = chat.parse::<Jid>() else { return; };
            if let Some(client) = self.connected_client() {
                let actions = client.chat_actions();
                if let Some(p) = pin {
                    let r = if p { actions.pin_chat(&jid).await } else { actions.unpin_chat(&jid).await };
                    if let Err(e) = r {
                        log::debug!("pin sync failed: {e}");
                    }
                }
                if let Some(m) = mute {
                    let r = if m { actions.mute_chat(&jid).await } else { actions.unmute_chat(&jid).await };
                    if let Err(e) = r {
                        log::debug!("mute sync failed: {e}");
                    }
                }
                if let Some(a) = archive {
                    let r = if a { actions.archive_chat(&jid, None).await } else { actions.unarchive_chat(&jid, None).await };
                    if let Err(e) = r {
                        log::debug!("archive sync failed: {e}");
                    }
                }
            }
            self.store.set_chat_flag(chat, pin, mute, archive);
            self.emit_chat(chat);
            let _ = self.store.flush();
        }

        async fn toggle_star(&mut self, chat: &str, msg_id: &str) {
            let current_star = self
                .store
                .find_message(chat, msg_id)
                .map(|m| m.starred)
                .unwrap_or(false);
            let target_star = !current_star;
            if let (Some(client), Some(jid), Some(existing)) = (
                self.connected_client(),
                chat.parse::<Jid>().ok(),
                self.store.find_message(chat, msg_id).cloned(),
            ) {
                if let Ok(mid) = whatsapp_rust::MessageId::new(msg_id) {
                    let participant = if is_group_jid(chat) {
                        existing.sender.parse::<Jid>().ok()
                    } else {
                        None
                    };
                    if let Ok(target) = MessageRef::new(&jid, mid, participant.as_ref(), existing.from_me) {
                        let actions = client.chat_actions();
                        let res = if target_star {
                            actions.star_message(&target).await
                        } else {
                            actions.unstar_message(&target).await
                        };
                        if let Err(e) = res {
                            self.emit(Event::Toast(format!("Star sync failed: {e}")));
                        }
                    }
                }
            }
            self.store.set_star(chat, msg_id, target_star);
            if let Some(m) = self.store.find_message(chat, msg_id).cloned() {
                self.emit(Event::MessageUpsert(m));
            }
            let _ = self.store.flush();
        }

        async fn open_chat(&mut self, chat: String) {
            self.store.ensure_chat(&chat, None, None);
            self.emit_chat(&chat);
            self.emit(Event::OpenChatMessages { chat: chat.clone(), messages: self.store.messages(&chat).to_vec() });
            if let Some(client) = self.connected_client() {
                if let Ok(jid) = chat.parse::<Jid>() {
                    if is_group_jid(&chat) {
                        if let Ok(meta) = client.groups().fetch_metadata(&jid).await {
                            let subject = meta.subject.unwrap_or_default();
                            if !subject.is_empty() {
                                if let Some(c) = self.store.data.chats.get_mut(&chat) {
                                    c.name = subject;
                                }
                                self.emit_chat(&chat);
                            }
                        }
                    } else {
                        let _ = client.presence().subscribe(jid).await;
                    }
                }
            }
        }

        async fn handle_wa_event(&mut self, event: &wa_events::Event) {
            use wa_events::Event as E;
            match event {
                E::PairingQrCode(qr) => {
                    self.set_link(LinkStatus::QrReady {
                        code: qr.code.clone(),
                        expires_at: now_secs() + qr.timeout.as_secs() as i64,
                    });
                }
                E::PairingCode(pc) => {
                    let phone = self.pair_phone.clone().unwrap_or_default();
                    self.set_link(LinkStatus::PairCodeReady {
                        code: pc.code.clone(),
                        phone,
                        expires_at: now_secs() + pc.timeout.as_secs() as i64,
                    });
                }
                E::PairingCodeError(_) => {
                    self.set_link(LinkStatus::Failed(
                        "Pair code was refused. Check the number (country code included) and try again, or use QR."
                            .into(),
                    ));
                }
                E::PairSuccess(pair) => {
                    let me = format!("{}@s.whatsapp.net", pair.id.user_base());
                    self.store.set_me_jid(Some(me));
                    self.pair_phone = None;
                    self.set_link(LinkStatus::Connecting);
                    self.emit(Event::Toast("Linked! Syncing chats from your phone…".into()));
                }
                E::Connected(_) => {
                    if let Some(client) = self.client.as_ref() {
                        if let Some(pn) = client.pn() {
                            self.store.set_me_jid(Some(format!("{}@s.whatsapp.net", pn.user_base())));
                        }
                    }
                    self.set_link(LinkStatus::Connected);
                    self.emit_me_info();
                    self.emit_store_snapshot();
                    if self.foreground {
                        if let Some(client) = self.client.as_ref() {
                            let _ = client.presence().set_available().await;
                        }
                    }
                    self.refresh_known_groups().await;
                }
                E::Disconnected(d) => {
                    self.set_link(LinkStatus::Disconnected(d.reason.to_string()));
                }
                E::LoggedOut(_) => {
                    self.stop_bot();
                    for suffix in ["session.db", "session.db-wal", "session.db-shm"] {
                        let _ = std::fs::remove_file(self.data_dir.join(suffix));
                    }
                    self.store.data = Default::default();
                    let _ = self.store.flush();
                    self.raw_messages.clear();
                    self.emit_store_snapshot();
                    self.set_link(LinkStatus::LoggedOut);
                    self.start_bot(None).await;
                }
                E::ConnectFailure(f) => {
                    if !f.reason.is_logged_out() {
                        let detail = f.message.clone().unwrap_or_else(|| format!("{:?}", f.reason));
                        self.emit(Event::Toast(format!("Connection error: {detail}")));
                    }
                }
                E::ClientOutdated(_) => {
                    self.set_link(LinkStatus::Failed(
                        "WhatsApp rejected this client version — please update the app".into(),
                    ));
                }
                E::TemporaryBan(b) => {
                    self.set_link(LinkStatus::Failed(format!(
                        "Account temporarily restricted by WhatsApp (code {:?})",
                        b.code
                    )));
                }
                E::Messages(batch) => {
                    self.ingest_batch(batch.messages.iter()).await;
                }
                E::Receipt(r) => {
                    if let Some(status) = parse::delivery_from_receipt_type(&r.r#type) {
                        let ids: Vec<String> = r.message_ids.iter().map(|id| id.as_str().to_owned()).collect();
                        let chat_id = r.source.chat.to_string();
                        self.store.mark_delivery(&chat_id, &ids, status);
                        for id in &ids {
                            if let Some(m) = self.store.find_message(&chat_id, id).cloned() {
                                self.emit(Event::MessageUpsert(m));
                            }
                        }
                        self.emit_chat(&chat_id);
                    }
                }
                E::ChatPresence(p) => {
                    let chat = p.source.chat.to_string();
                    let sender = p.source.sender.to_string();
                    let typing = matches!(p.state, ChatActivity::Typing);
                    let recording = matches!(p.state, ChatActivity::RecordingAudio);
                    if typing || recording {
                        self.typing_deadlines.insert(
                            (chat.clone(), sender.clone()),
                            Instant::now() + Duration::from_secs(10),
                        );
                    } else {
                        self.typing_deadlines.remove(&(chat.clone(), sender.clone()));
                    }
                    self.emit(Event::Typing { chat, sender, typing, recording });
                }
                E::Presence(p) => {
                    self.emit(Event::Presence {
                        jid: p.from.to_string(),
                        online: p.status != PresenceStatus::Unavailable,
                        last_seen: p.last_seen.map(|t| t.as_secs() as i64),
                    });
                }
                E::ContactUpdate(u) => {
                    let name = u
                        .action
                        .full_name
                        .clone()
                        .or_else(|| u.action.first_name.clone())
                        .filter(|n| !n.is_empty());
                    let jid = u.jid.to_string();
                    self.store.upsert_contact(&jid, name, None);
                    self.emit_chat(&jid);
                }
                E::PinUpdate(u) => {
                    let id = u.jid.to_string();
                    self.store.ensure_chat(&id, None, None);
                    self.store.set_chat_flag(&id, Some(u.action.pinned.unwrap_or(false)), None, None);
                    self.emit_chat(&id);
                }
                E::MuteUpdate(u) => {
                    let id = u.jid.to_string();
                    self.store.ensure_chat(&id, None, None);
                    self.store.set_chat_flag(&id, None, Some(u.action.muted.unwrap_or(false)), None);
                    self.emit_chat(&id);
                }
                E::ArchiveUpdate(u) => {
                    let id = u.jid.to_string();
                    self.store.ensure_chat(&id, None, None);
                    self.store.set_chat_flag(&id, None, None, Some(u.action.archived.unwrap_or(false)));
                    self.emit_chat(&id);
                }
                E::MarkChatAsReadUpdate(u) => {
                    let id = u.jid.to_string();
                    let read = u.action.read.unwrap_or(false);
                    if read {
                        self.store.mark_chat_read(&id);
                    } else {
                        self.store.set_chat_unread(&id, 1);
                    }
                    self.emit_chat(&id);
                }
                E::DeleteChatUpdate(u) => {
                    let id = u.jid.to_string();
                    self.store.delete_chat(&id);
                    self.emit(Event::ChatDeleted { chat: id });
                }
                E::ClearChatUpdate(u) => {
                    let id = u.jid.to_string();
                    self.store.clear_chat(&id);
                    self.emit(Event::ChatCleared { chat: id.clone() });
                    self.emit_chat(&id);
                }
                E::HistorySync(lazy) => {
                    self.ingest_history(lazy).await;
                }
                E::IncomingCall(_) => {
                    self.emit(Event::Toast("Incoming WhatsApp call — answer on your phone".into()));
                }
                E::MissedCall(_) => {
                    self.emit(Event::Toast("Missed WhatsApp call".into()));
                }
                _ => {}
            }
        }

        async fn ingest_call_notice(&mut self, chat_id: &str, label: String, ts: i64) {
            if chat_id.ends_with("@broadcast") {
                return;
            }
            self.store.ensure_chat(chat_id, None, None);
            let msg = Message {
                id: format!("call-{}-{ts}", rand_suffix()),
                chat: chat_id.to_owned(),
                sender: chat_id.to_owned(),
                sender_name: None,
                from_me: false,
                timestamp: ts,
                content: Content::Call { video: false, missed: label.starts_with("Missed"), duration_secs: None },
                status: Delivery::Delivered,
                quoted: None,
                reactions: Vec::new(),
                edited: false,
                starred: false,
                forwarded: false,
            };
            self.store.insert_message(msg.clone(), false);
            self.emit(Event::MessageUpsert(msg));
            self.emit_chat(chat_id);
        }

        async fn ingest_batch(&mut self, items: std::slice::Iter<'_, wa_events::InboundMessage>) {
            let mut touched: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            for inbound in items {
                if inbound.info.is_status_stanza {
                    continue;
                }
                let chat_id = inbound.info.source.chat.to_string();
                if chat_id.ends_with("@newsletter") || chat_id.ends_with("@broadcast") {
                    continue;
                }
                let from_me = inbound.info.source.is_from_me;
                let sender = inbound.info.source.sender.to_string();
                let push_name = {
                    let pn = inbound.info.push_name.to_string();
                    if pn.is_empty() { None } else { Some(pn) }
                };
                let ts = inbound.info.timestamp.as_secs() as i64;
                let id = inbound.info.id.as_str().to_owned();

                self.store.ensure_chat(&chat_id, None, None);
                match parse::classify(&inbound.message) {
                    Classified::Bubble { content, quoted, forwarded } => {
                        let status = if from_me { Delivery::Sent } else { Delivery::Delivered };
                        let msg = Message {
                            id: id.clone(),
                            chat: chat_id.clone(),
                            sender: if from_me { self.store.me_jid().unwrap_or(sender) } else { sender.clone() },
                            sender_name: push_name.clone(),
                            from_me,
                            timestamp: ts,
                            content,
                            status,
                            quoted,
                            reactions: Vec::new(),
                            edited: false,
                            starred: false,
                            forwarded,
                        };
                        self.store.insert_message(msg.clone(), true);
                        self.raw_messages.insert((chat_id.clone(), id.clone()), inbound.message.as_ref().clone());
                        if let Some(pn) = push_name {
                            if !from_me && !is_group_jid(&chat_id) {
                                self.store.upsert_contact(&chat_id, None, Some(pn));
                            }
                        }
                        if let Some(m) = self.store.find_message(&chat_id, &id).cloned() {
                            self.emit(Event::MessageUpsert(m));
                        }
                        touched.insert(chat_id);
                    }
                    Classified::Reaction { target_id, emoji, key_participant } => {
                        let actor = if from_me {
                            self.store.me_jid().unwrap_or_else(|| crate::model::OWN_REACTOR.to_owned())
                        } else if let Some(p) = key_participant.filter(|s| !s.is_empty()) {
                            p
                        } else {
                            sender
                        };
                        self.store.apply_reaction(&chat_id, &target_id, &actor, &emoji);
                        if let Some(m) = self.store.find_message(&chat_id, &target_id).cloned() {
                            self.emit(Event::MessageUpsert(m));
                        }
                    }
                    Classified::Revoke { target_id } => {
                        self.store.apply_revoke(&chat_id, &target_id);
                        self.emit(Event::MessageRevoked { chat: chat_id.clone(), target_id });
                        touched.insert(chat_id);
                    }
                    Classified::Edit { target_id, text } => {
                        self.store.apply_edit(&chat_id, &target_id, text.clone());
                        self.emit(Event::MessageEdited { chat: chat_id.clone(), target_id, text });
                        touched.insert(chat_id);
                    }
                    Classified::Ignore => {}
                }
            }
            for chat_id in touched {
                self.emit_chat(&chat_id);
            }
            let _ = self.store.flush();
        }

        async fn ingest_history(&mut self, lazy: &wa_events::LazyHistorySync) {
            let Ok(decompressed) = lazy.decompress() else {
                log::warn!("failed to decompress history sync chunk");
                return;
            };
            let mut stream = HistorySyncStream::new(&decompressed, MAX_DECOMPRESSED);
            let mut imported_chats = 0usize;
            loop {
                let conv = match stream.next_conversation() {
                    Ok(Some(c)) => c,
                    Ok(None) => break,
                    Err(e) => {
                        log::warn!("history sync parse error: {e}");
                        break;
                    }
                };
                let chat_id = conv.id.clone();
                if chat_id.is_empty() || chat_id.ends_with("@newsletter") || chat_id.ends_with("@broadcast") {
                    continue;
                }
                let name = conv
                    .display_name
                    .clone()
                    .filter(|s| !s.is_empty())
                    .or_else(|| conv.name.clone().filter(|s| !s.is_empty()));
                let is_group = is_group_jid(&chat_id);
                {
                    let chat = self.store.ensure_chat(&chat_id, name.as_deref(), Some(is_group));
                    if let Some(n) = name.as_ref() {
                        chat.name = n.clone();
                    }
                }

                // Select the most recent 200 entries, process chronologically, then apply metadata.
                let len = conv.messages.len();
                let start = len.saturating_sub(200);
                let slice = &conv.messages[start..];

                for entry in slice {
                    let Some(info) = entry.message.as_option() else { continue; };
                    let Some(key) = info.key.as_option() else { continue; };
                    let Some(id) = key.id.clone().filter(|s| !s.is_empty()) else { continue; };
                    let Some(body) = info.message.as_option() else { continue; };
                    if let Classified::Bubble { content, quoted, forwarded } = parse::classify(body) {
                        let from_me = key.from_me.unwrap_or(false);
                        let ts = info.message_timestamp.unwrap_or(0) as i64;
                        let sender = info
                            .participant
                            .clone()
                            .or_else(|| key.participant.clone())
                            .or_else(|| key.remote_jid.clone())
                            .unwrap_or_else(|| chat_id.clone());
                        let msg = Message {
                            id: id.clone(),
                            chat: chat_id.clone(),
                            sender: if from_me { self.store.me_jid().unwrap_or_else(|| "me".into()) } else { sender },
                            sender_name: None,
                            from_me,
                            timestamp: ts,
                            content,
                            status: if from_me { Delivery::Read } else { Delivery::Delivered },
                            quoted,
                            reactions: Vec::new(),
                            edited: false,
                            starred: false,
                            forwarded,
                        };
                        self.store.insert_message(msg, false);
                        self.raw_messages.insert((chat_id.clone(), id), body.clone());
                    }
                }

                for entry in slice {
                    let Some(info) = entry.message.as_option() else { continue; };
                    let Some(body) = info.message.as_option() else { continue; };
                    let key = info.key.as_option();
                    let sender = info
                        .participant
                        .clone()
                        .or_else(|| key.and_then(|k| k.participant.clone()))
                        .or_else(|| key.and_then(|k| k.remote_jid.clone()))
                        .unwrap_or_else(|| chat_id.clone());
                    match parse::classify(body) {
                        Classified::Reaction { target_id, emoji, key_participant } => {
                            let actor = if key.and_then(|k| k.from_me).unwrap_or(false) {
                                self.store.me_jid().unwrap_or_else(|| crate::model::OWN_REACTOR.to_owned())
                            } else {
                                key_participant.unwrap_or(sender)
                            };
                            self.store.apply_reaction(&chat_id, &target_id, &actor, &emoji);
                        }
                        Classified::Revoke { target_id } => {
                            self.store.apply_revoke(&chat_id, &target_id);
                        }
                        Classified::Edit { target_id, text } => {
                            self.store.apply_edit(&chat_id, &target_id, text);
                        }
                        _ => {}
                    }
                }

                self.store.mark_chat_read(&chat_id);
                imported_chats += 1;
            }

            self.emit_store_snapshot();
            let _ = self.store.flush();
            self.last_flush = Instant::now();
            if imported_chats > 0 {
                self.emit(Event::Toast(format!("Synced {imported_chats} chats from your phone")));
            }
        }

        async fn refresh_known_groups(&self) {
            let Some(client) = self.client.as_ref() else { return; };
            let group_ids: Vec<String> = self
                .store
                .data
                .chats
                .values()
                .filter(|c| c.is_group)
                .take(20)
                .map(|c| c.id.clone())
                .collect();
            // Spawn independent tasks so group metadata never blocks the event loop.
            for id in group_ids {
                let client = client.clone();
                let tx = self.wa_tx.clone();
                let _ = tx; // metadata arrives via GroupUpdate / OpenChat; keep network light.
                drop(client);
            }
        }
    }

    fn now_millis() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    }

    fn rand_suffix() -> String {
        use std::time::{SystemTime, UNIX_EPOCH};
        format!(
            "{:x}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
        )
    }
}
