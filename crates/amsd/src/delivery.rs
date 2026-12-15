use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

use crate::{
    store::{
        Context, Observer, Principal, Result, conflict, fingerprint, forbidden, id, missing,
        new_capability, read_observer, reference, sha256, unauthorized,
    },
    wire::{Basis, CloseObserver, Fetch, OpenObserver, Receipt},
};

impl Context<'_> {
    pub fn open_observer(&self, binding_id: &str, input: OpenObserver) -> Result<Value> {
        self.principal.require("supervisor")?;
        reference(&input.native_turn_ref)?;
        let binding = self.binding(binding_id)?;
        if binding.launch != input.launch_ref {
            return Err(forbidden("launch_mismatch"));
        }
        if binding.generation != input.generation || binding.phase != "active" {
            return Err(conflict("stale_generation"));
        }
        let inbox = binding.inbox.ok_or_else(|| conflict("binding_pending"))?;
        if self.address(inbox)?.session_ref != input.observed_session_ref {
            return Err(forbidden("session_mismatch"));
        }
        if binding.grant_until.unwrap_or(binding.ticket_until) <= self.now {
            return Err(unauthorized());
        }
        let already_issued: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM receipt_observers
             WHERE binding_id = ?1 AND generation = ?2 AND native_turn_ref = ?3)",
            params![binding_id, input.generation, input.native_turn_ref],
            |r| r.get(0),
        )?;
        if already_issued {
            return Err(conflict("observer_already_issued"));
        }
        self.db.execute(
            "UPDATE receipt_observers SET closed = 1
             WHERE binding_id = ?1 AND generation = ?2 AND closed = 0 AND expires_at <= ?3",
            params![binding_id, input.generation, self.now],
        )?;
        if self
            .active_observer(binding_id, input.generation)?
            .is_some()
        {
            return Err(conflict("turn_already_open"));
        }
        let observer_id = id();
        let grant = new_capability();
        let expiry = (self.now + 300).min(binding.grant_until.unwrap_or(i64::MAX));
        self.db.execute(
            "INSERT INTO receipt_observers(id, binding_id, generation, native_turn_ref, grant_digest, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![observer_id, binding_id, input.generation, input.native_turn_ref, sha256(&grant), expiry],
        )?;
        Ok(json!({"observer_id": observer_id, "observer_grant": grant, "expires_at": expiry}))
    }

    pub fn close_observer(&self, observer_id: &str, input: CloseObserver) -> Result<()> {
        self.principal.require("supervisor")?;
        let scope = format!("close_observer:{observer_id}");
        let hash = fingerprint((input.generation, &input.native_turn_ref));
        if self.replay(&scope, &input.operation_id, &hash)?.is_some() {
            return Ok(());
        }
        let observer = self
            .db
            .query_row(
                "SELECT id, binding_id, generation, native_turn_ref, expires_at, closed
             FROM receipt_observers WHERE id = ?1",
                [observer_id],
                read_observer,
            )
            .optional()?
            .ok_or_else(missing)?;
        if observer.generation != input.generation || observer.turn != input.native_turn_ref {
            return Err(conflict("stale_observer"));
        }
        self.db.execute(
            "UPDATE receipt_observers SET closed = 1 WHERE id = ?1",
            [observer_id],
        )?;
        self.remember(&scope, &input.operation_id, &hash, &Value::Null)
    }

    pub fn fetch(&self, message_id: &str, input: Fetch) -> Result<Value> {
        let binding = self.shim()?;
        let inbox = binding.inbox.ok_or_else(|| conflict("binding_pending"))?;
        reference(&input.operation_id)?;
        let message = self.db.query_row(
            "SELECT m.recipient_id, s.text FROM messages m JOIN send_requests s ON s.id = m.confirmation_id
             WHERE m.id = ?1",
            [message_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        ).optional()?.ok_or_else(missing)?;
        if message.0 != inbox {
            return Err(forbidden("wrong_inbox"));
        }
        let observer = self.active_observer(&binding.id, binding.generation)?;
        let observer_id = observer.as_ref().map(|observer| observer.id.as_str());
        let turn = observer.as_ref().map(|observer| observer.turn.as_str());
        let saved = self
            .db
            .query_row(
                "SELECT id, message_id, observer_id FROM fetch_attempts
             WHERE binding_id = ?1 AND generation = ?2 AND operation_id = ?3",
                params![binding.id, binding.generation, input.operation_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((attempt, previous_message, previous_observer)) = saved {
            if previous_message != message_id || previous_observer.as_deref() != observer_id {
                return Err(conflict("idempotency_conflict"));
            }
            return Ok(json!({
                "id": message_id, "text": message.1, "attempt_id": attempt, "receipt_nonce": self.nonce(&attempt),
            }));
        }
        let attempt = id();
        let nonce = self.nonce(&attempt);
        self.db.execute(
            "INSERT INTO fetch_attempts(id, message_id, recipient_id, binding_id, generation, observer_id,
                    native_turn_ref, operation_id, payload_digest, nonce_digest)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![attempt, message_id, inbox, binding.id, binding.generation, observer_id,
                    turn, input.operation_id, sha256(&message.1), sha256(&nonce)],
        )?;
        self.db.execute(
            "INSERT INTO delivery_events(message_id, at, state, attempt_id) VALUES (?1, ?2, 'fetched', ?3)",
            params![message_id, self.now, attempt],
        )?;
        Ok(
            json!({"id": message_id, "text": message.1, "attempt_id": attempt, "receipt_nonce": nonce}),
        )
    }

    pub fn receive(&self, proof: Receipt) -> Result<Value> {
        self.principal.require("observer")?;
        let Principal::Observer(observer) = &self.principal else {
            unreachable!()
        };
        if observer.until <= self.now || observer.closed {
            return Err(unauthorized());
        }
        let binding = self.binding(&observer.binding_id)?;
        if binding.phase != "active"
            || binding.generation != observer.generation
            || binding.grant_until.is_none_or(|until| until <= self.now)
        {
            return Err(conflict("stale_generation"));
        }
        if observer.turn != proof.native_turn_ref {
            return Err(conflict("turn_mismatch"));
        }
        reference(&proof.call_ref)?;
        let inbox = binding.inbox.ok_or_else(|| conflict("binding_pending"))?;
        let data = self
            .db
            .query_row(
                "SELECT message_id, payload_digest, nonce_digest FROM fetch_attempts
             WHERE id = ?1 AND binding_id = ?2 AND generation = ?3 AND recipient_id = ?4
               AND observer_id = ?5 AND native_turn_ref = ?6",
                params![
                    proof.attempt_id,
                    binding.id,
                    binding.generation,
                    inbox,
                    observer.id,
                    observer.turn
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| conflict("attempt_mismatch"))?;
        let digest = match proof.basis {
            Basis::RuntimeConfirm => &data.1,
            Basis::TurnEvidence => &data.2,
        };
        if *digest != proof.evidence_digest {
            return Err(conflict("evidence_mismatch"));
        }
        let previous_call = self
            .db
            .query_row(
                "SELECT attempt_id FROM receipts WHERE observer_id = ?1 AND call_ref = ?2",
                params![observer.id, proof.call_ref],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        if previous_call.is_some_and(|attempt| attempt != proof.attempt_id) {
            return Err(conflict("call_already_used"));
        }
        let previous_receipt = self
            .db
            .query_row(
                "SELECT id FROM receipts WHERE message_id = ?1 AND recipient_id = ?2",
                params![data.0, inbox],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        if let Some(receipt_id) = previous_receipt {
            return Ok(json!({"receipt_id": receipt_id, "state": "received"}));
        }
        let receipt_id = id();
        let basis = proof.basis.as_str();
        self.db.execute(
            "INSERT INTO receipts(id, attempt_id, observer_id, message_id, recipient_id, call_ref, basis)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![receipt_id, proof.attempt_id, observer.id, data.0, inbox, proof.call_ref, basis],
        )?;
        self.db.execute(
            "INSERT INTO delivery_events(message_id, at, state, attempt_id, basis)
             VALUES (?1, ?2, 'received', ?3, ?4)",
            params![data.0, self.now, proof.attempt_id, basis],
        )?;
        Ok(json!({"receipt_id": receipt_id, "state": "received"}))
    }

    fn active_observer(&self, binding_id: &str, generation: i64) -> Result<Option<Observer>> {
        Ok(self.db.query_row(
            "SELECT id, binding_id, generation, native_turn_ref, expires_at, closed
             FROM receipt_observers WHERE binding_id = ?1 AND generation = ?2 AND closed = 0 AND expires_at > ?3",
            params![binding_id, generation, self.now], read_observer,
        ).optional()?)
    }
}
