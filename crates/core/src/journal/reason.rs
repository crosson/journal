//! Reason codes for mod actions, and the sweep choice for revokes (SPEC §6.2).

use crate::error::JournalError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasonCode {
    Spam,
    OffTopic,
    Rules,
    Other,
}

/// What a revoke does to everything the removed people wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sweep {
    #[default]
    None,
    Hide,
    Prune,
}

impl ReasonCode {
    pub fn name(&self) -> &'static str {
        match self {
            ReasonCode::Spam => "spam",
            ReasonCode::OffTopic => "off_topic",
            ReasonCode::Rules => "rules",
            ReasonCode::Other => "other",
        }
    }

    pub fn from_name(name: &str) -> Result<ReasonCode, JournalError> {
        match name {
            "spam" => Ok(ReasonCode::Spam),
            "off_topic" => Ok(ReasonCode::OffTopic),
            "rules" => Ok(ReasonCode::Rules),
            "other" => Ok(ReasonCode::Other),
            _ => Err(JournalError::UnknownReason),
        }
    }
}

impl Sweep {
    pub fn name(&self) -> &'static str {
        match self {
            Sweep::None => "none",
            Sweep::Hide => "hide",
            Sweep::Prune => "prune",
        }
    }

    pub fn from_name(name: &str) -> Result<Sweep, JournalError> {
        match name {
            "none" => Ok(Sweep::None),
            "hide" => Ok(Sweep::Hide),
            "prune" => Ok(Sweep::Prune),
            _ => Err(JournalError::UnknownSweep),
        }
    }
}
