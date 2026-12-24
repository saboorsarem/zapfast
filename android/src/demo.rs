//! Rich local demo conversations so ZapFast Android's interface can be explored
//! without linking a WhatsApp number (mirroring ZapFast desktop's `--demo` mode).
//!
//! Demo chats never touch the network; messages you send in demo mode are stored
//! locally and answered by a small contextual sample reply after a brief delay
//! so typing indicators, receipts, and unread badges can all be experienced.

use crate::model::{Content, Delivery, MediaInfo, Message, QuotedMessage};
use crate::store::ArchiveStore;

/// Bundled demo photos straight from ZapFast's repository assets (MIT demo fixtures).
pub const DEMO_PHOTOS: &[(&str, &[u8])] = &[
    ("dusk.jpg", include_bytes!("../../assets/demo/photos/dusk.jpg")),
    ("engine.jpg", include_bytes!("../../assets/demo/photos/engine.jpg")),
    ("launch.jpg", include_bytes!("../../assets/demo/photos/launch.jpg")),
    ("spacewalk.jpg", include_bytes!("../../assets/demo/photos/spacewalk.jpg")),
    ("spotifast.png", include_bytes!("../../assets/demo/photos/spotifast.png")),
    ("venue.jpg", include_bytes!("../../assets/demo/photos/venue.jpg")),
];

pub fn demo_photo_bytes(key: &str) -> Option<&'static [u8]> {
    DEMO_PHOTOS.iter().find(|(k, _)| *k == key).map(|(_, b)| *b)
}

pub fn seed_demo(store: &mut ArchiveStore, locale_hint: &str) -> Vec<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_700_000_000);
    let _ = locale_hint;

    struct SeedChat {
        id: &'static str,
        name: &'static str,
        group: bool,
        pinned: bool,
        muted: bool,
        unread: u32,
        age_mins: i64,
        msgs: Vec<(&'static str, bool, &'static str, i64, Delivery)>,
    }

    let seeds = vec![
        SeedChat {
            id: "4915200000001@s.whatsapp.net",
            name: "Ada Lovelace",
            group: false,
            pinned: true,
            muted: false,
            unread: 2,
            age_mins: 3,
            msgs: vec![
                ("A1", false, "Did the analytical engine notes ship?", -180, Delivery::Delivered),
                ("A2", true, "Yes — I pushed the revised Bernoulli table *this morning*.", -165, Delivery::Read),
                ("A3", false, "Brilliant. Can you also check ~Tuesday~ *Wednesday* for a review?", -160, Delivery::Delivered),
                ("A4", true, "Wednesday works. Bringing diagrams of the Jacquard loom ideas too.", -150, Delivery::Read),
                ("A5", false, "That would be wonderful 😍", -4, Delivery::Delivered),
                ("A6", false, "Also have a look at the notes on `fastframe` and egui on Android — native, fast, and tiny.", -2, Delivery::Delivered),
            ],
        },
        SeedChat {
            id: "120363000000000001@g.us",
            name: "Rust Developers Berlin 🦀",
            group: true,
            pinned: true,
            muted: false,
            unread: 7,
            age_mins: 18,
            msgs: vec![
                ("B1", false, "Grace Hopper: Compiler meetup moved to the space by the river", -500, Delivery::Read),
                ("B2", true, "Is the talk still recorded?", -480, Delivery::Delivered),
                ("B3", false, "Katherine Johnson: Yes, and I will share slides here afterwards", -470, Delivery::Delivered),
                ("B4", false, "Rustacean: 4 people going? Should we reserve a table?", -25, Delivery::Delivered),
            ],
        },
        SeedChat {
            id: "15550000002@s.whatsapp.net",
            name: "Grace Hopper",
            group: false,
            pinned: false,
            muted: false,
            unread: 0,
            age_mins: 64,
            msgs: vec![
                ("C1", true, "Sent the benchmark numbers over.", -130, Delivery::Read),
                ("C2", false, "200 MB idle RAM and sub-second startup? Impressive.", -120, Delivery::Delivered),
                ("C3", true, "No browser engine — pure Rust end to end.", -118, Delivery::Read),
                ("C4", false, "The nanosecond wire is on my desk if you want to see it 🙂", -64, Delivery::Delivered),
            ],
        },
        SeedChat {
            id: "15550000003@s.whatsapp.net",
            name: "Katherine Johnson",
            group: false,
            pinned: false,
            muted: false,
            unread: 0,
            age_mins: 180,
            msgs: vec![
                ("D1", false, "Here is the trajectory snapshot from orbit", -200, Delivery::Delivered),
            ],
        },
        SeedChat {
            id: "4915200000009@s.whatsapp.net",
            name: "Family 🌍",
            group: true,
            pinned: false,
            muted: true,
            unread: 1,
            age_mins: 420,
            msgs: vec![
                ("E1", false, "Sunday dinner at 18:00 — bring dessert!", -430, Delivery::Delivered),
                ("E2", true, "I'll bake something 🍰", -420, Delivery::Delivered),
            ],
        },
        SeedChat {
            id: "15550000007@s.whatsapp.net",
            name: "Dorothy Vaughan",
            group: false,
            pinned: false,
            muted: false,
            unread: 0,
            age_mins: 2900,
            msgs: vec![
                ("F1", false, "Archived chat example — tap Archived to find it.", -3000, Delivery::Read),
            ],
        },
    ];

    for s in &seeds {
        let chat = store.ensure_chat(s.id, Some(s.name), Some(s.group));
        chat.name = s.name.to_owned();
        chat.pinned = s.pinned;
        chat.muted = s.muted;

        for (mid, from_me, text, age, status) in &s.msgs {
            let ts = now + age_mins_to_ts(*age);
            store.insert_message(
                Message {
                    id: format!("demo-{mid}"),
                    chat: s.id.to_owned(),
                    sender: if *from_me { "me".into() } else { s.id.to_string() },
                    sender_name: if *from_me { None } else { Some(s.name.split(' ').next().unwrap_or(s.name).to_owned()) },
                    from_me: *from_me,
                    timestamp: ts,
                    content: Content::Text { text: (*text).to_owned() },
                    status: if *from_me { *status } else { Delivery::Delivered },
                    quoted: if *mid == "A3" {
                        Some(QuotedMessage {
                            id: "demo-A2".into(),
                            sender: "me".into(),
                            sender_name: Some("You".into()),
                            text: "Yes — I pushed the revised Bernoulli table *this morning*.".into(),
                        })
                    } else {
                        None
                    },
                    reactions: if *mid == "A2" {
                        vec![crate::model::ReactionGroup { emoji: "❤️".into(), reactors: vec!["ada".into()] }]
                    } else {
                        Vec::new()
                    },
                    edited: false,
                    starred: *mid == "C3",
                    forwarded: false,
                },
                false,
            );
            store.set_star(s.id, &format!("demo-{mid}"), *mid == "C3");
        }

        // Attach a real photo message to Ada and Katherine.
        let photo_key = if s.id.starts_with("15550000003") { "dusk.jpg" } else if s.id.starts_with("49152") && !s.group { "launch.jpg" } else { "" };
        if !photo_key.is_empty() {
            store.insert_message(
                Message {
                    id: format!("demo-photo-{}", photo_key.replace('.', "-")),
                    chat: s.id.to_owned(),
                    sender: s.id.to_owned(),
                    sender_name: Some(s.name.split(' ').next().unwrap_or(s.name).to_owned()),
                    from_me: false,
                    timestamp: now - (s.age_mins + 6) * 60,
                    content: Content::Image(MediaInfo {
                        caption: Some("Photo from ZapFast's demo gallery".into()),
                        mimetype: Some("image/jpeg".into()),
                        demo_asset: Some(photo_key.to_owned()),
                        ..Default::default()
                    }),
                    status: Delivery::Delivered,
                    quoted: None,
                    reactions: Vec::new(),
                    edited: false,
                    starred: false,
                    forwarded: false,
                },
                false,
            );
        }

        if let Some(chat) = store.data.chats.get_mut(s.id) {
            chat.unread = s.unread;
        }
    }

    seeds.iter().map(|s| s.id.to_owned()).collect()
}

fn age_mins_to_ts(age_mins: i64) -> i64 {
    age_mins * 60
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_assets_exist_and_seed_nonempty() {
        assert!(demo_photo_bytes("dusk.jpg").unwrap().len() > 1000);
        let mut store = ArchiveStore::in_memory();
        let ids = seed_demo(&mut store, "en");
        assert!(ids.len() >= 5);
        assert!(store.total_unread() > 0);
        assert!(store.starred_messages().len() >= 1);
        assert!(!store.filtered_chats(crate::store::ChatFilter::Starred, "").is_empty());
    }
}

use std::time::Instant;
use crate::model::{ChatId, ReplyTarget};

struct Scheduled {
    at: Instant,
    kind: ScheduledKind,
}

enum ScheduledKind {
    Delivery { chat: ChatId, id: String, status: Delivery },
    Typing { chat: ChatId, sender: String, on: bool },
    Reply { chat: ChatId, sender_name: String, text: String, photo_asset: Option<&'static str> },
}

/// Deterministic local simulation engine for demo mode.
/// Mutates `demo_store` directly — no double application of events.
pub struct DemoEngine {
    scheduled: Vec<Scheduled>,
}

impl DemoEngine {
    pub fn new(_store: &ArchiveStore) -> Self {
        Self { scheduled: Vec::new() }
    }

    pub fn now_ts() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    pub fn has_pending(&self) -> bool {
        !self.scheduled.is_empty()
    }

    pub fn send_text(&mut self, store: &mut ArchiveStore, chat: ChatId, text: String, quote: Option<ReplyTarget>) {
        let ts = Self::now_ts();
        let seq = self.scheduled.len();
        let id = format!("demo-local-{ts}-{seq}");
        let msg = Message {
            id: id.clone(),
            chat: chat.clone(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: ts,
            content: Content::Text { text: text.clone() },
            status: Delivery::Sent,
            quoted: quote.map(|q| QuotedMessage {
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
        store.ensure_chat(&chat, None, None);
        store.insert_message(msg, false);

        let now = Instant::now();
        self.scheduled.push(Scheduled {
            at: now + std::time::Duration::from_millis(600),
            kind: ScheduledKind::Delivery { chat: chat.clone(), id: id.clone(), status: Delivery::Delivered },
        });
        self.scheduled.push(Scheduled {
            at: now + std::time::Duration::from_millis(1700),
            kind: ScheduledKind::Delivery { chat: chat.clone(), id: id.clone(), status: Delivery::Read },
        });

        let chat_name = store.data.chats.get(&chat).map(|c| c.name.clone()).unwrap_or_else(|| "Friend".into());
        let first_name = chat_name.split(' ').next().unwrap_or("Friend").to_owned();
        self.scheduled.push(Scheduled {
            at: now + std::time::Duration::from_millis(1400),
            kind: ScheduledKind::Typing { chat: chat.clone(), sender: first_name.clone(), on: true },
        });

        let lower = text.to_lowercase();
        let (reply_text, photo_asset) = if lower.contains("photo") {
            ("Launch day from our space gallery 📸".to_owned(), Some("spacewalk.jpg"))
        } else if text.contains('?') {
            ("Yes — sounds good to me! 👍".to_owned(), None)
        } else {
            (
                format!("{first_name}: nice — this is ZapFast's local demo mode. Real QR and pair-code linking works on the welcome screen!"),
                None,
            )
        };
        self.scheduled.push(Scheduled {
            at: now + std::time::Duration::from_millis(3500),
            kind: ScheduledKind::Typing { chat: chat.clone(), sender: first_name, on: false },
        });
        self.scheduled.push(Scheduled {
            at: now + std::time::Duration::from_millis(3550),
            kind: ScheduledKind::Reply {
                chat: chat.clone(),
                sender_name: chat_name,
                text: reply_text,
                photo_asset,
            },
        });
    }

    pub fn tick(&mut self, store: &mut ArchiveStore, open_chat: Option<&str>, typing_out: &mut std::collections::HashMap<ChatId, (String, bool, bool, Instant)>) {
        let now = Instant::now();
        let mut i = 0;
        while i < self.scheduled.len() {
            if self.scheduled[i].at <= now {
                let item = self.scheduled.remove(i);
                match item.kind {
                    ScheduledKind::Delivery { chat, id, status } => {
                        store.mark_delivery(&chat, &[id], status);
                    }
                    ScheduledKind::Typing { chat, sender, on } => {
                        if on {
                            typing_out.insert(chat, (sender, true, false, Instant::now()));
                        } else {
                            typing_out.remove(&chat);
                        }
                    }
                    ScheduledKind::Reply { chat, sender_name, text, photo_asset } => {
                        store.ensure_chat(&chat, Some(&sender_name), None);
                        let content = match photo_asset {
                            Some(asset) => Content::Image(MediaInfo {
                                caption: Some(text),
                                mimetype: Some("image/jpeg".into()),
                                demo_asset: Some(asset.to_owned()),
                                ..Default::default()
                            }),
                            None => Content::Text { text },
                        };
                        let msg = Message {
                            id: format!("demo-peer-{}-{now:?}", store.messages(&chat).len()).replace(' ', ""),
                            chat: chat.clone(),
                            sender: chat.clone(),
                            sender_name: Some(sender_name),
                            from_me: false,
                            timestamp: Self::now_ts(),
                            content,
                            status: Delivery::Delivered,
                            quoted: None,
                            reactions: Vec::new(),
                            edited: false,
                            starred: false,
                            forwarded: false,
                        };
                        let count_unread = open_chat != Some(chat.as_str());
                        store.insert_message(msg, count_unread);
                    }
                }
            } else {
                i += 1;
            }
        }
    }
}
