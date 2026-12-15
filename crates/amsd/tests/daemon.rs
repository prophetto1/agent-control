use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
};

use amsd::{
    client::{ApiError, Client, Ready, Startup},
    new_capability, sha256,
    wire::Address,
};
use serde_json::{Value, json};
use tempfile::TempDir;

struct Daemon {
    child: Child,
    pipe: Option<ChildStdin>,
    port: u16,
    owner: String,
    supervisor: String,
}

impl Daemon {
    fn start(dir: &TempDir) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_amsd"))
            .arg("--data-dir")
            .arg(dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let Startup { owner, supervisor } = Startup {
            owner: new_capability(),
            supervisor: new_capability(),
        };
        serde_json::to_writer(
            &mut pipe,
            &Startup {
                owner: owner.clone(),
                supervisor: supervisor.clone(),
            },
        )
        .unwrap();
        writeln!(pipe).unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        let Ready { port } = serde_json::from_str(&ready).unwrap();
        Self {
            child,
            pipe: Some(pipe),
            port,
            owner,
            supervisor,
        }
    }

    fn owner(&self) -> Client {
        self.client(&self.owner)
    }

    fn supervisor(&self) -> Client {
        self.client(&self.supervisor)
    }

    fn client(&self, bearer: &str) -> Client {
        Client::new(self.port, bearer.into()).unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.pipe.take();
        // Test a process interruption against a real SQLite WAL.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn field<'a>(obj: &'a Value, key: &str) -> &'a str {
    obj[key]
        .as_str()
        .unwrap_or_else(|| panic!("missing string key {key}"))
}

fn error(result: Result<Value, ApiError>, status: u16, code: &str) {
    let error = result.expect_err("expected a policy denial");
    assert_eq!(error.status, Some(status), "{error}");
    assert_eq!(error.code, code);
    assert!(error.request_id.is_some());
}

async fn reserve(api: &Daemon, session: &str, peer: &str, family: &str, launch: &str) -> Value {
    let peer_family = if family == "codex" { "hermes" } else { "codex" };
    api.supervisor()
        .post(
            "/v1/bindings",
            &json!({
                "family": family, "session_ref": session, "launch_ref": launch,
                "peer_ref": {"family": peer_family, "session_ref": peer},
            }),
        )
        .await
        .unwrap()
}

async fn activate(api: &Daemon, reservation: &Value, session: &str, launch: &str) {
    api.supervisor().post(&format!("/v1/bindings/{}/activate", field(reservation, "binding_id")), &json!({
        "launch_ref": launch, "generation": reservation["generation"], "observed_session_ref": session,
    })).await.unwrap();
}

async fn redeem(api: &Daemon, reservation: &Value) -> Value {
    api.client(field(reservation, "ticket"))
        .post("/v1/bindings/redeem", &json!({}))
        .await
        .unwrap()
}

async fn pair(api: &Daemon) -> (Value, Value) {
    let left = reserve(api, "left", "right", "codex", "launch-left").await;
    let right = reserve(api, "right", "left", "hermes", "launch-right").await;
    activate(api, &left, "left", "launch-left").await;
    activate(api, &right, "right", "launch-right").await;
    (redeem(api, &left).await, redeem(api, &right).await)
}

fn request(operation: &str) -> Value {
    json!({
        "recipient_ref": {"family": "hermes", "session_ref": "right"},
        "text": "Verify the checklist.\nReturn any discrepancies.",
        "reason": "Prepare the handoff", "operation_id": operation,
    })
}

async fn pending(api: &Daemon) -> Value {
    api.owner()
        .get("/v1/confirmations", &[("state", "pending")])
        .await
        .unwrap()
}

async fn approve(api: &Daemon, sender: &Value, operation: &str) -> String {
    let created = api
        .client(field(sender, "grant"))
        .post("/v1/messages", &request(operation))
        .await
        .unwrap();
    let path = format!("/v1/confirmations/{}", field(&created, "confirmation_id"));
    let card = api.owner().get(&path, &[]).await.unwrap();
    let decision = json!({"decision": "approve", "payload_digest": card["payload_digest"], "operation_id": "approve"});
    let sent = api
        .owner()
        .post(&(path + "/decision"), &decision)
        .await
        .unwrap();
    field(&sent, "message_id").into()
}

#[tokio::test]
async fn owner_reopens_exact_card_and_one_committed_decision_survives_daemon_restart() {
    let dir = tempfile::tempdir().unwrap();
    let api = Daemon::start(&dir);
    let (sender, recipient) = pair(&api).await;
    let shim = api.client(field(&sender, "grant"));
    let created = shim.post("/v1/messages", &request("send")).await.unwrap();
    let path = format!("/v1/confirmations/{}", field(&created, "confirmation_id"));
    let queued = pending(&api).await;
    let card = &queued["items"][0];
    assert_eq!(card["text"], request("send")["text"]);
    assert_eq!(card["reason"], "Prepare the handoff");
    assert_eq!(api.owner().get(&path, &[]).await.unwrap(), *card);
    let _: Address = serde_json::from_value(card["sender_ref"].clone()).unwrap();
    assert_eq!(
        shim.post("/v1/messages", &request("send")).await.unwrap(),
        created
    );
    let mut changed = request("send");
    changed["text"] = json!("Changed content");
    error(
        shim.post("/v1/messages", &changed).await,
        409,
        "idempotency_conflict",
    );
    error(
        shim.get("/v1/confirmations", &[("state", "pending")]).await,
        403,
        "wrong_credential_audience",
    );
    error(shim.get(&path, &[]).await, 403, "wrong_credential_audience");
    let destination = api.client(field(&recipient, "grant"));
    assert_eq!(
        destination.get("/v1/inbox", &[]).await.unwrap()["items"],
        json!([])
    );
    error(
        shim.get(
            "/v1/inbox",
            &[("family", "hermes"), ("session_ref", "right")],
        )
        .await,
        403,
        "wrong_inbox",
    );
    let decision = json!({"decision": "approve", "payload_digest": card["payload_digest"], "operation_id": "approve"});
    let decision_path = path.clone() + "/decision";
    let first = api.owner().post(&decision_path, &decision).await.unwrap();
    // Pretend the first HTTP response never reached the desktop.
    let second = api.owner().post(&decision_path, &decision).await.unwrap();
    assert_eq!(first, second);
    let message = field(&second, "message_id");
    assert_eq!(pending(&api).await["items"], json!([]));
    assert_eq!(
        api.owner().get(&path, &[]).await.unwrap()["message_id"],
        message
    );
    assert_eq!(
        destination.get("/v1/inbox", &[]).await.unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let previous_owner = api.owner.clone();
    drop(api);
    let api = Daemon::start(&dir);
    error(
        api.client(&previous_owner).get(&path, &[]).await,
        401,
        "invalid_or_expired_credential",
    );
    error(
        api.client(field(&sender, "grant"))
            .get("/v1/inbox", &[])
            .await,
        401,
        "invalid_or_expired_credential",
    );
    assert_eq!(
        api.owner().post(&decision_path, &decision).await.unwrap(),
        second
    );
    let trail = api
        .owner()
        .get(&format!("/v1/messages/{message}/trail"), &[])
        .await
        .unwrap();
    assert_eq!(trail["events"].as_array().unwrap().len(), 1);
    assert_eq!(trail["events"][0]["state"], "sent");
}

#[tokio::test]
async fn expiry_and_denial_produce_no_sent_record() {
    let dir = tempfile::tempdir().unwrap();
    let api = Daemon::start(&dir);
    let (sender, recipient) = pair(&api).await;
    let shim = api.client(field(&sender, "grant"));
    let expired = shim.post("/v1/messages", &request("expire")).await.unwrap();
    let deny = shim.post("/v1/messages", &request("deny")).await.unwrap();
    let cards = pending(&api).await;
    rusqlite::Connection::open(dir.path().join("ams.db"))
        .unwrap()
        .execute(
            "UPDATE send_requests SET expires_at = 0 WHERE id = ?1",
            [field(&expired, "confirmation_id")],
        )
        .unwrap();
    assert_eq!(pending(&api).await["items"].as_array().unwrap().len(), 1);
    for (created, approve) in [(&expired, true), (&deny, false)] {
        let id = field(created, "confirmation_id");
        let card = cards["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["confirmation_id"] == id)
            .unwrap();
        let path = format!("/v1/confirmations/{id}/decision");
        let result = api
            .owner()
            .post(
                &path,
                &json!({
                    "decision": if approve { "approve" } else { "deny" },
                    "payload_digest": card["payload_digest"], "operation_id": "owner-decision",
                }),
            )
            .await;
        if approve {
            error(result, 409, "confirmation_expired");
        } else {
            assert_eq!(result.unwrap()["state"], "denied");
        }
    }
    assert_eq!(pending(&api).await["items"], json!([]));
    assert_eq!(
        api.client(field(&recipient, "grant"))
            .get("/v1/inbox", &[])
            .await
            .unwrap()["items"],
        json!([])
    );
}

#[tokio::test]
async fn lost_secret_responses_recover_without_resurrecting_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let api = Daemon::start(&dir);
    let first = reserve(&api, "left", "right", "codex", "launch-left").await;
    let ticket = api.client(field(&first, "ticket"));
    error(
        ticket.post("/v1/bindings/redeem", &json!({})).await,
        409,
        "binding_pending",
    );
    let supervisor = api.supervisor();
    let id = field(&first, "binding_id");
    let metadata_path = "/v1/bindings/by-launch/launch-left";
    let meta = supervisor.get(metadata_path, &[]).await.unwrap();
    assert_eq!(meta["binding_id"], id);
    assert!(meta.get("ticket").is_none() && meta.get("grant").is_none());
    activate(&api, &first, "left", "launch-left").await;
    let grant = redeem(&api, &first).await;
    error(
        ticket.post("/v1/bindings/redeem", &json!({})).await,
        409,
        "bootstrap_recovery_required",
    );
    let path = format!("/v1/bindings/{id}/recover");
    let request = json!({"launch_ref": "launch-left", "expected_generation": 1, "operation_id": "recover-one"});
    let lost = supervisor.post(&path, &request).await.unwrap();
    assert_eq!(
        supervisor.get(metadata_path, &[]).await.unwrap()["generation"],
        2
    );
    error(
        supervisor.post(&path, &request).await,
        409,
        "bootstrap_recovery_required",
    );
    error(
        ticket.post("/v1/bindings/redeem", &json!({})).await,
        401,
        "invalid_or_expired_credential",
    );
    error(
        api.client(field(&grant, "grant"))
            .get("/v1/inbox", &[])
            .await,
        401,
        "invalid_or_expired_credential",
    );
    let recovered = supervisor
        .post(
            &path,
            &json!({
                "launch_ref": "launch-left", "expected_generation": 2, "operation_id": "recover-two"
            }),
        )
        .await
        .unwrap();
    error(
        api.client(field(&lost, "ticket"))
            .post("/v1/bindings/redeem", &json!({}))
            .await,
        401,
        "invalid_or_expired_credential",
    );
    error(
        supervisor
            .post(
                &path,
                &json!({
                    "launch_ref": "launch-left", "expected_generation": 2, "operation_id": "delayed"
                }),
            )
            .await,
        409,
        "stale_generation",
    );
    activate(&api, &recovered, "left", "launch-left").await;
    let current = redeem(&api, &recovered).await;
    assert_eq!(current["generation"], 3);
    assert_eq!(
        api.client(field(&current, "grant"))
            .get("/v1/inbox", &[])
            .await
            .unwrap()["items"],
        json!([])
    );
}

async fn observer(api: &Daemon, receiver: &Value, turn: &str) -> Value {
    let binding = field(receiver, "binding_id");
    api.supervisor()
        .post(
            &format!("/v1/bindings/{binding}/receipt-observers"),
            &json!({
                "generation": receiver["generation"], "launch_ref": "launch-right",
                "observed_session_ref": "right", "native_turn_ref": turn,
            }),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn exact_turn_receipts_are_scoped_deduplicated_and_invalidated_on_rebind() {
    let dir = tempfile::tempdir().unwrap();
    let api = Daemon::start(&dir);
    let (sender, receiver) = pair(&api).await;
    let message = approve(&api, &sender, "send").await;
    let shim = api.client(field(&receiver, "grant"));
    let fetch_path = format!("/v1/messages/{message}/fetch");
    let trail_path = format!("/v1/messages/{message}/trail");
    let unbound = shim
        .post(&fetch_path, &json!({"operation_id":"unbound"}))
        .await
        .unwrap();
    let original = observer(&api, &receiver, "turn").await;
    let proof = api.client(field(&original, "observer_grant"));
    let fetched = shim
        .post(&fetch_path, &json!({"operation_id":"fetch"}))
        .await
        .unwrap();
    let retried = shim
        .post(&fetch_path, &json!({"operation_id":"fetch"}))
        .await
        .unwrap();
    assert_eq!(fetched, retried);
    let trail = api.owner().get(&trail_path, &[]).await.unwrap();
    assert_eq!(
        trail["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["state"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["sent", "fetched", "fetched"]
    );
    let receipt = json!({
       "native_turn_ref":"turn", "attempt_id":fetched["attempt_id"],
       "call_ref":"observed-call","basis":"runtime_confirm","evidence_digest":sha256(field(&fetched,"text")),
    });
    error(
        shim.post("/v1/receipts", &receipt).await,
        403,
        "wrong_credential_audience",
    );
    let mut wrong = receipt.clone();
    wrong["attempt_id"] = unbound["attempt_id"].clone();
    error(
        proof.post("/v1/receipts", &wrong).await,
        409,
        "attempt_mismatch",
    );
    wrong = receipt.clone();
    wrong["native_turn_ref"] = json!("different-turn");
    error(
        proof.post("/v1/receipts", &wrong).await,
        409,
        "turn_mismatch",
    );
    wrong = receipt.clone();
    wrong["evidence_digest"] = json!("bogus");
    error(
        proof.post("/v1/receipts", &wrong).await,
        409,
        "evidence_mismatch",
    );
    let first = proof.post("/v1/receipts", &receipt).await.unwrap();
    assert_eq!(proof.post("/v1/receipts", &receipt).await.unwrap(), first);
    let binding_id = field(&receiver, "binding_id");
    let replacement = api
        .supervisor()
        .post(
            &format!("/v1/bindings/{binding_id}/recover"),
            &json!({
                "launch_ref": "launch-right", "expected_generation": 1, "operation_id": "rebind",
            }),
        )
        .await
        .unwrap();
    activate(&api, &replacement, "right", "launch-right").await;
    let receiver = redeem(&api, &replacement).await;
    let next = observer(&api, &receiver, "turn").await;
    error(
        proof.post("/v1/receipts", &receipt).await,
        401,
        "invalid_or_expired_credential",
    );
    error(
        api.client(field(&next, "observer_grant"))
            .post("/v1/receipts", &receipt)
            .await,
        409,
        "attempt_mismatch",
    );
    let trail = api.owner().get(&trail_path, &[]).await.unwrap();
    assert_eq!(
        trail["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["state"] == "received")
            .count(),
        1
    );
    rusqlite::Connection::open(dir.path().join("ams.db"))
        .unwrap()
        .execute(
            "UPDATE receipt_observers SET expires_at = 0 WHERE id = ?1",
            [field(&next, "observer_id")],
        )
        .unwrap();
    error(
        api.client(field(&next, "observer_grant"))
            .post("/v1/receipts", &receipt)
            .await,
        401,
        "invalid_or_expired_credential",
    );
}

#[tokio::test]
async fn local_http_rejects_browser_origins() {
    let dir = tempfile::tempdir().unwrap();
    let api = Daemon::start(&dir);
    let result = reqwest::Client::new()
        .get(format!(
            "http://127.0.0.1:{}/v1/confirmations?state=pending",
            api.port
        ))
        .bearer_auth(&api.owner)
        .header("Origin", "https://example.invalid")
        .send()
        .await
        .unwrap();
    assert_eq!(result.status(), 403);
    assert_eq!(
        result.json::<Value>().await.unwrap()["code"],
        "local_client_required"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stdio_shim_proposes_but_cannot_approve() {
    let dir = tempfile::tempdir().unwrap();
    let api = Daemon::start(&dir);
    let reservation = reserve(&api, "left", "right", "codex", "launch-left").await;
    activate(&api, &reservation, "left", "launch-left").await;
    let mut child = Command::new(env!("CARGO_BIN_EXE_ams-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("AC_INBOX_PORT", api.port.to_string())
        .env("AC_INBOX_TICKET", field(&reservation, "ticket"))
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut call = |id: u64, method: &str, params: Value| {
        let frame = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(stdin, "{frame}").unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    };
    let inventory = call(1, "tools/list", json!({}));
    let tools = inventory["result"]["tools"].as_array().unwrap();
    assert_eq!(
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["ams_inbox", "ams_read", "ams_send"]
    );
    let proposal = call(
        2,
        "tools/call",
        json!({
            "name": "ams_send", "arguments": request("stdio"),
        }),
    );
    let proposal: Value =
        serde_json::from_str(proposal["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(proposal["state"], "pending");
    let observed = pending(&api).await;
    assert_eq!(
        observed["items"][0]["confirmation_id"],
        proposal["confirmation_id"]
    );
    assert!(observed["items"][0].get("message_id").is_none());
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
