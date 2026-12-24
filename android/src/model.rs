//! Application model types for ZapFast Android.
//!
//! Views and persistence work exclusively with these serde-serializable types
//! and never touch raw protobuf messages (`parse.rs` is the boundary).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Canonical WhatsApp JID string of a chat (`15551234567@s.whatsapp.net`, `12345@g.us`, etc.).
pub type ChatId = String;

/// A short-lived reply reference into an existing message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyTarget {
    pub id: String,
    pub sender: String,
    pub sender_name: Option<String>,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotedMessage {
    pub id: String,
    pub sender: String,
    pub sender_name: Option<String>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum Delivery {
    #[default]
    Pending,
    Sent,
    Delivered,
    Read,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReactionGroup {
    pub emoji: String,
    /// JIDs of users (or own marker) who reacted with this emoji.
    pub reactors: Vec<String>,
}

impl ReactionGroup {
    pub fn count(&self) -> usize {
        self.reactors.len()
    }
}

/// WhatsApp CDN fields needed to download and decrypt an attachment later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MediaDownload {
    pub url: Option<String>,
    pub direct_path: Option<String>,
    pub media_key: Option<Vec<u8>>,
    pub file_sha256: Option<Vec<u8>>,
    pub file_enc_sha256: Option<Vec<u8>>,
}

/// Media metadata sufficient to download or display an attachment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct MediaInfo {
    pub mimetype: Option<String>,
    pub file_name: Option<String>,
    pub file_length: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub seconds: Option<u32>,
    pub is_voice: bool,
    pub caption: Option<String>,
    /// Local cached file path once downloaded (or bundled demo asset tag).
    pub local_path: Option<String>,
    /// Marks a built-in demo photo from ZapFast's repository assets.
    pub demo_asset: Option<String>,
    pub download: Option<MediaDownload>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Text {
        text: String,
    },
    Image(MediaInfo),
    Video(MediaInfo),
    Audio(MediaInfo),
    Document(MediaInfo),
    Sticker(MediaInfo),
    Location {
        latitude: f64,
        longitude: f64,
        name: Option<String>,
        address: Option<String>,
    },
    Poll {
        question: String,
        options: Vec<String>,
    },
    Contact {
        name: String,
        vcard: String,
    },
    Call {
        video: bool,
        missed: bool,
        duration_secs: Option<u32>,
    },
    Revoked,
    System(String),
    Unsupported(String),
}

impl Content {
    pub fn summary(&self) -> String {
        match self {
            Self::Text { text } => text.replace('\n', " "),
            Self::Image(m) => m
                .caption
                .as_ref()
                .filter(|c| !c.is_empty())
                .map(|c| format!("📷 {c}"))
                .unwrap_or_else(|| "📷 Photo".to_owned()),
            Self::Video(m) => m
                .caption
                .as_ref()
                .filter(|c| !c.is_empty())
                .map(|c| format!("🎬 {c}"))
                .unwrap_or_else(|| "🎬 Video".to_owned()),
            Self::Audio(m) => {
                if m.is_voice {
                    "🎤 Voice message".to_owned()
                } else {
                    "🎵 Audio".to_owned()
                }
            }
            Self::Document(m) => {
                format!("📄 {}", m.file_name.as_deref().unwrap_or("Document"))
            }
            Self::Sticker(_) => "Sticker".to_owned(),
            Self::Location { .. } => "📍 Location".to_owned(),
            Self::Poll { question, .. } => format!("📊 {question}"),
            Self::Contact { name, .. } => format!("👤 {name}"),
            Self::Call { video, missed, .. } => match (*video, *missed) {
                (false, true) => "Missed voice call".to_owned(),
                (true, true) => "Missed video call".to_owned(),
                (false, false) => "Voice call".to_owned(),
                (true, false) => "Video call".to_owned(),
            },
            Self::Revoked => "This message was deleted".to_owned(),
            Self::System(s) => s.clone(),
            Self::Unsupported(kind) => format!("[{kind}]"),
        }
    }

    pub fn text_body(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text),
            Self::Image(m) | Self::Video(m) | Self::Document(m) => m.caption.as_deref(),
            _ => None,
        }
    }

    pub fn caption_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Text { text } => Some(text),
            Self::Image(m) | Self::Video(m) | Self::Document(m) => {
                Some(m.caption.get_or_insert_with(String::new))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub chat: ChatId,
    pub sender: String,
    pub sender_name: Option<String>,
    pub from_me: bool,
    /// Unix seconds.
    pub timestamp: i64,
    pub content: Content,
    pub status: Delivery,
    pub quoted: Option<QuotedMessage>,
    pub reactions: Vec<ReactionGroup>,
    pub edited: bool,
    pub starred: bool,
    pub forwarded: bool,
}

impl Message {
    pub fn reactions_sorted(&self) -> Vec<(String, usize, bool)> {
        // Own reaction marker uses a consistent sentinel so we can highlight own pills.
        let mut out: Vec<_> = self
            .reactions
            .iter()
            .map(|r| {
                let mine = r.reactors.iter().any(|x| x == OWN_REACTOR);
                (r.emoji.clone(), r.count(), mine)
            })
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    pub fn toggle_reaction(&mut self, emoji: &str) {
        // A user has at most one reaction per message; tapping the active emoji removes it.
        let already = self
            .reactions
            .iter()
            .any(|r| r.emoji == emoji && r.reactors.iter().any(|x| x == OWN_REACTOR));
        for r in &mut self.reactions {
            r.reactors.retain(|x| x != OWN_REACTOR);
        }
        self.reactions.retain(|g| !g.reactors.is_empty());
        if already || emoji.is_empty() {
            return;
        }
        if let Some(r) = self.reactions.iter_mut().find(|g| g.emoji == emoji) {
            r.reactors.push(OWN_REACTOR.to_owned());
        } else {
            self.reactions.push(ReactionGroup {
                emoji: emoji.to_owned(),
                reactors: vec![OWN_REACTOR.to_owned()],
            });
        }
    }

    pub fn set_reaction_from(&mut self, reactor_jid: &str, emoji: &str, me_jid: Option<&str>) {
        let actor = if me_jid.is_some_and(|me| me == reactor_jid) {
            OWN_REACTOR.to_owned()
        } else {
            reactor_jid.to_owned()
        };
        // A user has at most one reaction per message.
        for r in &mut self.reactions {
            r.reactors.retain(|x| x != &actor);
        }
        self.reactions.retain(|g| !g.reactors.is_empty());
        if emoji.is_empty() {
            return;
        }
        if let Some(r) = self.reactions.iter_mut().find(|g| g.emoji == emoji) {
            r.reactors.push(actor);
        } else {
            self.reactions.push(ReactionGroup {
                emoji: emoji.to_owned(),
                reactors: vec![actor],
            });
        }
    }
}

pub const OWN_REACTOR: &str = "\u{0}me";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub jid: String,
    pub name: Option<String>,
    pub push_name: Option<String>,
    pub about: Option<String>,
}

impl Contact {
    pub fn display_name(&self) -> Option<String> {
        self.name
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| self.push_name.clone().filter(|s| !s.is_empty()))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    pub id: ChatId,
    pub name: String,
    pub is_group: bool,
    pub pinned: bool,
    pub archived: bool,
    pub muted: bool,
    pub unread: u32,
    pub last_timestamp: i64,
    pub last_summary: String,
    pub last_from_me: bool,
    pub last_status: Delivery,
    pub last_message_id: Option<String>,
    /// Deterministic avatar color seed (0..6).
    pub avatar_tone: u8,
}

impl Chat {
    pub fn sort_key(&self) -> (bool, i64) {
        (self.pinned, self.last_timestamp)
    }
}

/// BTreeMap-based message index ordered by (timestamp, id) for deterministic paging.
pub type ChatMessages = BTreeMap<(i64, String), Message>;

pub fn chat_initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_owned())
}

pub fn is_group_jid(jid: &str) -> bool {
    jid.contains("@g.us") || jid.contains("@broadcast")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaction_toggle_replaces_previous_emoji() {
        let mut m = Message {
            id: "1".into(),
            chat: "c".into(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: 1,
            content: Content::Text { text: "hi".into() },
            status: Delivery::Sent,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            starred: false,
            forwarded: false,
        };
        m.toggle_reaction("❤️");
        m.toggle_reaction("👍");
        assert_eq!(m.reactions.len(), 1);
        assert_eq!(m.reactions[0].emoji, "👍");
        m.toggle_reaction("👍");
        assert!(m.reactions.is_empty());
    }

    #[test]
    fn summaries_are_compact() {
        assert_eq!(
            Content::Text { text: "a\nb".into() }.summary(),
            "a b"
        );
        assert!(is_group_jid("123@g.us"));
        assert!(!is_group_jid("1555@s.whatsapp.net"));
        assert_eq!(chat_initial(" Ada Lovelace "), "A");
    }
}
