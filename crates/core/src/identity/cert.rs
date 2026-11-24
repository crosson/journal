//! Device certificates: what a device key may do (SPEC §4.4).

use crate::cbor::Value;
use crate::error::IdentityError;
use crate::fields::{field, get_public_key, get_text, get_u64, id_value};
use crate::id::Id;
use crate::keys::PublicKey;
use crate::limits::MAX_LABEL_CHARS;
use crate::registry::device_cert_key as key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    App,
    Web,
    Seed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Post,
    Comment,
    Star,
    Edit,
    Delete,
    Invite,
    Moderate,
    Sync,
}

/// Which journals a cert covers. `All` is the default, for privacy (SPEC §4.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalScope {
    All,
    Only(Vec<Id>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCert {
    pub device_pub: PublicKey,
    pub kind: DeviceKind,
    pub label: String,
    pub journals: JournalScope,
    pub actions: Vec<Action>,
    /// Claimed time in ms since epoch, like the envelope `ts`.
    pub expires: u64,
}

impl DeviceKind {
    pub fn name(&self) -> &'static str {
        match self {
            DeviceKind::App => "app",
            DeviceKind::Web => "web",
            DeviceKind::Seed => "seed",
        }
    }

    pub fn from_name(name: &str) -> Result<DeviceKind, IdentityError> {
        match name {
            "app" => Ok(DeviceKind::App),
            "web" => Ok(DeviceKind::Web),
            "seed" => Ok(DeviceKind::Seed),
            _ => Err(IdentityError::UnknownKind),
        }
    }

    /// Web keys never moderate. Seed keys only sync.
    pub fn allows(&self, action: Action) -> bool {
        match self {
            DeviceKind::App => true,
            DeviceKind::Web => action != Action::Moderate,
            DeviceKind::Seed => action == Action::Sync,
        }
    }
}

impl Action {
    pub fn name(&self) -> &'static str {
        match self {
            Action::Post => "post",
            Action::Comment => "comment",
            Action::Star => "star",
            Action::Edit => "edit",
            Action::Delete => "delete",
            Action::Invite => "invite",
            Action::Moderate => "moderate",
            Action::Sync => "sync",
        }
    }

    pub fn from_name(name: &str) -> Result<Action, IdentityError> {
        match name {
            "post" => Ok(Action::Post),
            "comment" => Ok(Action::Comment),
            "star" => Ok(Action::Star),
            "edit" => Ok(Action::Edit),
            "delete" => Ok(Action::Delete),
            "invite" => Ok(Action::Invite),
            "moderate" => Ok(Action::Moderate),
            "sync" => Ok(Action::Sync),
            _ => Err(IdentityError::UnknownAction),
        }
    }
}

impl DeviceCert {
    pub fn to_value(&self) -> Value {
        let journals = match &self.journals {
            JournalScope::All => Value::Text("*".to_string()),
            JournalScope::Only(ids) => Value::Array(ids.iter().map(id_value).collect()),
        };
        let actions = self
            .actions
            .iter()
            .map(|a| Value::Text(a.name().to_string()))
            .collect();
        Value::Map(vec![
            (
                Value::Uint(key::DEVICE_PUB),
                Value::Bytes(self.device_pub.as_bytes().to_vec()),
            ),
            (
                Value::Uint(key::KIND),
                Value::Text(self.kind.name().to_string()),
            ),
            (Value::Uint(key::LABEL), Value::Text(self.label.clone())),
            (Value::Uint(key::JOURNALS), journals),
            (Value::Uint(key::ACTIONS), Value::Array(actions)),
            (Value::Uint(key::EXPIRES), Value::Uint(self.expires)),
        ])
    }

    pub fn from_value(facts: &Value) -> Result<DeviceCert, IdentityError> {
        let cert = DeviceCert {
            device_pub: get_public_key(facts, key::DEVICE_PUB)?,
            kind: DeviceKind::from_name(get_text(facts, key::KIND)?)?,
            label: get_text(facts, key::LABEL)?.to_string(),
            journals: read_scope(field(facts, key::JOURNALS)?)?,
            actions: read_actions(field(facts, key::ACTIONS)?)?,
            expires: get_u64(facts, key::EXPIRES)?,
        };
        cert.check()?;
        Ok(cert)
    }

    /// Rules that need only the cert itself.
    pub fn check(&self) -> Result<(), IdentityError> {
        check_label(&self.label)?;
        check_scope(&self.journals)?;
        check_actions(self.kind, &self.actions)
    }

    pub fn covers(&self, journal: &Id, action: Action) -> bool {
        let journal_ok = match &self.journals {
            JournalScope::All => true,
            JournalScope::Only(ids) => ids.contains(journal),
        };
        journal_ok && self.actions.contains(&action)
    }
}

fn read_scope(value: &Value) -> Result<JournalScope, IdentityError> {
    match value {
        Value::Text(text) if text == "*" => Ok(JournalScope::All),
        Value::Array(items) => {
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                let Value::Bytes(bytes) = item else {
                    return Err(IdentityError::BadJournals);
                };
                ids.push(Id::from_bytes(bytes)?);
            }
            Ok(JournalScope::Only(ids))
        }
        _ => Err(IdentityError::BadJournals),
    }
}

fn read_actions(value: &Value) -> Result<Vec<Action>, IdentityError> {
    let Value::Array(items) = value else {
        return Err(IdentityError::BadActions);
    };
    let mut actions = Vec::with_capacity(items.len());
    for item in items {
        let Value::Text(name) = item else {
            return Err(IdentityError::BadActions);
        };
        actions.push(Action::from_name(name)?);
    }
    Ok(actions)
}

/// Labels are display only, but must still be short and safe to show.
fn check_label(label: &str) -> Result<(), IdentityError> {
    if label.chars().count() > MAX_LABEL_CHARS || label.chars().any(char::is_control) {
        return Err(IdentityError::BadLabel);
    }
    Ok(())
}

fn check_scope(scope: &JournalScope) -> Result<(), IdentityError> {
    let JournalScope::Only(ids) = scope else {
        return Ok(());
    };
    if ids.is_empty() {
        return Err(IdentityError::BadJournals);
    }
    for (i, id) in ids.iter().enumerate() {
        if ids[..i].contains(id) {
            return Err(IdentityError::BadJournals);
        }
    }
    Ok(())
}

fn check_actions(kind: DeviceKind, actions: &[Action]) -> Result<(), IdentityError> {
    if actions.is_empty() {
        return Err(IdentityError::BadActions);
    }
    for (i, action) in actions.iter().enumerate() {
        if actions[..i].contains(action) {
            return Err(IdentityError::BadActions);
        }
        if !kind.allows(*action) {
            return Err(IdentityError::ActionNotAllowedForKind);
        }
    }
    Ok(())
}
