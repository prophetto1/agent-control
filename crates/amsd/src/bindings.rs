use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

use crate::{
    store::{
        Context, Principal, Result, conflict, fingerprint, forbidden, id, invalid, missing,
        new_capability, path_reference, reference, sha256, unauthorized,
    },
    wire::{Activate, Address, Family, Recover, Reserve, Revoke},
};

impl Context<'_> {
    pub fn reserve(&self, input: Reserve) -> Result<Value> {
        self.principal.require("supervisor")?;
        path_reference(&input.launch_ref)?;
        reference(&input.peer_ref.session_ref)?;
        if let Some(selected) = &input.session_ref {
            reference(selected)?;
            if input.family == input.peer_ref.family && *selected == input.peer_ref.session_ref {
                return Err(invalid("peer_must_be_distinct"));
            }
        }
        let peer = self.find_address(&input.peer_ref)?;
        if let Some(binding) = self.by_launch(&input.launch_ref)? {
            if binding.family != input.family.as_str()
                || binding.selected != input.session_ref
                || Some(binding.peer) != peer
            {
                return Err(conflict("idempotency_conflict"));
            }
            return Err(conflict("bootstrap_recovery_required"));
        }
        if let Some(session_ref) = &input.session_ref {
            let address = Address {
                family: input.family,
                session_ref: session_ref.clone(),
            };
            if let Some(inbox) = self.find_address(&address)? {
                let already_bound: bool = self.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM bindings WHERE inbox_id = ?1)",
                    [inbox],
                    |r| r.get(0),
                )?;
                if already_bound {
                    return Err(conflict("use_existing_binding"));
                }
            }
        }
        let peer = self.ensure_address(&input.peer_ref)?;
        let binding = id();
        let ticket = new_capability();
        let expires = self.now + 120;
        self.db.execute(
            "INSERT INTO bindings(id, launch_ref, family, selected_ref, peer_id,
                 generation, phase, ticket_digest, ticket_expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 'pending', ?6, ?7)",
            params![
                binding,
                input.launch_ref,
                input.family.as_str(),
                input.session_ref,
                peer,
                sha256(&ticket),
                expires
            ],
        )?;
        Ok(json!({"binding_id": binding, "generation": 1, "ticket": ticket, "expires_at": expires}))
    }

    pub fn binding_metadata(&self, launch: &str) -> Result<Value> {
        self.principal.require("supervisor")?;
        let binding = self.by_launch(launch)?.ok_or_else(missing)?;
        let canonical = binding.inbox.map(|inbox| self.address(inbox)).transpose()?;
        let ticket_state = if binding.phase == "revoked" {
            "revoked"
        } else if binding.spent {
            "spent"
        } else if binding.ticket_until <= self.now {
            "expired"
        } else if binding.phase == "pending" {
            "pending"
        } else {
            "available"
        };
        Ok(json!({
            "binding_id": binding.id, "generation": binding.generation,
            "session_ref": canonical.map(|address| address.session_ref).or(binding.selected),
            "phase": binding.phase, "ticket_state": ticket_state, "expires_at": binding.ticket_until,
        }))
    }

    pub fn activate(&self, binding_id: &str, input: Activate) -> Result<()> {
        self.principal.require("supervisor")?;
        reference(&input.observed_session_ref)?;
        let binding = self.binding(binding_id)?;
        if binding.launch != input.launch_ref {
            return Err(forbidden("launch_mismatch"));
        }
        if binding.generation != input.generation || binding.phase == "revoked" {
            return Err(conflict("stale_generation"));
        }
        let family = match binding.family.as_str() {
            "codex" => Family::Codex,
            "hermes" => Family::Hermes,
            _ => return Err(conflict("invalid_persisted_family")),
        };
        let address = Address {
            family,
            session_ref: input.observed_session_ref,
        };
        if let Some(selected) = &binding.selected
            && *selected != address.session_ref
        {
            return Err(forbidden("session_mismatch"));
        }
        let existing = self.find_address(&address)?;
        if let Some(inbox) = binding.inbox
            && Some(inbox) != existing
        {
            return Err(forbidden("session_mismatch"));
        }
        if binding.phase == "active" {
            return Ok(());
        }
        if binding.ticket_until <= self.now {
            return Err(conflict("bootstrap_recovery_required"));
        }
        if existing == Some(binding.peer) {
            return Err(invalid("peer_must_be_distinct"));
        }
        if let Some(inbox) = existing {
            let unavailable: bool = self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM bindings WHERE inbox_id = ?1 AND id <> ?2)",
                params![inbox, binding_id],
                |r| r.get(0),
            )?;
            if unavailable {
                return Err(conflict("use_existing_binding"));
            }
        }
        let inbox = self.ensure_address(&address)?;
        self.db.execute(
            "UPDATE bindings SET inbox_id = ?1, phase = 'active' WHERE id = ?2",
            params![inbox, binding_id],
        )?;
        Ok(())
    }

    pub fn redeem(&self, token: Option<&str>) -> Result<Value> {
        if !matches!(self.principal, Principal::Unknown) {
            return Err(forbidden("wrong_credential_audience"));
        }
        let token = token.ok_or_else(unauthorized)?;
        let (binding_id, phase, spent, ticket_until, generation) = self.db.query_row(
            "SELECT id, phase, spent, ticket_expires_at, generation FROM bindings WHERE ticket_digest = ?1",
            [sha256(token)], |r| Ok((
                r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?,
                r.get::<_, i64>(3)?, r.get::<_, i64>(4)?,
            )),
        ).optional()?.ok_or_else(unauthorized)?;
        if phase == "revoked" {
            return Err(unauthorized());
        }
        if spent || ticket_until <= self.now {
            return Err(conflict("bootstrap_recovery_required"));
        }
        if phase == "pending" {
            return Err(conflict("binding_pending"));
        }
        let grant = new_capability();
        let expires = self.now + 1800;
        self.db.execute(
            "UPDATE bindings SET spent = 1, grant_digest = ?1, grant_expires_at = ?2 WHERE id = ?3",
            params![sha256(&grant), expires, binding_id],
        )?;
        Ok(
            json!({"grant": grant, "binding_id": binding_id, "generation": generation, "expires_at": expires}),
        )
    }

    pub fn recover(&self, binding_id: &str, input: Recover) -> Result<Value> {
        self.principal.require("supervisor")?;
        let binding = self.binding(binding_id)?;
        let hash = fingerprint((&input.launch_ref, input.expected_generation));
        let scope = format!("recover:{binding_id}");
        if binding.launch != input.launch_ref {
            return Err(forbidden("launch_mismatch"));
        }
        if self.replay(&scope, &input.operation_id, &hash)?.is_some() {
            return Err(conflict("bootstrap_recovery_required"));
        }
        if binding.generation != input.expected_generation {
            return Err(conflict("stale_generation"));
        }
        let generation = binding
            .generation
            .checked_add(1)
            .ok_or_else(|| conflict("generation_exhausted"))?;
        let ticket = new_capability();
        let expires = self.now + 120;
        self.invalidate_generation(binding_id, binding.generation)?;
        self.db.execute(
            "UPDATE bindings SET generation = ?1, phase = 'pending', ticket_digest = ?2,
              ticket_expires_at = ?3, spent = 0, grant_digest = NULL, grant_expires_at = NULL WHERE id = ?4",
            params![generation, sha256(&ticket), expires, binding_id],
        )?;
        self.remember(
            &scope,
            &input.operation_id,
            &hash,
            &json!({"generation": generation}),
        )?;
        Ok(
            json!({"binding_id": binding_id, "generation": generation, "ticket": ticket, "expires_at": expires}),
        )
    }

    pub fn revoke(&self, binding_id: &str, input: Revoke) -> Result<()> {
        if !matches!(self.principal, Principal::Owner) {
            self.principal.require("supervisor")?;
        }
        let binding = self.binding(binding_id)?;
        let scope = format!("revoke:{binding_id}");
        let hash = fingerprint(input.generation);
        if self.replay(&scope, &input.operation_id, &hash)?.is_some() {
            return Ok(());
        }
        if input.generation != binding.generation {
            return Err(conflict("stale_generation"));
        }
        self.invalidate_generation(binding_id, input.generation)?;
        self.db.execute(
            "UPDATE bindings SET phase = 'revoked', grant_digest = NULL WHERE id = ?1",
            [binding_id],
        )?;
        self.remember(&scope, &input.operation_id, &hash, &Value::Null)
    }

    fn invalidate_generation(&self, binding: &str, generation: i64) -> Result<()> {
        self.db.execute(
            "UPDATE receipt_observers SET closed = 1 WHERE binding_id = ?1 AND generation = ?2 AND closed = 0",
            params![binding, generation],
        )?;
        self.db.execute(
            "UPDATE send_requests SET state = 'invalidated'
             WHERE binding_id = ?1 AND generation = ?2 AND state = 'pending'",
            params![binding, generation],
        )?;
        Ok(())
    }
}
