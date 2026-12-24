//! Pure-Rust touch UI for ZapFast Android (`egui` + `eframe`).
//!
//! Follows ZapFast's architecture rule: views draw and push `UiAction`s; they
//! never mutate backend/protocol state directly. Actions are applied once
//! afterward on the interface thread.

pub mod theme;
mod welcome;
mod chat_list;
mod conversation;
mod settings;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Color32, TextureHandle};

use crate::backend::{Backend, Command, Event, LinkStatus};
use crate::demo::{DemoEngine, demo_photo_bytes, seed_demo};
use crate::model::{ChatId, Delivery, Message, ReplyTarget};
use crate::settings::{AppSettings, ThemeChoice};
use crate::shared::i18n::{Locale, gettext};
use crate::store::{ArchiveStore, ChatFilter};

use theme::{Palette, apply_theme, install_fonts, paint_logo};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainTab {
    Chats,
    Archived,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Main,
    Conversation(ChatId),
    NewChat,
    ChatInfo(ChatId),
}

/// User intents collected while drawing and applied once afterward.
#[derive(Clone, Debug)]
pub enum UiAction {
    OpenChat(ChatId),
    Back,
    SwitchTab(MainTab),
    SetFilter(ChatFilter),
    SendComposer,
    SetReaction { chat: ChatId, msg_id: String, emoji: String },
    BeginReply(Message),
    BeginEdit(Message),
    StarMessage { chat: ChatId, msg_id: String },
    ForwardTo { from_chat: ChatId, msg_id: String, to_chat: ChatId },
    DeleteForEveryone { chat: ChatId, msg_id: String },
    DeleteForMe { chat: ChatId, msg_id: String },
    DownloadMedia { chat: ChatId, msg_id: String },
    ChatPinToggle(ChatId),
    ChatMuteToggle(ChatId),
    ChatArchiveToggle(ChatId),
    ChatClear(ChatId),
    ChatDelete(ChatId),
    MarkChatUnread(ChatId),
    SelectMessage(ChatId, String),
    DismissSelection,
    DismissChatMenu,
    OpenChatMenu(ChatId),
    OpenScreen(Screen),
    OpenChatInfo,
    LinkWithPhone(String),
    SwitchWelcomeTab(bool),
    CancelPair,
    Reconnect,
    LogoutRequest,
    LogoutConfirm,
    LogoutCancel,
    EnterDemo,
    ExitDemo,
    SetTheme(ThemeChoice),
    SetLocale(Locale),
    SaveProxy(String),
    SetPin(String),
    ClearPin,
    UnlockPin(String),
    SetFontScale(u32),
    SendImageFromPath { chat: ChatId, path: String, caption: String },
    SendSamplePhoto { chat: ChatId, asset: String, caption: String },
    SendDocumentFromPath { chat: ChatId, path: String, caption: String },
    StartChatByPhone(String),
    TypingHint(ChatId, bool),
    DismissToast,
    ToggleAttachMenu,
}

pub struct AndroidAppUi {
    pub backend: Backend,
    pub egui_ctx: egui::Context,
    pub data_dir: PathBuf,

    pub live_store: ArchiveStore,
    pub demo_store: ArchiveStore,
    pub demo_engine: Option<DemoEngine>,

    pub link: LinkStatus,
    pub stack: Vec<Screen>,
    pub main_tab: MainTab,
    pub filter: ChatFilter,
    pub search: String,
    pub show_search: bool,
    pub pending_actions: Vec<UiAction>,

    pub composer: String,
    pub reply_target: Option<ReplyTarget>,
    pub edit_target: Option<(String, String)>,
    pub selected_msg: Option<(ChatId, String)>,
    pub chat_menu: Option<ChatId>,
    pub forward_for: Option<(ChatId, String)>,

    pub attach_menu_open: bool,
    pub attach_path: String,
    pub attach_caption: String,

    pub drafts: HashMap<ChatId, String>,
    pub presence: HashMap<String, (bool, Option<i64>)>,
    pub typing: HashMap<ChatId, (String, bool, bool, Instant)>,

    pub me_jid: Option<String>,
    pub me_lid: Option<String>,
    pub me_push_name: String,

    pub textures: HashMap<String, TextureHandle>,
    pub loading_media: HashSet<String>,

    pub new_chat_phone: String,
    pub phone_input: String,
    pub welcome_qr_tab: bool,

    pub settings: AppSettings,
    pub settings_path: PathBuf,
    pub lock_unlocked: bool,
    pub lock_input: String,
    pub lock_error: bool,
    pub show_proxy_input: bool,
    pub proxy_input: String,
    pub show_set_pin: bool,
    pub pin_input: String,
    pub pin_confirm: String,
    pub confirm_logout: bool,

    pub toast: Option<(String, Instant)>,
    pub last_foreground: bool,
    pub last_system_dark: bool,
}

impl AndroidAppUi {
    pub fn new(cc: &eframe::CreationContext<'_>, data_dir: PathBuf) -> Self {
        crate::init_logging();
        install_fonts(&cc.egui_ctx);
        let settings_path = data_dir.join("settings.json");
        let settings = AppSettings::load(&settings_path);
        apply_theme(&cc.egui_ctx, settings.theme, settings.font_scale_percent);
        let last_system_dark = cc.egui_ctx.system_theme().unwrap_or(egui::Theme::Dark) == egui::Theme::Dark;
        let proxy_input = settings.proxy.clone();
        let lock_unlocked = settings.lock_hash.is_none();

        let mut demo_store = ArchiveStore::in_memory();
        seed_demo(&mut demo_store, "en");

        let backend = Backend::spawn(data_dir.clone(), cc.egui_ctx.clone());

        Self {
            backend,
            egui_ctx: cc.egui_ctx.clone(),
            data_dir,
            live_store: ArchiveStore::in_memory(),
            demo_store,
            demo_engine: None,
            link: LinkStatus::Starting,
            stack: vec![Screen::Main],
            main_tab: MainTab::Chats,
            filter: ChatFilter::All,
            search: String::new(),
            show_search: false,
            pending_actions: Vec::new(),
            composer: String::new(),
            reply_target: None,
            edit_target: None,
            selected_msg: None,
            chat_menu: None,
            forward_for: None,
            attach_menu_open: false,
            attach_path: String::new(),
            attach_caption: String::new(),
            drafts: HashMap::new(),
            presence: HashMap::new(),
            typing: HashMap::new(),
            me_jid: None,
            me_lid: None,
            me_push_name: "You".into(),
            textures: HashMap::new(),
            loading_media: HashSet::new(),
            new_chat_phone: String::new(),
            phone_input: String::new(),
            welcome_qr_tab: true,
            settings,
            settings_path,
            lock_unlocked,
            lock_input: String::new(),
            lock_error: false,
            show_proxy_input: false,
            proxy_input,
            show_set_pin: false,
            pin_input: String::new(),
            pin_confirm: String::new(),
            confirm_logout: false,
            toast: None,
            last_foreground: true,
            last_system_dark,
        }
    }

    pub fn is_demo(&self) -> bool {
        self.demo_engine.is_some()
    }

    pub fn active_store(&self) -> &ArchiveStore {
        if self.is_demo() {
            &self.demo_store
        } else {
            &self.live_store
        }
    }

    pub fn active_store_mut(&mut self) -> &mut ArchiveStore {
        if self.is_demo() {
            &mut self.demo_store
        } else {
            &mut self.live_store
        }
    }

    pub fn locale(&self) -> Locale {
        self.settings.locale
    }

    pub fn tr(&self, msgid: &'static str) -> std::borrow::Cow<'static, str> {
        gettext(self.locale(), msgid)
    }

    pub fn palette(&self) -> Palette {
        let dark = match self.settings.theme {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => self.last_system_dark,
        };
        Palette::new(dark)
    }

    pub fn send_cmd(&self, cmd: Command) {
        if !self.is_demo() {
            self.backend.send(cmd);
        }
    }

    pub fn show_toast(&mut self, msg: String) {
        self.toast = Some((msg, Instant::now()));
    }

    pub fn current_screen(&self) -> Screen {
        self.stack.last().cloned().unwrap_or(Screen::Main)
    }

    pub fn navigate_to(&mut self, screen: Screen) {
        self.stack.push(screen);
        self.selected_msg = None;
        self.chat_menu = None;
        self.attach_menu_open = false;
    }

    pub fn navigate_back(&mut self) -> bool {
        if self.chat_menu.is_some() {
            self.chat_menu = None;
            return true;
        }
        if self.selected_msg.is_some() {
            self.selected_msg = None;
            return true;
        }
        if self.forward_for.is_some() {
            self.forward_for = None;
            return true;
        }
        if self.attach_menu_open {
            self.attach_menu_open = false;
            return true;
        }
        if self.stack.len() > 1 {
            if let Screen::Conversation(chat) = self.current_screen() {
                self.save_draft_for(&chat);
            }
            self.stack.pop();
            self.selected_msg = None;
            self.reply_target = None;
            self.edit_target = None;
            self.composer.clear();
            return true;
        }
        if !self.search.is_empty() || self.show_search {
            self.search.clear();
            self.show_search = false;
            return true;
        }
        if self.main_tab != MainTab::Chats {
            self.main_tab = MainTab::Chats;
            return true;
        }
        false
    }

    fn save_draft_for(&mut self, chat: &str) {
        let text = self.composer.trim().to_owned();
        self.drafts.insert(chat.to_owned(), text.clone());
        self.active_store_mut().set_draft(chat, &text);
        if !self.is_demo() {
            self.backend.send(Command::SetDraft { chat: chat.to_owned(), text });
        }
    }

    pub fn open_conversation(&mut self, chat: ChatId) {
        if matches!(self.current_screen(), Screen::Conversation(ref c) if c == &chat) {
            return;
        }
        if let Screen::Conversation(prev) = self.current_screen() {
            self.save_draft_for(&prev);
        }
        self.composer = self
            .active_store()
            .data
            .drafts
            .get(&chat)
            .cloned()
            .or_else(|| self.drafts.get(&chat).cloned())
            .unwrap_or_default();
        self.reply_target = None;
        self.edit_target = None;
        self.selected_msg = None;
        self.chat_menu = None;
        self.attach_menu_open = false;

        self.active_store_mut().mark_chat_read(&chat);
        if !self.is_demo() {
            self.backend.send(Command::MarkRead { chat: chat.clone() });
            self.backend.send(Command::OpenChat { chat: chat.clone() });
        }
        self.navigate_to(Screen::Conversation(chat));
    }

    pub fn set_proxy_ui(&mut self, proxy: String) {
        self.settings.proxy = proxy.clone();
        let _ = self.settings.save(&self.settings_path);
        if !self.is_demo() {
            self.backend.send(Command::SetProxy { proxy });
        }
    }

    pub fn enter_demo_mode(&mut self) {
        if self.is_demo() {
            return;
        }
        self.demo_store = ArchiveStore::in_memory();
        let loc = self.locale();
        seed_demo(&mut self.demo_store, loc.label());
        self.demo_engine = Some(DemoEngine::new(&self.demo_store));
        self.stack = vec![Screen::Main];
        self.main_tab = MainTab::Chats;
        self.search.clear();
        self.composer.clear();
        self.reply_target = None;
        self.edit_target = None;
        self.show_toast("Demo mode — explore freely; your real account is untouched".into());
    }

    pub fn exit_demo_mode(&mut self) {
        if !self.is_demo() {
            return;
        }
        self.demo_engine = None;
        self.stack = vec![Screen::Main];
        self.main_tab = MainTab::Chats;
        self.composer.clear();
        self.reply_target = None;
        self.edit_target = None;
        self.show_toast("Exited demo mode".into());
    }

    pub fn apply_backend_event(&mut self, ev: Event) {
        match ev {
            Event::Link(status) => {
                if matches!(status, LinkStatus::LoggedOut) {
                    self.live_store.data = Default::default();
                }
                self.link = status;
            }
            Event::StoreSnapshot { chats, messages_by_chat, drafts } => {
                self.live_store.data.chats.clear();
                self.live_store.data.messages.clear();
                for c in chats {
                    self.live_store.data.chats.insert(c.id.clone(), c);
                }
                for (chat, msgs) in messages_by_chat {
                    for m in msgs {
                        self.live_store.insert_message(m, false);
                    }
                }
                self.drafts.extend(drafts);
            }
            Event::ChatUpsert(chat) => {
                let open = matches!(self.current_screen(), Screen::Conversation(ref id) if id == &chat.id);
                let mut c = chat;
                if open {
                    c.unread = 0;
                }
                self.live_store.data.chats.insert(c.id.clone(), c);
            }
            Event::OpenChatMessages { chat, messages } => {
                self.live_store.data.messages.insert(chat.clone(), messages);
                self.live_store.recompute_chat_summary(&chat);
            }
            Event::MessageUpsert(m) => {
                self.live_store.insert_message(m, false);
            }
            Event::MessageRevoked { chat, target_id } => {
                self.live_store.apply_revoke(&chat, &target_id);
                self.live_store.recompute_chat_summary(&chat);
            }
            Event::MessageEdited { chat, target_id, text } => {
                self.live_store.apply_edit(&chat, &target_id, text);
                self.live_store.recompute_chat_summary(&chat);
            }
            Event::MessagesRead { chat, ids } => {
                self.live_store.mark_delivery(&chat, &ids, Delivery::Read);
            }
            Event::Delivery { chat, ids, status } => {
                self.live_store.mark_delivery(&chat, &ids, status);
            }
            Event::ChatDeleted { chat } => {
                self.live_store.delete_chat(&chat);
                if matches!(self.current_screen(), Screen::Conversation(ref id) if id == &chat) {
                    self.stack.pop();
                }
            }
            Event::ChatCleared { chat } => {
                self.live_store.clear_chat(&chat);
            }
            Event::Typing { chat, sender, typing, recording } => {
                if typing || recording {
                    self.typing.insert(chat, (sender, typing, recording, Instant::now()));
                } else {
                    self.typing.remove(&chat);
                }
            }
            Event::Presence { jid, online, last_seen } => {
                self.presence.insert(jid, (online, last_seen));
            }
            Event::Contacts(contacts) => {
                for c in contacts {
                    if let Some(chat) = self.live_store.data.chats.get_mut(&c.jid) {
                        if let Some(name) = c.display_name() {
                            chat.name = name;
                        }
                    }
                }
            }
            Event::MeInfo { jid, lid, push_name } => {
                self.me_jid = jid;
                self.me_lid = lid;
                self.me_push_name = push_name;
            }
            Event::GroupInfo { .. } => {}
            Event::MediaReady { chat, msg_id, path, bytes } => {
                self.loading_media.remove(&msg_id);
                if let Some(b) = bytes {
                    self.load_image_bytes_for_key(&format!("path:{}", path.display()), &b);
                }
                if let Some(m) = self.live_store.find_message_mut(&chat, &msg_id) {
                    match &mut m.content {
                        crate::model::Content::Image(i)
                        | crate::model::Content::Video(i)
                        | crate::model::Content::Document(i)
                        | crate::model::Content::Sticker(i) => {
                            i.local_path = Some(path.to_string_lossy().into_owned());
                        }
                        _ => {}
                    }
                }
            }
            Event::MediaFailed { msg_id, error, .. } => {
                self.loading_media.remove(&msg_id);
                self.show_toast(format!("Media download failed: {error}"));
            }
            Event::DraftSaved { chat, text } => {
                self.drafts.insert(chat, text);
            }
            Event::Toast(msg) => self.show_toast(msg),
        }
    }

    fn load_image_bytes_for_key(&mut self, key: &str, bytes: &[u8]) {
        if self.textures.contains_key(key) {
            return;
        }
        if let Ok(img) = image::load_from_memory(bytes) {
            let thumb = img.thumbnail(1280, 1280);
            let rgba = thumb.to_rgba8();
            let ci = egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            );
            let tex = self.egui_ctx.load_texture(key.to_owned(), ci, egui::TextureOptions::LINEAR);
            self.textures.insert(key.to_owned(), tex);
        }
    }

    pub fn ensure_media_texture(&mut self, key: &str) -> Option<TextureHandle> {
        if let Some(t) = self.textures.get(key) {
            return Some(t.clone());
        }
        if let Some(rest) = key.strip_prefix("demo:") {
            if let Some(bytes) = demo_photo_bytes(rest) {
                self.load_image_bytes_for_key(key, bytes);
            }
            return self.textures.get(key).cloned();
        }
        if let Some(path) = key.strip_prefix("path:") {
            if Path::new(path).exists() {
                if let Ok(bytes) = std::fs::read(path) {
                    self.load_image_bytes_for_key(key, &bytes);
                }
            }
            return self.textures.get(key).cloned();
        }
        None
    }

    pub fn apply_action(&mut self, action: UiAction) {
        match action {
            UiAction::OpenChat(chat) => self.open_conversation(chat),
            UiAction::Back => {
                self.navigate_back();
            }
            UiAction::SwitchTab(tab) => {
                self.main_tab = tab;
                self.search.clear();
            }
            UiAction::SetFilter(f) => self.filter = f,
            UiAction::SendComposer => self.submit_composer(),
            UiAction::SetReaction { chat, msg_id, emoji } => {
                if self.is_demo() {
                    if let Some(m) = self.demo_store.find_message_mut(&chat, &msg_id) {
                        m.toggle_reaction(&emoji);
                    }
                } else {
                    self.backend.send(Command::SendReaction { chat: chat.clone(), msg_id: msg_id.clone(), emoji: emoji.clone() });
                    if let Some(m) = self.live_store.find_message_mut(&chat, &msg_id) {
                        m.toggle_reaction(&emoji);
                    }
                }
                self.selected_msg = None;
            }
            UiAction::BeginReply(m) => {
                self.edit_target = None;
                self.reply_target = Some(ReplyTarget {
                    id: m.id,
                    sender: m.sender,
                    sender_name: m.sender_name,
                    summary: m.content.summary(),
                });
                self.selected_msg = None;
            }
            UiAction::BeginEdit(m) => {
                self.reply_target = None;
                let initial = m.content.text_body().unwrap_or("").to_owned();
                self.edit_target = Some((m.id, initial.clone()));
                self.composer = initial;
                self.selected_msg = None;
            }
            UiAction::StarMessage { chat, msg_id } => {
                if self.is_demo() {
                    self.demo_store.toggle_star(&chat, &msg_id);
                } else {
                    self.backend.send(Command::ToggleStar { chat: chat.clone(), msg_id: msg_id.clone() });
                    self.live_store.toggle_star(&chat, &msg_id);
                }
                self.selected_msg = None;
            }
            UiAction::ForwardTo { from_chat, msg_id, to_chat } => {
                if self.is_demo() {
                    if let Some(o) = self.demo_store.find_message(&from_chat, &msg_id).cloned() {
                        let ts = DemoEngine::now_ts();
                        let m = Message {
                            id: format!("demo-fwd-{ts}-{}", self.demo_store.messages(&to_chat).len()),
                            chat: to_chat.clone(),
                            sender: "me".into(),
                            sender_name: None,
                            from_me: true,
                            timestamp: ts,
                            content: o.content,
                            status: Delivery::Sent,
                            quoted: None,
                            reactions: Vec::new(),
                            edited: false,
                            starred: false,
                            forwarded: true,
                        };
                        self.demo_store.ensure_chat(&to_chat, None, None);
                        self.demo_store.insert_message(m, false);
                    }
                } else {
                    self.backend.send(Command::ForwardMessage { from_chat, msg_id, to_chat });
                }
                self.forward_for = None;
                self.selected_msg = None;
            }
            UiAction::DeleteForEveryone { chat, msg_id } => {
                if self.is_demo() {
                    self.demo_store.apply_revoke(&chat, &msg_id);
                    self.demo_store.recompute_chat_summary(&chat);
                } else {
                    self.backend.send(Command::RevokeMessage { chat, msg_id });
                }
                self.selected_msg = None;
            }
            UiAction::DeleteForMe { chat, msg_id } => {
                if let Some(vec) = self.active_store_mut().data.messages.get_mut(&chat) {
                    vec.retain(|m| m.id != msg_id);
                }
                self.active_store_mut().recompute_chat_summary(&chat);
                self.selected_msg = None;
            }
            UiAction::DownloadMedia { chat, msg_id } => {
                if self.is_demo() {
                    self.show_toast("Demo photos are bundled — no download needed".into());
                } else {
                    self.loading_media.insert(msg_id.clone());
                    self.backend.send(Command::DownloadMedia { chat, msg_id });
                }
            }
            UiAction::ChatPinToggle(chat) => {
                let cur = self.active_store().data.chats.get(&chat).map(|c| c.pinned).unwrap_or(false);
                self.active_store_mut().set_chat_flag(&chat, Some(!cur), None, None);
                if !self.is_demo() {
                    self.backend.send(Command::SetChatFlags { chat, pin: Some(!cur), mute: None, archive: None });
                }
                self.chat_menu = None;
            }
            UiAction::ChatMuteToggle(chat) => {
                let cur = self.active_store().data.chats.get(&chat).map(|c| c.muted).unwrap_or(false);
                self.active_store_mut().set_chat_flag(&chat, None, Some(!cur), None);
                if !self.is_demo() {
                    self.backend.send(Command::SetChatFlags { chat, pin: None, mute: Some(!cur), archive: None });
                }
                self.chat_menu = None;
            }
            UiAction::ChatArchiveToggle(chat) => {
                let cur = self.active_store().data.chats.get(&chat).map(|c| c.archived).unwrap_or(false);
                self.active_store_mut().set_chat_flag(&chat, None, None, Some(!cur));
                if !self.is_demo() {
                    self.backend.send(Command::SetChatFlags { chat, pin: None, mute: None, archive: Some(!cur) });
                }
                self.chat_menu = None;
            }
            UiAction::ChatClear(chat) => {
                self.active_store_mut().clear_chat(&chat);
                if !self.is_demo() {
                    self.backend.send(Command::ClearChat { chat });
                }
                self.chat_menu = None;
            }
            UiAction::ChatDelete(chat) => {
                self.active_store_mut().delete_chat(&chat);
                if !self.is_demo() {
                    self.backend.send(Command::DeleteChat { chat: chat.clone() });
                }
                self.chat_menu = None;
                if matches!(self.current_screen(), Screen::Conversation(ref c) if c == &chat) {
                    self.stack.pop();
                }
            }
            UiAction::MarkChatUnread(chat) => {
                self.active_store_mut().set_chat_unread(&chat, 1);
                self.chat_menu = None;
            }
            UiAction::SelectMessage(chat, msg) => self.selected_msg = Some((chat, msg)),
            UiAction::DismissSelection => self.selected_msg = None,
            UiAction::DismissChatMenu => self.chat_menu = None,
            UiAction::OpenChatMenu(chat) => self.chat_menu = Some(chat),
            UiAction::OpenScreen(screen) => self.navigate_to(screen),
            UiAction::OpenChatInfo => {
                if let Screen::Conversation(chat) = self.current_screen() {
                    self.navigate_to(Screen::ChatInfo(chat));
                }
            }
            UiAction::LinkWithPhone(phone) => {
                let digits = crate::backend::sanitize_phone_digits(&phone);
                if !self.is_demo() {
                    self.backend.send(Command::LinkWithPhone { phone_digits: digits });
                }
            }
            UiAction::SwitchWelcomeTab(qr) => self.welcome_qr_tab = qr,
            UiAction::CancelPair => {
                if !self.is_demo() {
                    self.backend.send(Command::CancelPair);
                }
            }
            UiAction::Reconnect => {
                if !self.is_demo() {
                    self.backend.send(Command::Reconnect);
                }
            }
            UiAction::LogoutRequest => self.confirm_logout = true,
            UiAction::LogoutCancel => self.confirm_logout = false,
            UiAction::LogoutConfirm => {
                self.confirm_logout = false;
                self.demo_engine = None;
                self.backend.send(Command::Logout);
                self.stack = vec![Screen::Main];
                self.main_tab = MainTab::Chats;
            }
            UiAction::EnterDemo => self.enter_demo_mode(),
            UiAction::ExitDemo => self.exit_demo_mode(),
            UiAction::SetTheme(t) => {
                self.settings.theme = t;
                let _ = self.settings.save(&self.settings_path);
            }
            UiAction::SetLocale(l) => {
                self.settings.locale = l;
                let _ = self.settings.save(&self.settings_path);
            }
            UiAction::SaveProxy(p) => {
                self.proxy_input = p.clone();
                self.set_proxy_ui(p);
            }
            UiAction::SetPin(pin) => {
                if self.settings.set_pin(&pin).is_ok() {
                    let _ = self.settings.save(&self.settings_path);
                    self.lock_unlocked = true;
                    self.show_set_pin = false;
                    self.pin_input.clear();
                    self.pin_confirm.clear();
                    self.show_toast("App lock enabled".into());
                } else {
                    self.show_toast("PIN must be 4 to 16 digits".into());
                }
            }
            UiAction::ClearPin => {
                self.settings.lock_hash = None;
                let _ = self.settings.save(&self.settings_path);
                self.show_toast("App lock disabled".into());
            }
            UiAction::UnlockPin(pin) => {
                if self.settings.verify_pin(&pin) {
                    self.lock_unlocked = true;
                    self.lock_input.clear();
                    self.lock_error = false;
                } else {
                    self.lock_error = true;
                    self.lock_input.clear();
                }
            }
            UiAction::SetFontScale(p) => {
                self.settings.font_scale_percent = p;
                let _ = self.settings.save(&self.settings_path);
            }
            UiAction::SendImageFromPath { chat, path, caption } => {
                if self.is_demo() {
                    if std::fs::read(&path).is_ok() {
                        let ts = DemoEngine::now_ts();
                        let m = Message {
                            id: format!("demo-local-img-{ts}"),
                            chat: chat.clone(),
                            sender: "me".into(),
                            sender_name: None,
                            from_me: true,
                            timestamp: ts,
                            content: crate::model::Content::Image(crate::model::MediaInfo {
                                mimetype: Some("image/jpeg".into()),
                                caption: if caption.is_empty() { None } else { Some(caption) },
                                local_path: Some(path),
                                ..Default::default()
                            }),
                            status: Delivery::Read,
                            quoted: None,
                            reactions: Vec::new(),
                            edited: false,
                            starred: false,
                            forwarded: false,
                        };
                        self.demo_store.insert_message(m, false);
                    } else {
                        self.show_toast("Could not read image file on device — try a sample photo".into());
                    }
                } else {
                    self.backend.send(Command::SendImagePath { chat, path: PathBuf::from(path), caption });
                }
                self.attach_menu_open = false;
                self.attach_path.clear();
                self.attach_caption.clear();
            }
            UiAction::SendSamplePhoto { chat, asset, caption } => {
                if self.is_demo() {
                    let ts = DemoEngine::now_ts();
                    let m = Message {
                        id: format!("demo-img-{ts}"),
                        chat: chat.clone(),
                        sender: "me".into(),
                        sender_name: None,
                        from_me: true,
                        timestamp: ts,
                        content: crate::model::Content::Image(crate::model::MediaInfo {
                            mimetype: Some("image/jpeg".into()),
                            caption: if caption.is_empty() { None } else { Some(caption) },
                            demo_asset: Some(asset),
                            ..Default::default()
                        }),
                        status: Delivery::Read,
                        quoted: None,
                        reactions: Vec::new(),
                        edited: false,
                        starred: false,
                        forwarded: false,
                    };
                    self.demo_store.insert_message(m, false);
                } else if let Some(bytes) = demo_photo_bytes(&asset) {
                    self.backend.send(Command::SendImageBytes {
                        chat,
                        bytes: bytes.to_vec(),
                        file_name: asset,
                        caption,
                    });
                }
                self.attach_menu_open = false;
                self.attach_caption.clear();
            }
            UiAction::SendDocumentFromPath { chat, path, caption } => {
                if !self.is_demo() {
                    self.backend.send(Command::SendDocumentPath { chat, path: PathBuf::from(path), caption });
                } else {
                    self.show_toast("Exit demo mode to send documents over WhatsApp".into());
                }
                self.attach_menu_open = false;
                self.attach_path.clear();
                self.attach_caption.clear();
            }
            UiAction::StartChatByPhone(phone) => {
                let digits = crate::backend::sanitize_phone_digits(&phone);
                if digits.len() < 6 {
                    self.show_toast("Enter full number with country code".into());
                    return;
                }
                let jid = format!("{digits}@s.whatsapp.net");
                self.active_store_mut().ensure_chat(&jid, Some(&format!("+{digits}")), Some(false));
                if !self.is_demo() {
                    self.backend.send(Command::OpenChat { chat: jid.clone() });
                }
                self.new_chat_phone.clear();
                self.stack.truncate(1);
                self.open_conversation(jid);
            }
            UiAction::TypingHint(chat, active) => {
                if !self.is_demo() {
                    self.backend.send(Command::Typing { chat, active });
                }
            }
            UiAction::DismissToast => self.toast = None,
            UiAction::ToggleAttachMenu => self.attach_menu_open = !self.attach_menu_open,
        }
    }

    fn submit_composer(&mut self) {
        let Some(chat) = (match self.current_screen() {
            Screen::Conversation(c) => Some(c),
            _ => None,
        }) else {
            return;
        };
        let text = self.composer.trim().to_owned();
        if text.is_empty() {
            return;
        }

        if let Some((msg_id, _)) = self.edit_target.take() {
            self.composer.clear();
            if self.is_demo() {
                self.demo_store.apply_edit(&chat, &msg_id, text);
                self.demo_store.recompute_chat_summary(&chat);
            } else {
                self.backend.send(Command::EditMessage { chat, msg_id, text });
            }
            return;
        }

        let quote = self.reply_target.take();
        self.composer.clear();
        if !self.is_demo() {
            self.backend.send(Command::Typing { chat: chat.clone(), active: false });
        }

        if let Some(engine) = self.demo_engine.as_mut() {
            engine.send_text(&mut self.demo_store, chat, text, quote);
        } else {
            self.backend.send(Command::SendText { chat, text, quote });
        }
    }

    fn draw_lock_screen(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette();
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, pal.bg);
        let center_x = rect.center().x;
        let mut unlock = false;
        ui.vertical_centered(|ui| {
            ui.add_space(rect.height() * 0.2);
            ui.allocate_ui(egui::vec2(100.0, 100.0), |ui| {
                paint_logo(ui, egui::Pos2::new(center_x, ui.max_rect().center().y), 46.0);
            });
            ui.add_space(16.0);
            ui.label(egui::RichText::new(self.tr("App lock").into_owned()).size(24.0).color(pal.text));
            ui.add_space(8.0);
            ui.label(egui::RichText::new(self.tr("Enter your PIN to unlock ZapFast").into_owned()).size(14.0).color(pal.text_muted));
            ui.add_space(20.0);
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.lock_input)
                    .password(true)
                    .desired_width(220.0)
                    .font(egui::FontId::proportional(24.0))
                    .horizontal_align(egui::Align::Center)
                    .hint_text("••••"),
            );
            let _ = resp;
            if self.lock_error {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(self.tr("Incorrect PIN. Try again.").into_owned()).color(Color32::from_rgb(0xEF, 0x44, 0x44)));
            }
            ui.add_space(16.0);
            if ui
                .add(egui::Button::new(egui::RichText::new(self.tr("Unlock").into_owned()).color(Color32::WHITE).size(16.0)).fill(theme::BRAND).min_size(egui::vec2(200.0, 46.0)))
                .clicked()
            {
                unlock = true;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                unlock = true;
            }
        });
        if unlock {
            self.apply_action(UiAction::UnlockPin(self.lock_input.clone()));
        }
    }

    pub(crate) fn draw_overlays(&mut self, ctx: &egui::Context) {
        self.draw_chat_menu(ctx);
        self.draw_message_sheet(ctx);
        self.draw_forward_picker(ctx);
        self.draw_logout_confirm(ctx);

        if let Some((msg, at)) = self.toast.clone() {
            if at.elapsed() > Duration::from_secs(4) {
                self.toast = None;
            } else {
                egui::Area::new(egui::Id::new("zapfast-toast"))
                    .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -96.0))
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::default()
                            .fill(Color32::from_rgb(0x1F, 0x2C, 0x34))
                            .corner_radius(egui::CornerRadius::same(20))
                            .inner_margin(egui::Margin::symmetric(16, 10))
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(msg).color(Color32::WHITE).size(13.5));
                            });
                    });
            }
        }
    }

    fn draw_chat_menu(&mut self, ctx: &egui::Context) {
        let Some(chat_id) = self.chat_menu.clone() else { return; };
        let Some(chat) = self.active_store().data.chats.get(&chat_id).cloned() else {
            self.chat_menu = None;
            return;
        };
        let pal = self.palette();
        egui::Window::new(&chat.name)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .max_width(320.0)
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    let btn = |ui: &mut egui::Ui, label: String, act: UiAction, pending: &mut Vec<UiAction>| {
                        if ui.add(egui::Button::new(label).min_size(egui::vec2(ui.available_width(), 38.0))).clicked() {
                            pending.push(act);
                        }
                    };
                    btn(ui, if chat.pinned { self.tr("Unpin chat").into_owned() } else { self.tr("Pin chat").into_owned() }, UiAction::ChatPinToggle(chat.id.clone()), &mut self.pending_actions);
                    btn(ui, if chat.muted { self.tr("Unmute notifications").into_owned() } else { self.tr("Mute notifications").into_owned() }, UiAction::ChatMuteToggle(chat.id.clone()), &mut self.pending_actions);
                    btn(ui, if chat.archived { self.tr("Unarchive chat").into_owned() } else { self.tr("Archive chat").into_owned() }, UiAction::ChatArchiveToggle(chat.id.clone()), &mut self.pending_actions);
                    btn(ui, self.tr("Mark as unread").into_owned(), UiAction::MarkChatUnread(chat.id.clone()), &mut self.pending_actions);
                    btn(ui, self.tr("Clear chat").into_owned(), UiAction::ChatClear(chat.id.clone()), &mut self.pending_actions);
                    btn(ui, self.tr("Delete chat").into_owned(), UiAction::ChatDelete(chat.id.clone()), &mut self.pending_actions);
                    ui.add_space(6.0);
                    ui.colored_label(pal.text_muted, self.tr("Long-press or right-click a chat for options").into_owned());
                    if ui.button(self.tr("Close").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::DismissChatMenu);
                    }
                });
            });
    }

    fn draw_message_sheet(&mut self, ctx: &egui::Context) {
        let Some((chat_id, msg_id)) = self.selected_msg.clone() else { return; };
        let Some(m) = self.active_store().find_message(&chat_id, &msg_id).cloned() else {
            self.selected_msg = None;
            return;
        };
        let pal = self.palette();
        egui::Window::new(self.tr("Message").into_owned())
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .max_width(360.0)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(m.content.summary()).size(14.0).color(pal.text));
                ui.add_space(4.0);
                ui.colored_label(pal.text_muted, format!("{} · {}", theme::format_full_time(m.timestamp), if m.edited { self.tr("Edited").into_owned() } else { String::new() }));
                ui.add_space(10.0);

                // Emoji reaction row.
                ui.horizontal_wrapped(|ui| {
                    for emoji in ["❤️", "👍", "😂", "😮", "😢", "🙏", "🔥"] {
                        if ui.add(egui::Button::new(egui::RichText::new(emoji).size(22.0)).frame(false)).clicked() {
                            self.pending_actions.push(UiAction::SetReaction {
                                chat: chat_id.clone(),
                                msg_id: msg_id.clone(),
                                emoji: emoji.to_owned(),
                            });
                        }
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(self.tr("Reply").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::BeginReply(m.clone()));
                    }
                    if m.content.text_body().is_some() && !matches!(m.content, crate::model::Content::Revoked) {
                        if ui.button(self.tr("Copy").into_owned()).clicked() {
                            ctx.copy_text(m.content.summary());
                            self.pending_actions.push(UiAction::DismissSelection);
                        }
                    }
                    if m.content.text_body().is_some() && m.from_me && !matches!(m.content, crate::model::Content::Revoked) {
                        if ui.button(self.tr("Edit").into_owned()).clicked() {
                            self.pending_actions.push(UiAction::BeginEdit(m.clone()));
                        }
                    }
                    if ui.button(self.tr("Forward").into_owned()).clicked() {
                        self.forward_for = Some((chat_id.clone(), msg_id.clone()));
                        self.selected_msg = None;
                    }
                    if ui.button(if m.starred { self.tr("Unstar").into_owned() } else { self.tr("Star").into_owned() }).clicked() {
                        self.pending_actions.push(UiAction::StarMessage { chat: chat_id.clone(), msg_id: msg_id.clone() });
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if m.from_me && !matches!(m.content, crate::model::Content::Revoked) {
                        if ui.add(egui::Button::new(self.tr("Delete for everyone").into_owned()).stroke(egui::Stroke::new(1.0, Color32::from_rgb(0xEF, 0x44, 0x44)))).clicked() {
                            self.pending_actions.push(UiAction::DeleteForEveryone { chat: chat_id.clone(), msg_id: msg_id.clone() });
                        }
                    }
                    if ui.button(self.tr("Delete for me").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::DeleteForMe { chat: chat_id.clone(), msg_id: msg_id.clone() });
                    }
                    if ui.button(self.tr("Cancel").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::DismissSelection);
                    }
                });
            });
    }

    fn draw_forward_picker(&mut self, ctx: &egui::Context) {
        let Some((from_chat, msg_id)) = self.forward_for.clone() else { return; };
        let chats = self.active_store().filtered_chats(ChatFilter::All, "");
        egui::Window::new(self.tr("Forward to…").into_owned())
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .max_width(360.0)
            .max_height(420.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    for c in chats.iter().take(60) {
                        if ui.add(egui::Button::new(&c.name).min_size(egui::vec2(ui.available_width(), 38.0))).clicked() {
                            self.pending_actions.push(UiAction::ForwardTo {
                                from_chat: from_chat.clone(),
                                msg_id: msg_id.clone(),
                                to_chat: c.id.clone(),
                            });
                        }
                    }
                });
                if ui.button(self.tr("Cancel").into_owned()).clicked() {
                    self.forward_for = None;
                }
            });
    }

    fn draw_logout_confirm(&mut self, ctx: &egui::Context) {
        if !self.confirm_logout {
            return;
        }
        egui::Window::new(self.tr("Log out?").into_owned())
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .max_width(340.0)
            .show(ctx, |ui| {
                ui.label(self.tr("Your WhatsApp session will be unlinked from this device. Chats and linking QR will need to be set up again.").into_owned());
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui.button(self.tr("Cancel").into_owned()).clicked() {
                        self.pending_actions.push(UiAction::LogoutCancel);
                    }
                    if ui.add(egui::Button::new(self.tr("Log out").into_owned()).fill(Color32::from_rgb(0xC0, 0x39, 0x2B))).clicked() {
                        self.pending_actions.push(UiAction::LogoutConfirm);
                    }
                });
            });
    }

    fn handle_logic(&mut self, ctx: &egui::Context) {
        // Theme sync.
        let sys_dark = ctx.system_theme().unwrap_or(egui::Theme::Dark) == egui::Theme::Dark;
        self.last_system_dark = sys_dark;
        apply_theme(ctx, self.settings.theme, self.settings.font_scale_percent);

        // Drain worker events.
        let events = self.backend.drain_events();
        for e in events {
            self.apply_backend_event(e);
        }

        // Foreground/background reporting -> presence available/unavailable (push notifications on phone!).
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if focused != self.last_foreground {
            self.last_foreground = focused;
            if !self.is_demo() {
                self.backend.send(Command::SetForeground { foreground: focused });
            }
        }

        // Advance demo timers if active.
        if self.is_demo() {
            let open_chat = match self.current_screen() {
                Screen::Conversation(c) => Some(c),
                _ => None,
            };
            let mut typing_map = std::mem::take(&mut self.typing);
            if let Some(engine) = self.demo_engine.as_mut() {
                engine.tick(&mut self.demo_store, open_chat.as_deref(), &mut typing_map);
            }
            self.typing = typing_map;
        }

        // Expire stale typing indicators after 12s of silence.
        let now = Instant::now();
        self.typing.retain(|_, (_, _, _, t)| now.duration_since(*t) < Duration::from_secs(12));

        // Android Back button arrives as close_requested from NativeActivity.
        if ctx.input(|i| i.viewport().close_requested()) {
            if !self.lock_unlocked {
                // Keep lock screen if user backs out; allow Activity close from lock screen.
            } else if self.navigate_back() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }

        // Request periodic repaints only when transient timers are visible.
        let transient = matches!(self.link, LinkStatus::QrReady { .. } | LinkStatus::PairCodeReady { .. })
            || self.toast.is_some()
            || !self.typing.is_empty()
            || self.demo_engine.as_ref().is_some_and(|e| e.has_pending());
        if transient {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

impl eframe::App for AndroidAppUi {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Ensure theme matches even when `logic` wasn't run before first `ui` on a surface change.
        apply_theme(&ctx, self.settings.theme, self.settings.font_scale_percent);

        if !self.lock_unlocked {
            self.draw_lock_screen(ui);
            self.pending_actions.clear();
            return;
        }

        let screen = self.current_screen();
        // Determine whether welcome screen is needed (only for live, unlinked state on Main tab?).
        let show_welcome = !self.is_demo()
            && matches!(screen, Screen::Main)
            && self.main_tab == MainTab::Chats
            && matches!(
                self.link,
                LinkStatus::Starting
                    | LinkStatus::Unlinked
                    | LinkStatus::QrReady { .. }
                    | LinkStatus::PairCodeReady { .. }
                    | LinkStatus::Pairing
                    | LinkStatus::Connecting
                    | LinkStatus::LoggedOut
                    | LinkStatus::Failed(_)
            )
            && self.live_store.data.chats.is_empty();

        if show_welcome {
            self.draw_welcome(ui);
        } else {
            match screen {
                Screen::Main => self.draw_main(ui),
                Screen::Conversation(chat) => self.draw_conversation(ui, &chat),
                Screen::NewChat => self.draw_new_chat(ui),
                Screen::ChatInfo(chat) => self.draw_chat_info(ui, &chat),
            }
        }

        self.draw_overlays(&ctx);

        let actions = std::mem::take(&mut self.pending_actions);
        for a in actions {
            self.apply_action(a);
        }
    }
}
