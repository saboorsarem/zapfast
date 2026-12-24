//! Pure-Rust local chat archive with atomic JSON persistence.
//!
//! No C SQLite or SQLCipher needed for the message archive on Android (session
//! credentials use `whatsapp-rust`'s `SqliteStore` linked to Android's OS SQLite).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{Chat, ChatId, Contact, Delivery, Message, is_group_jid};
use crate::settings::atomic_write_json;

pub const MAX_MESSAGES_PER_CHAT: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatFilter {
    All,
    Unread,
    Groups,
    Archived,
    Starred,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ArchiveSnapshot {
    pub chats: BTreeMap<ChatId, Chat>,
    pub messages: BTreeMap<ChatId, Vec<Message>>,
    pub contacts: BTreeMap<String, Contact>,
    pub drafts: BTreeMap<ChatId, String>,
}

pub struct ArchiveStore {
    pub path: Option<PathBuf>,
    pub data: ArchiveSnapshot,
    dirty: bool,
}

impl ArchiveStore {
    pub fn in_memory() -> Self {
        Self {
            path: None,
            data: ArchiveSnapshot::default(),
            dirty: false,
        }
    }

    pub fn open(dir: &Path) -> Self {
        let path = dir.join("archive.json");
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<ArchiveSnapshot>(&s).ok())
            .unwrap_or_default();
        Self {
            path: Some(path),
            data,
            dirty: false,
        }
    }

    pub fn flush(&mut self) -> std::io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(path) = self.path.clone() {
            atomic_write_json(&path, &self.data)?;
            self.dirty = false;
        }
        Ok(())
    }

    pub fn touch_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn ensure_chat(&mut self, id: &str, name_hint: Option<&str>, is_group: Option<bool>) -> &mut Chat {
        self.dirty = true;
        if !self.data.chats.contains_key(id) {
            let is_group = is_group.unwrap_or_else(|| is_group_jid(id));
            let name = name_hint
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| default_chat_name(id, is_group));
            let chat = Chat {
                id: id.to_owned(),
                name,
                is_group,
                pinned: false,
                archived: false,
                muted: false,
                unread: 0,
                last_timestamp: 0,
                last_summary: String::new(),
                last_from_me: false,
                last_status: Delivery::Sent,
                last_message_id: None,
                avatar_tone: tone_for_id(id),
            };
            self.data.chats.insert(id.to_owned(), chat);
        }
        self.data.chats.get_mut(id).expect("chat just inserted")
    }

    pub fn insert_message(&mut self, msg: Message, count_unread: bool) {
        self.dirty = true;
        let chat_id = msg.chat.clone();
        let sender_name = msg.sender_name.clone().filter(|s| !s.is_empty());
        let summary = msg.content.summary();
        let ts = msg.timestamp;
        let from_me = msg.from_me;
        let status = msg.status;
        let id = msg.id.clone();

        // Skip protocol/empty system rows that carry no displayable text.
        if matches!(msg.content, crate::model::Content::System(ref s) if s.is_empty()) {
            return;
        }

        // Guarantee a chat row exists even if a message arrives before chat metadata.
        self.ensure_chat(&chat_id, None, None);

        let vec = self.data.messages.entry(chat_id.clone()).or_default();
        let pos = match vec.binary_search_by(|m| (m.timestamp, &m.id).cmp(&(ts, &id))) {
            Ok(i) => i,
            Err(i) => i,
        };
        let exists = vec.get(pos).is_some_and(|m| m.id == id);

        if !exists {
            if count_unread && !from_me {
                if let Some(chat) = self.data.chats.get_mut(&chat_id) {
                    chat.unread = chat.unread.saturating_add(1);
                }
            }
            vec.insert(pos, msg);
        } else if let Some(existing) = vec.get_mut(pos) {
            // Preserve local-only flags (starred) and reaction state if incoming is bare.
            let starred = existing.starred;
            let reactions = existing.reactions.clone();
            *existing = msg;
            existing.starred = starred;
            if existing.reactions.is_empty() && !reactions.is_empty() {
                existing.reactions = reactions;
            }
        }

        // Enforce per-chat retention bound.
        if vec.len() > MAX_MESSAGES_PER_CHAT {
            let excess = vec.len() - MAX_MESSAGES_PER_CHAT;
            vec.drain(0..excess);
        }

        self.recompute_chat_summary(&chat_id);
        if let Some(chat) = self.data.chats.get_mut(&chat_id) {
            if chat.is_group {
                if let Some(name) = sender_name {
                    // Group title is set separately via metadata; never overwrite with sender name.
                    let _ = name;
                }
            } else if !chat.pinned_name() {
                if let Some(name) = sender_name {
                    if !from_me {
                        chat.name = name;
                    }
                }
            }
        }
    }

    pub fn recompute_chat_summary(&mut self, chat_id: &str) {
        if let Some(last) = self.data.messages.get(chat_id).and_then(|v| v.last()).cloned() {
            if let Some(chat) = self.data.chats.get_mut(chat_id) {
                chat.last_timestamp = last.timestamp;
                chat.last_summary = last.content.summary();
                chat.last_from_me = last.from_me;
                chat.last_status = last.status;
                chat.last_message_id = Some(last.id);
            }
        }
    }

    pub fn messages(&self, chat_id: &str) -> &[Message] {
        self.data
            .messages
            .get(chat_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn find_message(&self, chat_id: &str, msg_id: &str) -> Option<&Message> {
        self.data
            .messages
            .get(chat_id)
            .and_then(|v| v.iter().find(|m| m.id == msg_id))
    }

    pub fn find_message_mut(&mut self, chat_id: &str, msg_id: &str) -> Option<&mut Message> {
        self.dirty = true;
        self.data
            .messages
            .get_mut(chat_id)
            .and_then(|v| v.iter_mut().find(|m| m.id == msg_id))
    }

    pub fn apply_reaction(&mut self, chat_id: &str, target_id: &str, actor: &str, emoji: &str) {
        let me = self.me_marker();
        if let Some(m) = self.find_message_mut(chat_id, target_id) {
            m.set_reaction_from(actor, emoji, Some(&me));
        }
    }

    pub fn set_me_jid(&mut self, me: Option<String>) {
        self.data.contacts.retain(|k, _| k != "__me__");
        if let Some(me) = me {
            self.data.contacts.insert(
                "__me__".to_owned(),
                Contact {
                    jid: me,
                    name: None,
                    push_name: None,
                    about: None,
                },
            );
            self.dirty = true;
        }
    }

    pub fn me_jid(&self) -> Option<String> {
        self.data.contacts.get("__me__").map(|c| c.jid.clone())
    }

    fn me_marker(&self) -> String {
        self.me_jid().unwrap_or_default()
    }

    pub fn apply_revoke(&mut self, chat_id: &str, target_id: &str) {
        if let Some(m) = self.find_message_mut(chat_id, target_id) {
            m.content = crate::model::Content::Revoked;
            m.reactions.clear();
        }
        self.recompute_chat_summary(chat_id);
    }

    pub fn apply_edit(&mut self, chat_id: &str, target_id: &str, new_text: String) {
        if let Some(m) = self.find_message_mut(chat_id, target_id) {
            if let Some(caption_mut) = m.content.caption_mut() {
                *caption_mut = new_text;
            } else {
                m.content = crate::model::Content::Text { text: new_text };
            }
            m.edited = true;
        }
        self.recompute_chat_summary(chat_id);
    }

    pub fn mark_chat_read(&mut self, chat_id: &str) -> Vec<String> {
        self.dirty = true;
        if let Some(chat) = self.data.chats.get_mut(chat_id) {
            chat.unread = 0;
        }
        let mut ids = Vec::new();
        if let Some(msgs) = self.data.messages.get_mut(chat_id) {
            for m in msgs.iter_mut() {
                if !m.from_me {
                    if m.status < Delivery::Read {
                        m.status = Delivery::Read;
                    }
                    ids.push(m.id.clone());
                }
            }
        }
        ids
    }

    pub fn remove_local_message(&mut self, chat_id: &str, msg_id: &str) {
        self.dirty = true;
        if let Some(vec) = self.data.messages.get_mut(chat_id) {
            vec.retain(|m| m.id != msg_id);
        }
        self.recompute_chat_summary(chat_id);
    }

    pub fn set_chat_unread(&mut self, chat_id: &str, count: u32) {
        self.dirty = true;
        if let Some(chat) = self.data.chats.get_mut(chat_id) {
            chat.unread = count;
        }
    }

    pub fn mark_delivery(&mut self, chat_id: &str, ids: &[String], status: Delivery) {
        self.dirty = true;
        if let Some(msgs) = self.data.messages.get_mut(chat_id) {
            for m in msgs.iter_mut() {
                if ids.iter().any(|id| id == &m.id) && m.status < status {
                    m.status = status;
                }
            }
        }
        self.recompute_chat_summary(chat_id);
    }

    pub fn toggle_star(&mut self, chat_id: &str, msg_id: &str) -> Option<bool> {
        let new_val = {
            let m = self.find_message_mut(chat_id, msg_id)?;
            m.starred = !m.starred;
            m.starred
        };
        self.dirty = true;
        Some(new_val)
    }

    pub fn set_star(&mut self, chat_id: &str, msg_id: &str, starred: bool) {
        if let Some(m) = self.find_message_mut(chat_id, msg_id) {
            m.starred = starred;
        }
    }

    pub fn starred_messages(&self) -> Vec<Message> {
        let mut out: Vec<Message> = self
            .data
            .messages
            .values()
            .flat_map(|v| v.iter())
            .filter(|m| m.starred)
            .cloned()
            .collect();
        out.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
        out
    }

    pub fn set_chat_flag(&mut self, chat_id: &str, pin: Option<bool>, mute: Option<bool>, archive: Option<bool>) {
        if let Some(chat) = self.data.chats.get_mut(chat_id) {
            if let Some(p) = pin {
                chat.pinned = p;
            }
            if let Some(m) = mute {
                chat.muted = m;
            }
            if let Some(a) = archive {
                chat.archived = a;
            }
            self.dirty = true;
        }
    }

    pub fn delete_chat(&mut self, chat_id: &str) {
        self.data.chats.remove(chat_id);
        self.data.messages.remove(chat_id);
        self.dirty = true;
    }

    pub fn clear_chat(&mut self, chat_id: &str) {
        self.data.messages.remove(chat_id);
        if let Some(chat) = self.data.chats.get_mut(chat_id) {
            chat.last_summary.clear();
            chat.last_message_id = None;
            chat.unread = 0;
        }
        self.dirty = true;
    }

    pub fn upsert_contact(&mut self, jid: &str, name: Option<String>, push_name: Option<String>) {
        let entry = self.data.contacts.entry(jid.to_owned()).or_insert_with(|| Contact {
            jid: jid.to_owned(),
            name: None,
            push_name: None,
            about: None,
        });
        if name.as_ref().is_some_and(|n| !n.is_empty()) {
            entry.name = name.clone();
        }
        if push_name.as_ref().is_some_and(|n| !n.is_empty()) {
            entry.push_name = push_name.clone();
        }
        let effective = entry.display_name();
        if let Some(chat) = self.data.chats.get_mut(jid) {
            if !chat.is_group {
                if let Some(n) = effective {
                    chat.name = n;
                }
            }
        }
        self.dirty = true;
    }

    pub fn set_draft(&mut self, chat_id: &str, draft: &str) {
        if draft.is_empty() {
            self.data.drafts.remove(chat_id);
        } else {
            self.data.drafts.insert(chat_id.to_owned(), draft.to_owned());
        }
        self.dirty = true;
    }

    pub fn filtered_chats(&self, filter: ChatFilter, query: &str) -> Vec<Chat> {
        let folded_q = fold_text(query);
        let starred_chats: HashSet<String> = if filter == ChatFilter::Starred {
            self.data
                .messages
                .iter()
                .filter(|(_, v)| v.iter().any(|m| m.starred))
                .map(|(k, _)| k.clone())
                .collect()
        } else {
            HashSet::new()
        };

        let mut list: Vec<Chat> = self
            .data
            .chats
            .values()
            .filter(|c| match filter {
                ChatFilter::All => !c.archived,
                ChatFilter::Unread => !c.archived && c.unread > 0,
                ChatFilter::Groups => !c.archived && c.is_group,
                ChatFilter::Archived => c.archived,
                ChatFilter::Starred => starred_chats.contains(&c.id),
            })
            .filter(|c| {
                folded_q.is_empty()
                    || fold_text(&c.name).contains(&folded_q)
                    || fold_text(&c.last_summary).contains(&folded_q)
                    || fold_text(&c.id).contains(&folded_q)
            })
            .cloned()
            .collect();
        list.sort_by(|a, b| b.sort_key().cmp(&a.sort_key()));
        list
    }

    pub fn total_unread(&self) -> u32 {
        self.data
            .chats
            .values()
            .filter(|c| !c.archived && !c.muted)
            .map(|c| c.unread)
            .sum()
    }
}

trait ChatNameLock {
    fn pinned_name(&self) -> bool;
}
impl ChatNameLock for Chat {
    fn pinned_name(&self) -> bool {
        // Once user-renamed or non-numeric formatted, avoid clobbering with push_name.
        self.name.contains(' ') || self.name.chars().any(char::is_alphabetic)
    }
}

pub fn default_chat_name(id: &str, is_group: bool) -> String {
    if is_group {
        return "Group".to_owned();
    }
    let user = id.split('@').next().unwrap_or(id);
    let digits: String = user.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 7 {
        format!("+{digits}")
    } else if id.ends_with("@lid") {
        "WhatsApp contact".to_owned()
    } else {
        id.to_owned()
    }
}

pub fn tone_for_id(id: &str) -> u8 {
    let sum: u32 = id.bytes().map(u32::from).sum();
    (sum % 6) as u8
}

/// Lowercase + common Latin diacritic folding for accent-insensitive search.
pub fn fold_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let mapped = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'ß' => 's',
            _ => c,
        };
        out.push(mapped);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Content;

    fn msg(chat: &str, id: &str, ts: i64, from_me: bool, text: &str) -> Message {
        Message {
            id: id.to_owned(),
            chat: chat.to_owned(),
            sender: if from_me { "me" } else { chat }.to_owned(),
            sender_name: Some("Ada Lovelace".into()),
            from_me,
            timestamp: ts,
            content: Content::Text { text: text.to_owned() },
            status: if from_me { Delivery::Sent } else { Delivery::Delivered },
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            starred: false,
            forwarded: false,
        }
    }

    #[test]
    fn insert_dedupes_and_counts_unread_correctly() {
        let mut store = ArchiveStore::in_memory();
        let c = "15550000001@s.whatsapp.net";
        store.ensure_chat(c, None, None);
        store.insert_message(msg(c, "A", 100, false, "Hello"), true);
        store.insert_message(msg(c, "B", 101, false, "World"), true);
        store.insert_message(msg(c, "A", 100, false, "Hello (dedup)"), true);
        assert_eq!(store.messages(c).len(), 2);
        assert_eq!(store.data.chats[c].unread, 2);
        assert_eq!(store.data.chats[c].last_summary, "World");
        assert!(store.data.chats[c].name.contains("Ada"));

        let ids = store.mark_chat_read(c);
        assert_eq!(ids.len(), 2);
        assert_eq!(store.data.chats[c].unread, 0);
    }

    #[test]
    fn persistence_roundtrip_keeps_starred_and_reactions() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ArchiveStore::open(dir.path());
        let c = "12345@g.us";
        store.ensure_chat(c, Some("Family"), Some(true));
        store.insert_message(msg(c, "X", 10, false, "Dinner at 7?"), true);
        store.toggle_star(c, "X");
        store.apply_reaction(c, "X", "1555@s.whatsapp.net", "❤️");
        store.flush().unwrap();

        let reopened = ArchiveStore::open(dir.path());
        assert_eq!(reopened.messages(c).len(), 1);
        let m = &reopened.messages(c)[0];
        assert!(m.starred);
        assert_eq!(m.reactions.len(), 1);
        assert_eq!(reopened.starred_messages().len(), 1);
    }

    #[test]
    fn accent_insensitive_search_and_filters_work() {
        let mut store = ArchiveStore::in_memory();
        store.ensure_chat("1@s.whatsapp.net", Some("José"), Some(false));
        store.ensure_chat("2@g.us", Some("Berlin Trip"), Some(true));
        assert_eq!(fold_text("José"), "jose");
        assert_eq!(store.filtered_chats(ChatFilter::Groups, "").len(), 1);
        assert_eq!(store.filtered_chats(ChatFilter::All, "jose").len(), 1);
        assert_eq!(store.filtered_chats(ChatFilter::Unread, "").len(), 0);
    }
}
