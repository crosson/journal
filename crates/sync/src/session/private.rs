//! The login steps of a session, for private journals (SPEC §14.7).
//!
//! Answerer: SUBSCRIBE in → CHALLENGE out; their AUTH in → our AUTH and
//! SUBSCRIBED out. Opener: CHALLENGE in → our AUTH out; their AUTH in →
//! checked before SUBSCRIBED may start the sync.

use journal_core::{Id, PublicKey};

use super::login::{Auth, check_auth, may_log_in, new_nonce, our_auth};
use super::{Local, Misbehavior, Session, SessionError, Side};
use crate::wire::{Message, NONCE_LEN};

/// Where a session is in logging in.
pub(super) enum Login {
    NotYet,
    /// We sent this nonce in a challenge and wait for their answer.
    Challenged {
        nonce: [u8; NONCE_LEN],
    },
    /// We answered their challenge with this nonce of ours, and wait for
    /// their answer to it.
    Answered {
        nonce: [u8; NONCE_LEN],
    },
    /// They proved they are a member, with this device.
    Member {
        identity: Id,
        device: PublicKey,
    },
}

impl Session {
    /// Answerer: a private journal was asked for. Ask who they are.
    pub(super) fn challenge(&mut self, local: &Local) -> Result<Vec<Message>, SessionError> {
        // We can't prove we are a member, so we share nothing.
        if local.me.is_none() {
            self.closed = true;
            return Ok(vec![Message::NoJournal]);
        }
        let nonce = new_nonce()?;
        self.login = Login::Challenged { nonce };
        Ok(vec![Message::Challenge { nonce }])
    }

    /// Opener: they asked who we are. Answer, with a nonce for them.
    pub(super) fn challenged(
        &mut self,
        their_nonce: &[u8; NONCE_LEN],
        local: &Local,
    ) -> Result<Vec<Message>, SessionError> {
        let fresh = matches!(self.login, Login::NotYet) && !self.subscribed;
        if !fresh || !matches!(self.side, Side::Opener { .. }) {
            return Err(Misbehavior::OutOfOrder.into());
        }
        let nonce = new_nonce()?;
        let Some(answer) = our_auth(local, &self.nodes, their_nonce, &nonce)? else {
            self.closed = true;
            return Ok(vec![Message::Bye]);
        };
        self.login = Login::Answered { nonce };
        Ok(vec![answer])
    }

    /// Either side: their answer to our nonce.
    pub(super) fn authed(
        &mut self,
        auth: &Auth,
        local: &mut Local,
    ) -> Result<Vec<Message>, SessionError> {
        let our_nonce = match self.login {
            Login::Challenged { nonce } | Login::Answered { nonce } => nonce,
            Login::NotYet | Login::Member { .. } => {
                return Err(Misbehavior::OutOfOrder.into());
            }
        };
        if !check_auth(local, &self.nodes, &our_nonce, auth)? {
            return Ok(self.shut_out());
        }
        self.login = Login::Member {
            identity: *auth.identity,
            device: *auth.device,
        };
        if matches!(self.side, Side::Opener { .. }) {
            return Ok(Vec::new());
        }
        // Answerer: now prove ourselves too, then let them in.
        let Some(answer) = our_auth(local, &self.nodes, auth.nonce, &our_nonce)? else {
            return Ok(self.shut_out());
        };
        let mut out = vec![answer];
        out.extend(self.accept(local)?);
        Ok(out)
    }

    /// Public journals are open to all. In a private one, the peer must
    /// still be a member with a good device (SPEC §14.7).
    pub(super) fn still_allowed(&self, local: &Local) -> bool {
        if !local.store.is_private() {
            return true;
        }
        match &self.login {
            Login::Member { identity, device } => may_log_in(local, identity, device),
            _ => false,
        }
    }

    /// End the session without sharing anything more.
    pub(super) fn shut_out(&mut self) -> Vec<Message> {
        self.closed = true;
        vec![Message::NoJournal]
    }
}
