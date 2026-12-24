//! Channel bridge between the Android UI thread and the Tokio worker runtime.
//!
//! Mirrors ZapFast's architecture (`src/backend.rs`): the interface never touches
//! protocol internals directly; it sends `Command`s and applies `Event`s.

use std::path::PathBuf;
use std::sync::Arc;

use egui::Context;
use tokio::sync::mpsc;

use crate::model::{Chat, ChatId, Contact, Message, ReplyTarget};

#[derive(Clone, Debug, PartialEq)]
pub enum LinkStatus {
    Starting,
    Unlinked,
    QrReady { code: String, expires_at: i64 },
    PairCodeReady { code: String, phone: String, expires_at: i64 },
    Pairing,
    Connecting,
    Connected,
    Disconnected(String),
    LoggedOut,
    Failed(String),
}

impl LinkStatus {
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected)
    }
}

#[derive(Clone, Debug)]
pub enum Command {
    LinkWithPhone { phone_digits: String },
    CancelPair,
    Logout,
    Reconnect,
    SendText { chat: ChatId, text: String, quote: Option<ReplyTarget> },
    SendReaction { chat: ChatId, msg_id: String, emoji: String },
    EditMessage { chat: ChatId, msg_id: String, text: String },
    RevokeMessage { chat: ChatId, msg_id: String },
    ForwardMessage { from_chat: ChatId, msg_id: String, to_chat: ChatId },
    SendImagePath { chat: ChatId, path: PathBuf, caption: String },
    SendImageBytes { chat: ChatId, bytes: Vec<u8>, file_name: String, caption: String },
    SendDocumentPath { chat: ChatId, path: PathBuf, caption: String },
    DownloadMedia { chat: ChatId, msg_id: String },
    MarkRead { chat: ChatId },
    Typing { chat: ChatId, active: bool },
    SetChatFlags { chat: ChatId, pin: Option<bool>, mute: Option<bool>, archive: Option<bool> },
    ToggleStar { chat: ChatId, msg_id: String },
    OpenChat { chat: ChatId },
    DeleteChat { chat: ChatId },
    ClearChat { chat: ChatId },
    SetForeground { foreground: bool },
    SetProxy { proxy: String },
    SetDraft { chat: ChatId, text: String },
    Shutdown,
}

#[derive(Clone, Debug)]
pub enum Event {
    Link(LinkStatus),
    StoreSnapshot {
        chats: Vec<Chat>,
        messages_by_chat: Vec<(ChatId, Vec<Message>)>,
        drafts: Vec<(ChatId, String)>,
    },
    ChatUpsert(Chat),
    OpenChatMessages { chat: ChatId, messages: Vec<Message> },
    MessageUpsert(Message),
    MessageRevoked { chat: ChatId, target_id: String },
    MessageEdited { chat: ChatId, target_id: String, text: String },
    MessagesRead { chat: ChatId, ids: Vec<String> },
    Delivery { chat: ChatId, ids: Vec<String>, status: crate::model::Delivery },
    ChatDeleted { chat: ChatId },
    ChatCleared { chat: ChatId },
    Typing { chat: ChatId, sender: String, typing: bool, recording: bool },
    Presence { jid: String, online: bool, last_seen: Option<i64> },
    Contacts(Vec<Contact>),
    MeInfo { jid: Option<String>, lid: Option<String>, push_name: String },
    GroupInfo { chat: ChatId, subject: String, description: Option<String>, participants: Vec<String> },
    MediaReady { chat: ChatId, msg_id: String, path: PathBuf, bytes: Option<Vec<u8>> },
    MediaFailed { chat: ChatId, msg_id: String, error: String },
    DraftSaved { chat: ChatId, text: String },
    Toast(String),
}

pub struct Backend {
    pub cmd_tx: mpsc::UnboundedSender<Command>,
    pub event_rx: std::sync::mpsc::Receiver<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub data_dir: PathBuf,
}

impl Backend {
    pub fn spawn(data_dir: PathBuf, egui_ctx: Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let thread_dir = data_dir.clone();
        let thread = std::thread::Builder::new()
            .name("zapfast-wa-worker".to_owned())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .thread_name("zapfast-wa-tokio")
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        let _ = event_tx.send(Event::Link(LinkStatus::Failed(format!(
                            "Could not start async runtime: {err}"
                        ))));
                        return;
                    }
                };
                rt.block_on(crate::worker::run(thread_dir, cmd_rx, event_tx, egui_ctx));
            })
            .expect("spawn WhatsApp worker thread");

        Self {
            cmd_tx,
            event_rx,
            thread: Some(thread),
            data_dir,
        }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn drain_events(&self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(Command::Shutdown);
        if let Some(handle) = self.thread.take() {
            // Give the worker a brief grace period to flush the archive cleanly.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
            while !handle.is_finished() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn format_jid_user(jid: &str) -> String {
    let user = jid.split('@').next().unwrap_or(jid);
    let digits: String = user.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        jid.to_owned()
    } else {
        format!("+{digits}")
    }
}

pub fn sanitize_phone_digits(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect::<String>()
        .trim_start_matches('0')
        .to_owned()
}

/// Extracts the user's phone-number JID from a paired PN JID (`...:device@s.whatsapp.net`).
pub fn pn_base_jid(jid: &whatsapp_rust::Jid) -> String {
    format!("{}@s.whatsapp.net", jid.user_base())
}

#[allow(dead_code)]
fn _assert_jid_type(_: &whatsapp_rust::Jid, _: Arc<()>) {}
