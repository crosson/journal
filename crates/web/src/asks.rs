//! Reading the JSON a browser sends with a write request (SPEC §4.4).
//! Each reader takes the raw body and gives None for anything odd.

use journal_core::journal::InviteProof;
use journal_core::{Id, PublicKey, Signature};
use journal_daemon::hex::{from_hex, id_from_hex};
use journal_daemon::web_signup::{SignupKeys, SignupSigned};
use journal_daemon::web_write::WebWrite;
use serde::Deserialize;

/// A prepare: the browser's key, its last entry, and what to write.
pub struct Prepare {
    pub key: PublicKey,
    pub last: Option<Id>,
    pub write: WebWrite,
}

/// A signed entry handed back in, and its body if it has one.
pub struct HandIn {
    pub entry: Vec<u8>,
    pub body: Option<Vec<u8>>,
}

/// The join for an identity that may be new, and its invite if any.
pub struct Admit {
    pub identity: Id,
    pub device: PublicKey,
    pub invite: Option<InviteProof>,
}

/// A renewal: whose cert, for which device, and the log's last entry.
pub struct Renew {
    pub identity: Id,
    pub device: PublicKey,
    pub last: Id,
}

/// A post has `topic`, `title`, `text`; a comment `post`, `text`; a star
/// `post`, `star`; an edit `edit`, `text`, and `title` for a post; a
/// delete just `delete`; a join `join`, and maybe `invite`, `invite_sig`;
/// a new invite `invite_pub`, `uses`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrepareAsk {
    key: String,
    last: Option<String>,
    topic: Option<String>,
    post: Option<String>,
    title: Option<String>,
    text: Option<String>,
    star: Option<bool>,
    edit: Option<String>,
    delete: Option<String>,
    /// Join this journal; with an invite, its entry and `invite_sig`.
    join: Option<bool>,
    invite: Option<String>,
    invite_sig: Option<String>,
    /// A new invite: its key's public half, and for how many people.
    invite_pub: Option<String>,
    uses: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandInAsk {
    /// The entry, then its signature.
    entry: String,
    body: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignupAsk {
    root: String,
    next_root_hash: String,
    device: String,
}

/// An invite comes as its entry and the browser's `invite_sig`, in hex.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdmitAsk {
    identity: String,
    device: String,
    invite: Option<String>,
    invite_sig: Option<String>,
}

/// Each entry, then its signature.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JoinAsk {
    inception: String,
    cert: String,
    admit: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenewAsk {
    identity: String,
    device: String,
    /// The end of the identity's log, as the browser knows it.
    last: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenewedAsk {
    /// The entry, then its signature.
    entry: String,
}

/// `POST /j/<journal>/prepare`.
pub fn read_prepare(body: &[u8]) -> Option<Prepare> {
    let asked: PrepareAsk = serde_json::from_slice(body).ok()?;
    let key = read_key(&asked.key)?;
    let last = match &asked.last {
        Some(text) => Some(id_from_hex(text)?),
        None => None,
    };
    let write = web_write_of(asked)?;
    Some(Prepare { key, last, write })
}

/// `POST /j/<journal>/send`.
pub fn read_hand_in(body: &[u8]) -> Option<HandIn> {
    let asked: HandInAsk = serde_json::from_slice(body).ok()?;
    let body = match asked.body.as_deref() {
        Some(text) => Some(from_hex(text)?),
        None => None,
    };
    Some(HandIn {
        entry: from_hex(&asked.entry)?,
        body,
    })
}

/// `POST /j/<journal>/signup`.
pub fn read_signup(body: &[u8]) -> Option<SignupKeys> {
    let asked: SignupAsk = serde_json::from_slice(body).ok()?;
    Some(SignupKeys {
        root: read_key(&asked.root)?,
        next_root_hash: id_from_hex(&asked.next_root_hash)?,
        device: read_key(&asked.device)?,
    })
}

/// `POST /j/<journal>/admit`.
pub fn read_admit(body: &[u8]) -> Option<Admit> {
    let asked: AdmitAsk = serde_json::from_slice(body).ok()?;
    Some(Admit {
        identity: id_from_hex(&asked.identity)?,
        device: read_key(&asked.device)?,
        invite: read_invite(asked.invite.as_deref(), asked.invite_sig.as_deref())?,
    })
}

/// `POST /j/<journal>/join`.
pub fn read_join(body: &[u8]) -> Option<SignupSigned> {
    let asked: JoinAsk = serde_json::from_slice(body).ok()?;
    Some(SignupSigned {
        inception: from_hex(&asked.inception)?,
        cert: from_hex(&asked.cert)?,
        admit: from_hex(&asked.admit)?,
    })
}

/// `POST /j/<journal>/renew`.
pub fn read_renew(body: &[u8]) -> Option<Renew> {
    let asked: RenewAsk = serde_json::from_slice(body).ok()?;
    Some(Renew {
        identity: id_from_hex(&asked.identity)?,
        device: read_key(&asked.device)?,
        last: id_from_hex(&asked.last)?,
    })
}

/// `POST /j/<journal>/renewed`: the signed cert.
pub fn read_renewed(body: &[u8]) -> Option<Vec<u8>> {
    let asked: RenewedAsk = serde_json::from_slice(body).ok()?;
    from_hex(&asked.entry)
}

/// A public key as 64 lowercase hex digits.
pub fn read_key(text: &str) -> Option<PublicKey> {
    if text.len() != 64 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    PublicKey::from_bytes(&from_hex(text)?).ok()
}

/// Both or neither. Some(None) is no invite; None is a bad ask.
fn read_invite(entry: Option<&str>, sig: Option<&str>) -> Option<Option<InviteProof>> {
    match (entry, sig) {
        (None, None) => Some(None),
        (Some(entry), Some(sig)) => Some(Some(InviteProof {
            invite: id_from_hex(entry)?,
            sig: Signature::from_bytes(&from_hex(sig)?).ok()?,
        })),
        _ => None,
    }
}

fn web_write_of(asked: PrepareAsk) -> Option<WebWrite> {
    let PrepareAsk {
        topic,
        post,
        title,
        text,
        star,
        edit,
        delete,
        join,
        invite,
        invite_sig,
        invite_pub,
        uses,
        ..
    } = asked;
    let others = [&topic, &post, &title, &text, &edit, &delete];
    let only_these = |more: bool| more && star.is_none() && others.iter().all(|f| f.is_none());
    if let Some(key) = invite_pub {
        let alone = only_these(join.is_none() && invite.is_none() && invite_sig.is_none());
        return alone.then_some(WebWrite::Invite {
            invite_pub: read_key(&key)?,
            uses: uses?,
        });
    }
    if uses.is_some() {
        return None;
    }
    if join == Some(true) {
        let invite = read_invite(invite.as_deref(), invite_sig.as_deref())?;
        return only_these(true).then_some(WebWrite::Join { invite });
    }
    if join.is_some() || invite.is_some() || invite_sig.is_some() {
        return None;
    }
    let write = match (topic, post, star, edit, delete) {
        (Some(topic), None, None, None, None) => WebWrite::Post {
            topic: id_from_hex(&topic)?,
            title: title?,
            text: text?,
        },
        (None, Some(post), None, None, None) if title.is_none() => WebWrite::Comment {
            post: id_from_hex(&post)?,
            text: text?,
        },
        (None, Some(post), Some(on), None, None) if title.is_none() && text.is_none() => {
            WebWrite::Star {
                post: id_from_hex(&post)?,
                on,
            }
        }
        (None, None, None, Some(target), None) => WebWrite::Edit {
            target: id_from_hex(&target)?,
            title,
            text: text?,
        },
        (None, None, None, None, Some(target)) if title.is_none() && text.is_none() => {
            WebWrite::Delete {
                target: id_from_hex(&target)?,
            }
        }
        _ => return None,
    };
    Some(write)
}
