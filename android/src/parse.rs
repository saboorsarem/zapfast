//! Boundary between WhatsApp protocol protobufs and ZapFast Android's model.

use whatsapp_rust::wacore::proto_helpers::{MessageBuilderExt, MessageExt};
use whatsapp_rust::waproto::protobuf::MessageField;
use whatsapp_rust::waproto::whatsapp as wa;

use crate::model::{Content, Delivery, MediaDownload, MediaInfo, Message, QuotedMessage};

/// Result of classifying one protocol message: either a chat bubble to store,
/// or a metadata mutation (reaction/revoke/edit) applied to another message.
#[derive(Clone, Debug, PartialEq)]
pub enum Classified {
    Bubble {
        content: Content,
        quoted: Option<QuotedMessage>,
        forwarded: bool,
    },
    Reaction {
        target_id: String,
        emoji: String,
        key_participant: Option<String>,
    },
    Revoke {
        target_id: String,
    },
    Edit {
        target_id: String,
        text: String,
    },
    Ignore,
}

pub fn classify(raw: &wa::Message) -> Classified {
    let base = raw.get_base_message();

    if let Some(reaction) = base.reaction_message.as_option() {
        let target_id = reaction
            .key
            .as_option()
            .and_then(|k| k.id.clone())
            .unwrap_or_default();
        if target_id.is_empty() {
            return Classified::Ignore;
        }
        return Classified::Reaction {
            target_id,
            emoji: reaction.text.clone().unwrap_or_default(),
            key_participant: reaction.key.as_option().and_then(|k| k.participant.clone()),
        };
    }

    if let Some(protocol) = base.protocol_message.as_option() {
        use wa::message::protocol_message::Type;
        match protocol.r#type {
            Some(Type::REVOKE) => {
                if let Some(id) = protocol.key.as_option().and_then(|k| k.id.clone()) {
                    return Classified::Revoke { target_id: id };
                }
                return Classified::Ignore;
            }
            Some(Type::MESSAGE_EDIT) => {
                let target_id = protocol.key.as_option().and_then(|k| k.id.clone());
                let body = protocol
                    .edited_message
                    .as_option()
                    .map(|m| m.get_base_message().text_content().unwrap_or("").to_owned());
                if let (Some(id), Some(text)) = (target_id, body) {
                    if !id.is_empty() {
                        return Classified::Edit {
                            target_id: id,
                            text,
                        };
                    }
                }
                return Classified::Ignore;
            }
            _ => return Classified::Ignore,
        }
    }

    let context = context_info(base);
    let quoted = context.and_then(|ci| quoted_from_context(ci));
    let forwarded = context
        .and_then(|ci| ci.is_forwarded)
        .unwrap_or(false);

    if let Some(text) = base.conversation.clone().filter(|t| !t.is_empty()) {
        return Classified::Bubble {
            content: Content::Text { text },
            quoted,
            forwarded,
        };
    }
    if let Some(ext) = base.extended_text_message.as_option() {
        let text = ext.text.clone().unwrap_or_default();
        if text.is_empty() {
            return Classified::Ignore;
        }
        return Classified::Bubble {
            content: Content::Text { text },
            quoted,
            forwarded,
        };
    }
    if let Some(img) = base.image_message.as_option() {
        let mut info = media_info_from_common(
            img.mimetype.clone(),
            img.caption.clone(),
            img.file_length,
        );
        info.width = img.width.map(|w| w as u32);
        info.height = img.height.map(|h| h as u32);
        info.download = Some(MediaDownload {
            url: img.url.clone(),
            direct_path: img.direct_path.clone(),
            media_key: img.media_key.clone(),
            file_sha256: img.file_sha256.clone(),
            file_enc_sha256: img.file_enc_sha256.clone(),
        });
        return Classified::Bubble {
            content: Content::Image(info),
            quoted,
            forwarded,
        };
    }
    if let Some(video) = base.video_message.as_option() {
        let mut info = media_info_from_common(
            video.mimetype.clone(),
            video.caption.clone(),
            video.file_length,
        );
        info.width = video.width.map(|w| w as u32);
        info.height = video.height.map(|h| h as u32);
        info.seconds = video.seconds.map(|s| s as u32);
        info.download = Some(MediaDownload {
            url: video.url.clone(),
            direct_path: video.direct_path.clone(),
            media_key: video.media_key.clone(),
            file_sha256: video.file_sha256.clone(),
            file_enc_sha256: video.file_enc_sha256.clone(),
        });
        return Classified::Bubble {
            content: Content::Video(info),
            quoted,
            forwarded,
        };
    }
    if let Some(audio) = base.audio_message.as_option() {
        let mut info = media_info_from_common(audio.mimetype.clone(), None, audio.file_length);
        info.seconds = audio.seconds.map(|s| s as u32);
        info.is_voice = audio.ptt.unwrap_or(false);
        info.download = Some(MediaDownload {
            url: audio.url.clone(),
            direct_path: audio.direct_path.clone(),
            media_key: audio.media_key.clone(),
            file_sha256: audio.file_sha256.clone(),
            file_enc_sha256: audio.file_enc_sha256.clone(),
        });
        return Classified::Bubble {
            content: Content::Audio(info),
            quoted,
            forwarded,
        };
    }
    if let Some(doc) = base.document_message.as_option() {
        let mut info = media_info_from_common(doc.mimetype.clone(), doc.caption.clone(), doc.file_length);
        info.file_name = doc.file_name.clone().or_else(|| doc.title.clone());
        info.download = Some(MediaDownload {
            url: doc.url.clone(),
            direct_path: doc.direct_path.clone(),
            media_key: doc.media_key.clone(),
            file_sha256: doc.file_sha256.clone(),
            file_enc_sha256: doc.file_enc_sha256.clone(),
        });
        return Classified::Bubble {
            content: Content::Document(info),
            quoted,
            forwarded,
        };
    }
    if let Some(sticker) = base.sticker_message.as_option() {
        let mut info = media_info_from_common(sticker.mimetype.clone(), None, sticker.file_length);
        info.download = Some(MediaDownload {
            url: sticker.url.clone(),
            direct_path: sticker.direct_path.clone(),
            media_key: sticker.media_key.clone(),
            file_sha256: sticker.file_sha256.clone(),
            file_enc_sha256: sticker.file_enc_sha256.clone(),
        });
        return Classified::Bubble {
            content: Content::Sticker(info),
            quoted,
            forwarded,
        };
    }
    if let Some(loc) = base.location_message.as_option() {
        return Classified::Bubble {
            content: Content::Location {
                latitude: loc.degrees_latitude.unwrap_or(0.0),
                longitude: loc.degrees_longitude.unwrap_or(0.0),
                name: loc.name.clone().filter(|s| !s.is_empty()),
                address: loc.address.clone().filter(|s| !s.is_empty()),
            },
            quoted,
            forwarded,
        };
    }
    if let Some(contact) = base.contact_message.as_option() {
        return Classified::Bubble {
            content: Content::Contact {
                name: contact.display_name.clone().unwrap_or_else(|| "Contact".to_owned()),
                vcard: contact.vcard.clone().unwrap_or_default(),
            },
            quoted,
            forwarded,
        };
    }
    if base.poll_creation_message.is_set() || base.poll_creation_message_v2.is_set() || base.poll_creation_message_v3.is_set() {
        return Classified::Bubble {
            content: Content::Poll {
                question: "Poll".to_owned(),
                options: Vec::new(),
            },
            quoted,
            forwarded,
        };
    }
    if base.protocol_message.is_set() {
        return Classified::Ignore;
    }

    Classified::Bubble {
        content: Content::Unsupported("message".to_owned()),
        quoted: None,
        forwarded: false,
    }
}

fn context_info(base: &wa::Message) -> Option<&wa::ContextInfo> {
    if let Some(ext) = base.extended_text_message.as_option() {
        if let Some(ci) = ext.context_info.as_option() {
            return Some(ci);
        }
    }
    if let Some(img) = base.image_message.as_option() {
        if let Some(ci) = img.context_info.as_option() {
            return Some(ci);
        }
    }
    if let Some(v) = base.video_message.as_option() {
        if let Some(ci) = v.context_info.as_option() {
            return Some(ci);
        }
    }
    if let Some(d) = base.document_message.as_option() {
        if let Some(ci) = d.context_info.as_option() {
            return Some(ci);
        }
    }
    if let Some(a) = base.audio_message.as_option() {
        if let Some(ci) = a.context_info.as_option() {
            return Some(ci);
        }
    }
    if let Some(l) = base.location_message.as_option() {
        if let Some(ci) = l.context_info.as_option() {
            return Some(ci);
        }
    }
    base.extended_text_message
        .as_option()
        .and_then(|e| e.context_info.as_option())
}

fn quoted_from_context(ci: &wa::ContextInfo) -> Option<QuotedMessage> {
    let id = ci.stanza_id.clone().filter(|s| !s.is_empty())?;
    let participant = ci.participant.clone().unwrap_or_default();
    let summary = ci
        .quoted_message
        .as_option()
        .and_then(|q| q.get_base_message().text_content().map(str::to_owned))
        .or_else(|| {
            ci.quoted_message.as_option().and_then(|q| {
                let b = q.get_base_message();
                if b.image_message.is_set() {
                    Some("📷 Photo".to_owned())
                } else if b.video_message.is_set() {
                    Some("🎬 Video".to_owned())
                } else if b.audio_message.is_set() {
                    Some("🎤 Voice message".to_owned())
                } else if b.document_message.is_set() {
                    Some("📄 Document".to_owned())
                } else {
                    None
                }
            })
        })
        .unwrap_or_else(|| "Quoted message".to_owned());
    Some(QuotedMessage {
        id,
        sender: participant,
        sender_name: None,
        text: summary,
    })
}

fn media_info_from_common(
    mimetype: Option<String>,
    caption: Option<String>,
    file_length: Option<u64>,
) -> MediaInfo {
    MediaInfo {
        mimetype,
        file_length,
        caption: caption.filter(|c| !c.is_empty()),
        ..Default::default()
    }
}

/// Builds an outgoing `wa::Message` for text, optionally quoting `quoted`.
pub fn build_outgoing_text(text: &str, quote: Option<&crate::model::ReplyTarget>) -> wa::Message {
    if let Some(q) = quote {
        let quoted_proto = wa::Message::text(&q.summary);
        let context = whatsapp_rust::wacore::proto_helpers::build_quote_context(
            q.id.clone(),
            q.sender.clone(),
            &quoted_proto,
        );
        wa::Message::text_with_context(text.to_owned(), context)
    } else {
        wa::Message::text(text.to_owned())
    }
}

pub fn message_key_for(msg: &Message, is_group: bool) -> wa::MessageKey {
    let mut key = wa::MessageKey::default();
    key.remote_jid = Some(msg.chat.clone());
    key.from_me = Some(msg.from_me);
    key.id = Some(msg.id.clone());
    if is_group {
        key.participant = Some(msg.sender.clone());
    }
    key
}

/// Rebuilds a `wa::Message` carrying only CDN download references, suitable for
/// passing to `client.download(&msg, limits)` for lazy media download.
pub fn rebuild_media_message(info: &MediaInfo, kind: MediaKind) -> wa::Message {
    let d = info.download.clone().unwrap_or_default();
    let mut msg = wa::Message::default();
    match kind {
        MediaKind::Image => {
            let mut m = wa::message::ImageMessage::default();
            m.url = d.url;
            m.direct_path = d.direct_path;
            m.media_key = d.media_key;
            m.file_sha256 = d.file_sha256;
            m.file_enc_sha256 = d.file_enc_sha256;
            m.file_length = info.file_length;
            m.mimetype = info.mimetype.clone();
            msg.image_message = MessageField::some(m);
        }
        MediaKind::Video => {
            let mut m = wa::message::VideoMessage::default();
            m.url = d.url;
            m.direct_path = d.direct_path;
            m.media_key = d.media_key;
            m.file_sha256 = d.file_sha256;
            m.file_enc_sha256 = d.file_enc_sha256;
            m.file_length = info.file_length;
            m.mimetype = info.mimetype.clone();
            msg.video_message = MessageField::some(m);
        }
        MediaKind::Document => {
            let mut m = wa::message::DocumentMessage::default();
            m.url = d.url;
            m.direct_path = d.direct_path;
            m.media_key = d.media_key;
            m.file_sha256 = d.file_sha256;
            m.file_enc_sha256 = d.file_enc_sha256;
            m.file_length = info.file_length;
            m.mimetype = info.mimetype.clone();
            m.file_name = info.file_name.clone();
            msg.document_message = MessageField::some(m);
        }
        MediaKind::Sticker => {
            let mut m = wa::message::StickerMessage::default();
            m.url = d.url;
            m.direct_path = d.direct_path;
            m.media_key = d.media_key;
            m.file_sha256 = d.file_sha256;
            m.file_enc_sha256 = d.file_enc_sha256;
            m.file_length = info.file_length;
            m.mimetype = info.mimetype.clone();
            msg.sticker_message = MessageField::some(m);
        }
    }
    msg
}

/// Extracts the right `Downloadable` sub-message from a rebuilt container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    Document,
    Sticker,
}

pub fn delivery_from_receipt_type(t: &whatsapp_rust::types::presence::ReceiptType) -> Option<Delivery> {
    use whatsapp_rust::types::presence::ReceiptType;
    match t {
        ReceiptType::Delivered => Some(Delivery::Delivered),
        ReceiptType::Sent => Some(Delivery::Sent),
        ReceiptType::Read | ReceiptType::Played | ReceiptType::ReadSelf | ReceiptType::PlayedSelf => {
            Some(Delivery::Read)
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Inline WhatsApp formatting (*bold*, _italic_, ~strike~, ```mono```, `mono`)
// Pure Rust parser producing styled spans for egui's LayoutJob.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SpanStyle {
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub monospace: bool,
    pub link: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledSpan {
    pub text: String,
    pub style: SpanStyle,
}

pub fn parse_styled_spans(input: &str) -> Vec<StyledSpan> {
    let mut spans: Vec<StyledSpan> = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut buf = String::new();
    let mut style = SpanStyle::default();

    let push_buf = |buf: &mut String, spans: &mut Vec<StyledSpan>, style: SpanStyle| {
        if !buf.is_empty() {
            if let Some(last) = spans.last_mut() {
                if last.style == style {
                    last.text.push_str(buf);
                    buf.clear();
                    return;
                }
            }
            spans.push(StyledSpan {
                text: std::mem::take(buf),
                style,
            });
        }
    };

    while i < chars.len() {
        // URLs become clickable link spans.
        if chars[i] == 'h'
            && (i == 0 || !is_word_char(chars[i - 1]))
            && (starts_with_at(&chars, i, "https://") || starts_with_at(&chars, i, "http://"))
        {
            push_buf(&mut buf, &mut spans, style);
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            let url: String = chars[start..i].iter().collect();
            spans.push(StyledSpan {
                text: url,
                style: SpanStyle {
                    link: true,
                    ..SpanStyle::default()
                },
            });
            continue;
        }

        // Triple-backtick fenced monospace block.
        if i + 2 < chars.len() && chars[i] == '`' && chars[i + 1] == '`' && chars[i + 2] == '`' {
            if let Some(end) = find_subsequence(&chars, i + 3, "````") {
                push_buf(&mut buf, &mut spans, style);
                let text: String = chars[i + 3..end].iter().collect();
                spans.push(StyledSpan {
                    text,
                    style: SpanStyle {
                        monospace: true,
                        ..SpanStyle::default()
                    },
                });
                i = end + 3;
                continue;
            }
        }

        // Inline delimiters: must be at boundary or after whitespace/start, with non-space inside.
        let delim = chars[i];
        let closing: Option<&str> = match delim {
            '*' if !style.bold => Some("*"),
            '_' if !style.italic => Some("_"),
            '~' if !style.strikethrough => Some("~"),
            '`' if !style.monospace => Some("`"),
            _ => None,
        };
        if let Some(close) = closing {
            let can_open = i == 0 || !is_word_char(chars[i - 1]);
            if can_open {
                if let Some(end_rel) = find_closing(&chars[i + 1..], close) {
                    let inner: Vec<char> = chars[i + 1..i + 1 + end_rel].to_vec();
                    let inner_str: String = inner.iter().collect();
                    if !inner_str.trim().is_empty() && !inner_str.starts_with(char::is_whitespace) && !inner_str.ends_with(char::is_whitespace) {
                        push_buf(&mut buf, &mut spans, style);
                        let mut nested = parse_styled_spans(&inner_str);
                        for s in &mut nested {
                            match delim {
                                '*' => s.style.bold = true,
                                '_' => s.style.italic = true,
                                '~' => s.style.strikethrough = true,
                                '`' => s.style.monospace = true,
                                _ => {}
                            }
                        }
                        spans.extend(nested);
                        i += end_rel + 2;
                        continue;
                    }
                }
            }
        }

        buf.push(chars[i]);
        i += 1;
    }
    push_buf(&mut buf, &mut spans, style);
    if spans.is_empty() {
        spans.push(StyledSpan {
            text: String::new(),
            style: SpanStyle::default(),
        });
    }
    spans
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

fn starts_with_at(chars: &[char], i: usize, pat: &str) -> bool {
    pat.chars()
        .enumerate()
        .all(|(off, c)| chars.get(i + off) == Some(&c))
}

fn find_subsequence(chars: &[char], from: usize, pat: &str) -> Option<usize> {
    (from..chars.len()).find(|&j| starts_with_at(chars, j, pat))
}

fn find_closing(chars: &[char], close: &str) -> Option<usize> {
    (0..chars.len()).find(|&j| {
        starts_with_at(chars, j, close)
            && chars.get(j.wrapping_sub(1)).is_none_or(|c| *c != '\\')
            && (close != "`" || chars.get(j + 1) != Some(&'`'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_text_reply_and_reaction() {
        let plain = wa::Message::text("Hello world");
        match classify(&plain) {
            Classified::Bubble { content, .. } => assert_eq!(content.summary(), "Hello world"),
            other => panic!("unexpected {other:?}"),
        }

        let ctx = whatsapp_rust::wacore::proto_helpers::build_quote_context(
            "Q1",
            "1555@s.whatsapp.net",
            &plain,
        );
        let reply = wa::Message::text_with_context("Sounds good".to_owned(), ctx);
        match classify(&reply) {
            Classified::Bubble { content, quoted, .. } => {
                assert_eq!(content.summary(), "Sounds good");
                let q = quoted.unwrap();
                assert_eq!(q.id, "Q1");
                assert_eq!(q.text, "Hello world");
            }
            other => panic!("unexpected {other:?}"),
        }

        let key = {
            let mut k = wa::MessageKey::default();
            k.remote_jid = Some("1555@s.whatsapp.net".into());
            k.id = Some("Q1".into());
            k
        };
        let rx = whatsapp_rust::wacore::proto_helpers::build_reaction_message(
            key,
            "❤️",
            12345,
        );
        match classify(&rx) {
            Classified::Reaction { target_id, emoji, .. } => {
                assert_eq!(target_id, "Q1");
                assert_eq!(emoji, "❤️");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn styled_spans_handle_nested_bold_italic_code_and_links() {
        let spans = parse_styled_spans("Hi *bold* and _ital_ `x=1` https://zapfast.rocks");
        assert!(spans.iter().any(|s| s.text == "bold" && s.style.bold));
        assert!(spans.iter().any(|s| s.text == "ital" && s.style.italic));
        assert!(spans.iter().any(|s| s.text == "x=1" && s.style.monospace));
        assert!(spans.iter().any(|s| s.style.link && s.text.starts_with("https://")));
    }
}
