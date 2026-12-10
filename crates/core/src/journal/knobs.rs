//! Journal knobs: the settings the protocol enforces (SPEC §6.5, §13.4).

use crate::cbor::Value;
use crate::error::{EntryError, JournalError};
use crate::fields::{optional_bool, optional_text, optional_uint};
use crate::limits::{MAX_INVITE_QUOTA, MAX_POST_BYTES, MAX_PROBATION_POSTS};
use crate::registry::{PROTOCOL_LEVEL, knob_key as key};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Open,
    Invite,
    Approval,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Images {
    Off,
    Click,
}

/// Every knob. Genesis must list them all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Knobs {
    pub protocol: u16,
    pub visibility: Visibility,
    pub admission: Admission,
    pub invite_quota: u16,
    pub probation_posts: u16,
    pub probation_approval: bool,
    pub post_max_bytes: u32,
    pub archive_warn_bytes: u64,
    pub images: Images,
}

/// The knobs a `journal.knobs` entry changes. Visibility is not here: it is
/// set once, in genesis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KnobChanges {
    pub protocol: Option<u16>,
    pub admission: Option<Admission>,
    pub invite_quota: Option<u16>,
    pub probation_posts: Option<u16>,
    pub probation_approval: Option<bool>,
    pub post_max_bytes: Option<u32>,
    pub archive_warn_bytes: Option<u64>,
    pub images: Option<Images>,
}

impl Knobs {
    /// The defaults from SPEC §13.4, for a new journal.
    pub fn defaults() -> Knobs {
        Knobs {
            protocol: PROTOCOL_LEVEL,
            visibility: Visibility::Public,
            admission: Admission::Invite,
            invite_quota: 5,
            probation_posts: 3,
            probation_approval: true,
            post_max_bytes: 32 * 1024,
            archive_warn_bytes: 256 * 1024 * 1024,
            images: Images::Off,
        }
    }
}

impl Visibility {
    pub fn name(&self) -> &'static str {
        match self {
            Visibility::Public => "public",
            Visibility::Private => "private",
        }
    }

    pub fn from_name(name: &str) -> Result<Visibility, JournalError> {
        match name {
            "public" => Ok(Visibility::Public),
            "private" => Ok(Visibility::Private),
            _ => Err(JournalError::UnknownVisibility),
        }
    }
}

impl Admission {
    pub fn name(&self) -> &'static str {
        match self {
            Admission::Open => "open",
            Admission::Invite => "invite",
            Admission::Approval => "approval",
        }
    }

    pub fn from_name(name: &str) -> Result<Admission, JournalError> {
        match name {
            "open" => Ok(Admission::Open),
            "invite" => Ok(Admission::Invite),
            "approval" => Ok(Admission::Approval),
            _ => Err(JournalError::UnknownAdmission),
        }
    }
}

impl Knobs {
    /// Read a full set of knobs, as genesis has.
    pub fn from_value(map: &Value) -> Result<Knobs, JournalError> {
        let visibility = match read_visibility(map)? {
            Some(visibility) => visibility,
            None => return Err(missing(key::VISIBILITY)),
        };
        let changes = KnobChanges::read_any(map)?;
        let protocol = changes.protocol.ok_or(missing(key::PROTOCOL))?;
        let images = match (protocol, changes.images) {
            (1, None) => Images::Off,
            (1, Some(_)) => return Err(JournalError::ImagesNeedProtocol),
            (_, Some(images)) => images,
            (_, None) => return Err(missing(key::IMAGES)),
        };
        let knobs = Knobs {
            protocol,
            visibility,
            admission: changes.admission.ok_or(missing(key::ADMISSION))?,
            invite_quota: changes.invite_quota.ok_or(missing(key::INVITE_QUOTA))?,
            probation_posts: changes
                .probation_posts
                .ok_or(missing(key::PROBATION_POSTS))?,
            probation_approval: changes
                .probation_approval
                .ok_or(missing(key::PROBATION_APPROVAL))?,
            post_max_bytes: changes.post_max_bytes.ok_or(missing(key::POST_MAX_BYTES))?,
            archive_warn_bytes: changes
                .archive_warn_bytes
                .ok_or(missing(key::ARCHIVE_WARN_BYTES))?,
            images,
        };
        knobs.check()?;
        Ok(knobs)
    }

    /// Rules that need more than one knob.
    pub fn check(&self) -> Result<(), JournalError> {
        if self.visibility == Visibility::Private && self.admission == Admission::Open {
            return Err(JournalError::OpenWhilePrivate);
        }
        Ok(())
    }

    pub fn to_value(&self) -> Value {
        let mut pairs = vec![(
            Value::Uint(key::VISIBILITY),
            Value::Text(self.visibility.name().to_string()),
        )];
        let all = KnobChanges {
            protocol: Some(self.protocol),
            admission: Some(self.admission),
            invite_quota: Some(self.invite_quota),
            probation_posts: Some(self.probation_posts),
            probation_approval: Some(self.probation_approval),
            post_max_bytes: Some(self.post_max_bytes),
            archive_warn_bytes: Some(self.archive_warn_bytes),
            images: (self.protocol >= 2).then_some(self.images),
        };
        pairs.extend(all.pairs());
        Value::Map(pairs)
    }
}

impl KnobChanges {
    /// Read the knobs a `journal.knobs` entry changes.
    pub fn from_value(map: &Value) -> Result<KnobChanges, JournalError> {
        if read_visibility(map)?.is_some() {
            return Err(JournalError::VisibilityIsFixed);
        }
        KnobChanges::read_any(map)
    }

    pub fn is_empty(&self) -> bool {
        *self == KnobChanges::default()
    }

    pub fn to_value(&self) -> Value {
        Value::Map(self.pairs())
    }

    /// Read every knob except visibility, each one optional and range-checked.
    fn read_any(map: &Value) -> Result<KnobChanges, JournalError> {
        if !matches!(map, Value::Map(_)) {
            return Err(EntryError::NotAMap.into());
        }
        let admission = match optional_text(map, key::ADMISSION)? {
            Some(name) => Some(Admission::from_name(name)?),
            None => None,
        };
        Ok(KnobChanges {
            protocol: read_protocol(map)?,
            admission,
            invite_quota: read_limited(map, key::INVITE_QUOTA, u64::from(MAX_INVITE_QUOTA))?
                .map(to_u16),
            probation_posts: read_limited(
                map,
                key::PROBATION_POSTS,
                u64::from(MAX_PROBATION_POSTS),
            )?
            .map(to_u16),
            probation_approval: optional_bool(map, key::PROBATION_APPROVAL)?,
            post_max_bytes: read_limited(map, key::POST_MAX_BYTES, u64::from(MAX_POST_BYTES))?
                .map(to_u32),
            archive_warn_bytes: optional_uint(map, key::ARCHIVE_WARN_BYTES)?,
            images: read_images(map)?,
        })
    }

    /// The knobs that are set, as map pairs. The encoder sorts them.
    fn pairs(&self) -> Vec<(Value, Value)> {
        let mut pairs = Vec::new();
        let mut push = |k: u64, v: Option<Value>| {
            if let Some(v) = v {
                pairs.push((Value::Uint(k), v));
            }
        };
        push(key::PROTOCOL, self.protocol.map(|n| Value::Uint(n.into())));
        push(
            key::ADMISSION,
            self.admission.map(|a| Value::Text(a.name().to_string())),
        );
        push(
            key::INVITE_QUOTA,
            self.invite_quota.map(|n| Value::Uint(n.into())),
        );
        push(
            key::PROBATION_POSTS,
            self.probation_posts.map(|n| Value::Uint(n.into())),
        );
        push(
            key::PROBATION_APPROVAL,
            self.probation_approval.map(Value::Bool),
        );
        push(
            key::POST_MAX_BYTES,
            self.post_max_bytes.map(|n| Value::Uint(n.into())),
        );
        push(
            key::ARCHIVE_WARN_BYTES,
            self.archive_warn_bytes.map(Value::Uint),
        );
        push(
            key::IMAGES,
            self.images
                .map(|images| Value::Text(images.name().to_string())),
        );
        pairs
    }
}

impl Images {
    pub fn name(&self) -> &'static str {
        match self {
            Images::Off => "off",
            Images::Click => "click",
        }
    }

    pub fn from_name(name: &str) -> Result<Images, JournalError> {
        match name {
            "off" => Ok(Images::Off),
            "click" => Ok(Images::Click),
            _ => Err(JournalError::UnknownImages),
        }
    }
}

fn read_visibility(map: &Value) -> Result<Option<Visibility>, JournalError> {
    match optional_text(map, key::VISIBILITY)? {
        Some(name) => Ok(Some(Visibility::from_name(name)?)),
        None => Ok(None),
    }
}

fn read_images(map: &Value) -> Result<Option<Images>, JournalError> {
    match optional_text(map, key::IMAGES)? {
        Some(name) => Ok(Some(Images::from_name(name)?)),
        None => Ok(None),
    }
}

/// Level 0 is never valid. A level above ours can't be judged yet.
fn read_protocol(map: &Value) -> Result<Option<u16>, JournalError> {
    let Some(level) = optional_uint(map, key::PROTOCOL)? else {
        return Ok(None);
    };
    if level == 0 || level > u64::from(u16::MAX) {
        return Err(JournalError::KnobOutOfRange(key::PROTOCOL));
    }
    if level > u64::from(PROTOCOL_LEVEL) {
        return Err(JournalError::NeedsNewerProtocol);
    }
    Ok(Some(to_u16(level)))
}

fn read_limited(map: &Value, k: u64, max: u64) -> Result<Option<u64>, JournalError> {
    match optional_uint(map, k)? {
        Some(n) if n > max => Err(JournalError::KnobOutOfRange(k)),
        other => Ok(other),
    }
}

// Callers check the range first, so these never clamp in practice.
fn to_u16(n: u64) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

fn to_u32(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn missing(k: u64) -> JournalError {
    JournalError::Entry(EntryError::MissingField(k))
}
