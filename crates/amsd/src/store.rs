use std::{
    fs,
    path::Path,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::StatusCode;
use hmac::{Hmac, Mac};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::wire::{Address, Family};

pub(crate) type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Rejected(StatusCode, &'static str),
    Database(rusqlite::Error),
    Path(std::io::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Path(error)
    }
}

impl Error {
    pub(crate) fn status(&self) -> StatusCode {
        match self {
            Self::Rejected(status, _) => *status,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::Rejected(_, code) => code,
            Self::Database(_) => "store_error",
            Self::Path(_) => "data_path_error",
        }
    }
}

pub(crate) fn invalid(code: &'static str) -> Error {
    Error::Rejected(StatusCode::BAD_REQUEST, code)
}

pub(crate) fn conflict(code: &'static str) -> Error {
    Error::Rejected(StatusCode::CONFLICT, code)
}

pub(crate) fn forbidden(code: &'static str) -> Error {
    Error::Rejected(StatusCode::FORBIDDEN, code)
}

pub(crate) fn missing() -> Error {
    Error::Rejected(StatusCode::NOT_FOUND, "not_found")
}

pub(crate) fn unauthorized() -> Error {
    Error::Rejected(StatusCode::UNAUTHORIZED, "invalid_or_expired_credential")
}

pub(crate) fn id() -> String {
    Uuid::new_v4().simple().to_string()
}

pub fn new_capability() -> String {
    format!("{}{}", id(), id())
}

pub fn sha256(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn fingerprint(value: impl Serialize) -> String {
    sha256(serde_json::to_vec(&value).expect("wire values are serializable"))
}

pub(crate) fn reference(value: &str) -> Result<()> {
    if value.is_empty() || value.len() > 256 || value.chars().any(char::is_control) {
        Err(invalid("invalid_reference"))
    } else {
        Ok(())
    }
}

pub(crate) fn path_reference(value: &str) -> Result<()> {
    reference(value)?;
    if value
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    {
        Ok(())
    } else {
        Err(invalid("invalid_reference"))
    }
}

#[derive(Clone)]
pub(crate) struct Binding {
    pub id: String,
    pub launch: String,
    pub family: String,
    pub selected: Option<String>,
    pub inbox: Option<i64>,
    pub peer: i64,
    pub generation: i64,
    pub phase: String,
    pub ticket_until: i64,
    pub spent: bool,
    pub grant_until: Option<i64>,
}

#[derive(Clone)]
pub(crate) struct Observer {
    pub id: String,
    pub binding_id: String,
    pub generation: i64,
    pub turn: String,
    pub until: i64,
    pub closed: bool,
}

pub(crate) enum Principal {
    Unknown,
    Owner,
    Supervisor,
    Shim(Binding),
    Observer(Observer),
}

impl Principal {
    fn description(&self) -> (&'static str, Option<&str>, Option<i64>) {
        match self {
            Self::Unknown => ("unknown", None, None),
            Self::Owner => ("owner", None, None),
            Self::Supervisor => ("supervisor", None, None),
            Self::Shim(binding) => ("shim", Some(&binding.id), Some(binding.generation)),
            Self::Observer(observer) => (
                "observer",
                Some(&observer.binding_id),
                Some(observer.generation),
            ),
        }
    }

    pub(crate) fn require(&self, authority: &'static str) -> Result<()> {
        if self.description().0 == authority {
            return Ok(());
        }
        match self {
            Self::Unknown => Err(unauthorized()),
            _ => Err(forbidden("wrong_credential_audience")),
        }
    }
}

pub struct Store {
    db: Mutex<Connection>,
    epoch: String,
    owner: String,
    supervisor: String,
    nonce_key: String,
}

impl Store {
    /// Opens a single pilot database. Restart invalidates the previous process's capabilities.
    pub fn open(data_dir: &Path, owner: &str, supervisor: &str) -> Result<Self> {
        if !data_dir.is_absolute() {
            return Err(Error::Path(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the pilot data directory must be absolute",
            )));
        }
        if owner.len() < 32 || supervisor.len() < 32 || owner == supervisor {
            return Err(invalid("invalid_control_credentials"));
        }
        fs::create_dir_all(data_dir)?;
        let mut db = Connection::open(data_dir.join("ams.db"))?;
        db.busy_timeout(Duration::from_secs(4))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;",
        )?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 => {
                tx.execute_batch(include_str!("../migrations/0001_session_inbox.sql"))?;
                tx.pragma_update(None, "user_version", 1)?;
            }
            1 => {}
            _ => return Err(conflict("unsupported_schema")),
        }
        let epoch = id();
        tx.execute(
            "INSERT INTO service_epoch(singleton, instance) VALUES (1, ?1)
             ON CONFLICT(singleton) DO UPDATE SET instance = excluded.instance",
            [&epoch],
        )?;
        tx.execute_batch(
            "UPDATE bindings SET phase = 'revoked', grant_digest = NULL WHERE phase <> 'revoked';
             UPDATE receipt_observers SET closed = 1 WHERE closed = 0;
             UPDATE send_requests SET state = 'invalidated' WHERE state = 'pending';",
        )?;
        tx.commit()?;
        Ok(Self {
            db: Mutex::new(db),
            epoch,
            owner: sha256(owner),
            supervisor: sha256(supervisor),
            nonce_key: new_capability(),
        })
    }

    pub(crate) fn request(
        &self,
        token: Option<&str>,
        request_id: &str,
        event: &str,
        read_only: bool,
        target: Option<&str>,
        dispatch: impl FnOnce(&Context<'_>) -> Result<Option<Value>>,
    ) -> Result<Option<Value>> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| Error::Rejected(StatusCode::INTERNAL_SERVER_ERROR, "store_unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let epoch: String = tx.query_row(
            "SELECT instance FROM service_epoch WHERE singleton = 1",
            [],
            |row| row.get(0),
        )?;
        if epoch != self.epoch {
            return Err(conflict("service_replaced"));
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| conflict("system_clock_invalid"))?
            .as_secs() as i64;
        let principal = self.authorize(&tx, token, now)?;
        let ctx = Context {
            db: &tx,
            principal,
            now,
            nonce_key: &self.nonce_key,
        };
        let outcome = dispatch(&ctx);
        if matches!(outcome, Err(Error::Database(_) | Error::Path(_))) {
            return outcome;
        }
        if !read_only || outcome.is_err() {
            let (actor, binding, generation) = ctx.principal.description();
            let code = outcome.as_ref().err().map_or("ok", Error::code);
            tx.execute(
                "INSERT INTO audit_events(request_id, at, event, actor, binding_id, generation, target_id, outcome)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![request_id, now, event, actor, binding, generation, target, code],
            )?;
        }
        tx.commit()?;
        outcome
    }

    fn authorize(&self, db: &Connection, token: Option<&str>, now: i64) -> Result<Principal> {
        let Some(token) = token else {
            return Ok(Principal::Unknown);
        };
        let digest = sha256(token);
        if bool::from(self.owner.as_bytes().ct_eq(digest.as_bytes())) {
            return Ok(Principal::Owner);
        }
        if bool::from(self.supervisor.as_bytes().ct_eq(digest.as_bytes())) {
            return Ok(Principal::Supervisor);
        }
        let scoped = db.query_row(
            "SELECT id FROM bindings WHERE grant_digest = ?1 AND grant_expires_at > ?2 AND phase = 'active'",
            params![digest, now], |r| r.get::<_, String>(0),
        ).optional()?;
        if let Some(binding) = scoped {
            return Ok(Principal::Shim(
                binding_by(db, "id", &binding)?.ok_or_else(missing)?,
            ));
        }
        // Recognize an issued observer here. The receipt transaction checks its live authority.
        let observer = db
            .query_row(
                "SELECT id, binding_id, generation, native_turn_ref, expires_at, closed
             FROM receipt_observers WHERE grant_digest = ?1",
                [&digest],
                read_observer,
            )
            .optional()?;
        Ok(observer.map_or(Principal::Unknown, Principal::Observer))
    }
}

pub(crate) struct Context<'a> {
    pub db: &'a Connection,
    pub principal: Principal,
    pub now: i64,
    nonce_key: &'a str,
}

impl Context<'_> {
    pub fn binding(&self, id: &str) -> Result<Binding> {
        binding_by(self.db, "id", id)?.ok_or_else(missing)
    }

    pub fn by_launch(&self, launch: &str) -> Result<Option<Binding>> {
        binding_by(self.db, "launch_ref", launch)
    }

    pub fn shim(&self) -> Result<&Binding> {
        self.principal.require("shim")?;
        match &self.principal {
            Principal::Shim(binding) => Ok(binding),
            _ => unreachable!(),
        }
    }

    pub fn address(&self, inbox: i64) -> Result<Address> {
        let (family, session_ref) = self.db.query_row(
            "SELECT family, session_ref FROM inboxes WHERE id = ?1",
            [inbox],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )?;
        let family = match family.as_str() {
            "codex" => Family::Codex,
            "hermes" => Family::Hermes,
            _ => return Err(conflict("invalid_persisted_family")),
        };
        Ok(Address {
            family,
            session_ref,
        })
    }

    pub fn find_address(&self, address: &Address) -> Result<Option<i64>> {
        self.db
            .query_row(
                "SELECT id FROM inboxes WHERE family = ?1 AND session_ref = ?2",
                params![address.family.as_str(), address.session_ref],
                |r| r.get(0),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn ensure_address(&self, address: &Address) -> Result<i64> {
        reference(&address.session_ref)?;
        self.db.execute(
            "INSERT INTO inboxes(family, session_ref) VALUES (?1, ?2)
             ON CONFLICT(family, session_ref) DO NOTHING",
            params![address.family.as_str(), address.session_ref],
        )?;
        self.find_address(address)?.ok_or_else(missing)
    }

    pub fn replay(&self, scope: &str, op: &str, hash: &str) -> Result<Option<Value>> {
        reference(op)?;
        let saved = self
            .db
            .query_row(
                "SELECT fingerprint, result FROM operations WHERE scope = ?1 AND operation_id = ?2",
                params![scope, op],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        match saved {
            Some((stored, _)) if stored != hash => Err(conflict("idempotency_conflict")),
            Some((_, result)) => serde_json::from_str(&result)
                .map(Some)
                .map_err(|_| Error::Rejected(StatusCode::INTERNAL_SERVER_ERROR, "store_error")),
            None => Ok(None),
        }
    }

    pub fn remember(&self, scope: &str, op: &str, hash: &str, result: &Value) -> Result<()> {
        self.db.execute(
            "INSERT INTO operations(scope, operation_id, fingerprint, result) VALUES (?1, ?2, ?3, ?4)",
            params![scope, op, hash, result.to_string()],
        )?;
        Ok(())
    }

    pub fn nonce(&self, attempt_id: &str) -> String {
        // Same-generation retries can reproduce the nonce without persisting it in plaintext.
        let mut mac = Hmac::<Sha256>::new_from_slice(self.nonce_key.as_bytes()).expect("valid key");
        mac.update(attempt_id.as_bytes());
        format!("{:x}", mac.finalize().into_bytes())
    }
}

pub(crate) fn read_observer(row: &rusqlite::Row<'_>) -> rusqlite::Result<Observer> {
    Ok(Observer {
        id: row.get(0)?,
        binding_id: row.get(1)?,
        generation: row.get(2)?,
        turn: row.get(3)?,
        until: row.get(4)?,
        closed: row.get(5)?,
    })
}

fn binding_by(db: &Connection, field: &str, key: &str) -> Result<Option<Binding>> {
    let query = format!(
        "SELECT id, launch_ref, family, selected_ref, inbox_id, peer_id, generation, phase,
                ticket_expires_at, spent, grant_expires_at FROM bindings WHERE {field} = ?1",
    );
    Ok(db
        .query_row(&query, [key], |r| {
            Ok(Binding {
                id: r.get(0)?,
                launch: r.get(1)?,
                family: r.get(2)?,
                selected: r.get(3)?,
                inbox: r.get(4)?,
                peer: r.get(5)?,
                generation: r.get(6)?,
                phase: r.get(7)?,
                ticket_until: r.get(8)?,
                spent: r.get(9)?,
                grant_until: r.get(10)?,
            })
        })
        .optional()?)
}
