use rusqlite::{OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::{
    store::{
        Context, Principal, Result, conflict, fingerprint, forbidden, id, invalid, missing,
        reference,
    },
    wire::{Address, Choice, Decision, Query, Send},
};

struct Confirmation {
    seq: i64,
    id: String,
    binding: String,
    generation: i64,
    sender: i64,
    recipient: i64,
    text: String,
    reason: String,
    digest: String,
    created: i64,
    expires: i64,
    state: String,
}

fn confirmation_row(r: &Row<'_>) -> rusqlite::Result<Confirmation> {
    Ok(Confirmation {
        seq: r.get(0)?,
        id: r.get(1)?,
        binding: r.get(2)?,
        generation: r.get(3)?,
        sender: r.get(4)?,
        recipient: r.get(5)?,
        text: r.get(6)?,
        reason: r.get(7)?,
        digest: r.get(8)?,
        created: r.get(9)?,
        expires: r.get(10)?,
        state: r.get(11)?,
    })
}

impl Context<'_> {
    pub fn request_send(&self, input: Send) -> Result<Value> {
        let binding = self.shim()?;
        let sender = binding.inbox.ok_or_else(|| conflict("binding_pending"))?;
        reference(&input.operation_id)?;
        if input.text.trim().is_empty() || input.text.len() > 8192 {
            return Err(invalid("invalid_message_text"));
        }
        if input.reason.trim().is_empty() || input.reason.chars().count() > 512 {
            return Err(invalid("invalid_reason"));
        }
        if self.address(binding.peer)? != input.recipient_ref {
            return Err(forbidden("wrong_recipient"));
        }
        let hash = fingerprint((
            sender,
            &binding.id,
            binding.generation,
            "ams_send",
            binding.peer,
            &input.text,
            &input.reason,
        ));
        let scope = format!("send:{}:{}", binding.id, binding.generation);
        if let Some(result) = self.replay(&scope, &input.operation_id, &hash)? {
            return Ok(result);
        }
        let confirmation = id();
        let expires = (self.now + 300).min(binding.grant_until.unwrap_or(self.now));
        self.db.execute(
            "INSERT INTO send_requests(id, binding_id, generation, sender_id, recipient_id, operation_id,
                    text, reason, payload_digest, created_at, expires_at, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'pending')",
            params![confirmation, binding.id, binding.generation, sender, binding.peer, input.operation_id,
                    input.text, input.reason, hash, self.now, expires],
        )?;
        let result = json!({"confirmation_id": confirmation, "state": "pending"});
        self.remember(&scope, &input.operation_id, &hash, &result)?;
        Ok(result)
    }

    pub fn pending_confirmations(&self, query: Query) -> Result<Value> {
        self.principal.require("owner")?;
        if query.state.as_deref() != Some("pending") {
            return Err(invalid("expected_pending_state"));
        }
        let mut stmt = self.db.prepare(
            "SELECT s.seq, s.id, s.binding_id, s.generation, s.sender_id, s.recipient_id,
                    s.text, s.reason, s.payload_digest, s.created_at, s.expires_at, s.state
             FROM send_requests s JOIN bindings b ON b.id = s.binding_id
             WHERE s.state = 'pending' AND s.expires_at > ?1
               AND b.phase = 'active' AND b.generation = s.generation AND b.grant_expires_at > ?1
               AND s.seq > ?2 ORDER BY s.seq LIMIT 41",
        )?;
        let rows = stmt
            .query_map(
                params![self.now, query.cursor.unwrap_or(0)],
                confirmation_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let cursor = (rows.len() > 40).then(|| rows[39].seq);
        let items = rows
            .iter()
            .take(40)
            .map(|card| self.card(card, "pending"))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"items": items, "next_cursor": cursor}))
    }

    pub fn confirmation(&self, id: &str) -> Result<Value> {
        self.principal.require("owner")?;
        let card = self.confirmation_record(id)?;
        let state = self.effective_state(&card)?;
        self.card(&card, state)
    }

    pub fn decide(&self, confirmation_id: &str, input: Decision) -> Result<Value> {
        self.principal.require("owner")?;
        let scope = format!("owner:decision:{confirmation_id}");
        let hash = fingerprint((input.decision, &input.payload_digest));
        if let Some(result) = self.replay(&scope, &input.operation_id, &hash)? {
            return Ok(result);
        }
        let card = self.confirmation_record(confirmation_id)?;
        if card.digest != input.payload_digest {
            return Err(conflict("approval_payload_changed"));
        }
        if card.state != "pending" {
            return Err(conflict("already_decided"));
        }
        let state = self.effective_state(&card)?;
        if state != "pending" {
            self.db.execute(
                "UPDATE send_requests SET state = ?1 WHERE id = ?2",
                params![state, confirmation_id],
            )?;
            return Err(conflict(if state == "expired" {
                "confirmation_expired"
            } else {
                "stale_generation"
            }));
        }
        let result =
            match input.decision {
                Choice::Deny => {
                    self.db.execute(
                        "UPDATE send_requests SET state = 'denied' WHERE id = ?1",
                        [confirmation_id],
                    )?;
                    json!({"state": "denied"})
                }
                Choice::Approve => {
                    let message_id = id();
                    self.db.execute(
                    "INSERT INTO messages(id, confirmation_id, sender_id, recipient_id, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![message_id, confirmation_id, card.sender, card.recipient, self.now],
                )?;
                    self.db.execute(
                    "INSERT INTO delivery_events(message_id, at, state) VALUES (?1, ?2, 'sent')",
                    params![message_id, self.now],
                )?;
                    self.db.execute(
                        "UPDATE send_requests SET state = 'approved' WHERE id = ?1",
                        [confirmation_id],
                    )?;
                    json!({"state": "approved", "message_id": message_id})
                }
            };
        self.remember(&scope, &input.operation_id, &hash, &result)?;
        Ok(result)
    }

    fn confirmation_record(&self, id: &str) -> Result<Confirmation> {
        self.db
            .query_row(
                "SELECT seq, id, binding_id, generation, sender_id, recipient_id,
                    text, reason, payload_digest, created_at, expires_at, state
             FROM send_requests WHERE id = ?1",
                [id],
                confirmation_row,
            )
            .optional()?
            .ok_or_else(missing)
    }

    fn effective_state<'a>(&self, card: &'a Confirmation) -> Result<&'a str> {
        if card.state != "pending" {
            return Ok(&card.state);
        }
        if card.expires <= self.now {
            return Ok("expired");
        }
        let binding = self.binding(&card.binding)?;
        if binding.generation != card.generation
            || binding.phase != "active"
            || binding.grant_until.is_none_or(|until| until <= self.now)
        {
            return Ok("invalidated");
        }
        Ok("pending")
    }

    fn card(&self, card: &Confirmation, state: &str) -> Result<Value> {
        let mut result = json!({
            "confirmation_id": card.id, "state": state, "created_at": card.created,
            "expires_at": card.expires,
        });
        if state == "pending" {
            result["sender_ref"] = json!(self.address(card.sender)?);
            result["recipient_ref"] = json!(self.address(card.recipient)?);
            result["text"] = json!(card.text);
            result["reason"] = json!(card.reason);
            result["payload_digest"] = json!(card.digest);
        } else if state == "approved" {
            let message: String = self.db.query_row(
                "SELECT id FROM messages WHERE confirmation_id = ?1",
                [&card.id],
                |r| r.get(0),
            )?;
            result["message_id"] = json!(message);
        }
        Ok(result)
    }

    pub fn inbox(&self, query: Query) -> Result<Value> {
        let selected = match (query.family, query.session_ref) {
            (Some(family), Some(session_ref)) => Some(Address {
                family,
                session_ref,
            }),
            (None, None) => None,
            _ => return Err(invalid("invalid_inbox_address")),
        };
        let owner_view = matches!(self.principal, Principal::Owner);
        let inbox_id = if owner_view {
            let address = selected
                .as_ref()
                .ok_or_else(|| invalid("inbox_address_required"))?;
            let inbox = self.find_address(address)?.ok_or_else(missing)?;
            let enrolled: bool = self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM bindings WHERE inbox_id = ?1 OR peer_id = ?1)",
                [inbox],
                |r| r.get(0),
            )?;
            if !enrolled {
                return Err(missing());
            }
            inbox
        } else {
            let inbox = self
                .shim()?
                .inbox
                .ok_or_else(|| conflict("binding_pending"))?;
            if let Some(address) = &selected
                && *address != self.address(inbox)?
            {
                return Err(forbidden("wrong_inbox"));
            }
            inbox
        };
        let unread = match query.state.as_deref() {
            None | Some("all") => false,
            Some("unread") => true,
            _ => return Err(invalid("invalid_inbox_state")),
        };
        let mut stmt = self.db.prepare(
            "SELECT m.seq, m.id, m.sender_id, m.created_at,
                    CASE WHEN r.id IS NOT NULL THEN 'received'
                         WHEN EXISTS(SELECT 1 FROM fetch_attempts f WHERE f.message_id = m.id)
                         THEN 'fetched' ELSE 'sent' END,
                    CASE WHEN ?4 THEN s.text END
             FROM messages m JOIN send_requests s ON s.id = m.confirmation_id
             LEFT JOIN receipts r ON r.message_id = m.id
             WHERE m.recipient_id = ?1 AND m.seq < ?2 AND (NOT ?3 OR r.id IS NULL)
             ORDER BY m.seq DESC LIMIT 41",
        )?;
        let mut rows = stmt.query(params![
            inbox_id,
            query.cursor.unwrap_or(i64::MAX),
            unread,
            owner_view
        ])?;
        let mut items = Vec::new();
        let mut cursor = None;
        let mut last = 0_i64;
        while let Some(row) = rows.next()? {
            if items.len() == 40 {
                cursor = Some(last);
                break;
            }
            last = row.get(0)?;
            let mut item = json!({
                "id": row.get::<_, String>(1)?, "sender_ref": self.address(row.get(2)?)?,
                "created_at": row.get::<_, i64>(3)?, "state": row.get::<_, String>(4)?,
            });
            if owner_view {
                item["text"] = json!(row.get::<_, String>(5)?);
            }
            items.push(item);
        }
        Ok(json!({"items": items, "next_cursor": cursor}))
    }

    pub fn trail(&self, message_id: &str) -> Result<Value> {
        let own = match &self.principal {
            Principal::Owner => None,
            _ => Some(
                self.shim()?
                    .inbox
                    .ok_or_else(|| conflict("binding_pending"))?,
            ),
        };
        let scope = self
            .db
            .query_row(
                "SELECT sender_id, recipient_id FROM messages WHERE id = ?1",
                [message_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?;
        let (sender, recipient) = scope.ok_or_else(missing)?;
        if own.is_some_and(|inbox| inbox != sender && inbox != recipient) {
            return Err(forbidden("wrong_inbox"));
        }
        let mut stmt = self.db.prepare(
            "SELECT id, at, state, attempt_id, basis FROM delivery_events WHERE message_id = ?1 ORDER BY id",
        )?;
        let events = stmt.query_map([message_id], |r| Ok(json!({
            "id": r.get::<_, i64>(0)?, "at": r.get::<_, i64>(1)?, "state": r.get::<_, String>(2)?,
            "attempt_id": r.get::<_, Option<String>>(3)?, "basis": r.get::<_, Option<String>>(4)?,
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"message_id": message_id, "events": events}))
    }
}
