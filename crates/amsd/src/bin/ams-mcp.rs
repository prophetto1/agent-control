use std::{env, time::Duration};

use amsd::{
    client::{ApiError, Client},
    new_capability,
    wire::{Address, Fetch, Send},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct Shim {
    port: u16,
    ticket: String,
    client: Option<Client>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendArguments {
    recipient_ref: Address,
    text: String,
    reason: String,
    operation_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArguments {
    message_id: String,
    operation_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct InboxArguments {
    cursor: Option<i64>,
}

fn tools() -> Value {
    json!({"tools": [
        {"name": "ams_inbox", "description": "List unread messages addressed to this session.",
         "inputSchema": {"type": "object", "properties": {"cursor": {"type": "integer"}},
                         "additionalProperties": false}},
        {"name": "ams_read", "description": "Fetch one unread message from this session's inbox.",
         "inputSchema": {"type": "object", "properties": {
             "message_id": {"type": "string"}, "operation_id": {"type": "string"}},
             "required": ["message_id"], "additionalProperties": false}},
        {"name": "ams_send", "description": "Ask the owner to approve an exact message to this session's assigned peer.",
         "inputSchema": {"type": "object", "properties": {
             "recipient_ref": {"type": "object", "properties": {
                 "family": {"type": "string", "enum": ["codex", "hermes"]}, "session_ref": {"type": "string"}},
                 "required": ["family", "session_ref"], "additionalProperties": false},
             "text": {"type": "string"}, "reason": {"type": "string"}, "operation_id": {"type": "string"}},
             "required": ["recipient_ref", "text", "reason"], "additionalProperties": false}}
    ]})
}

fn bad_arguments() -> ApiError {
    ApiError {
        code: "invalid_tool_arguments".into(),
        request_id: None,
        status: None,
    }
}

impl Shim {
    async fn grant(&mut self) -> Result<&Client, ApiError> {
        if self.client.is_none() {
            let bootstrap = Client::new(self.port, self.ticket.clone())?;
            let mut result = bootstrap.post("/v1/bindings/redeem", &json!({})).await;
            // The runtime may call us while its launcher is still verifying the session.
            for _ in 0..40 {
                if !matches!(&result, Err(error) if error.code == "binding_pending") {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
                result = bootstrap.post("/v1/bindings/redeem", &json!({})).await;
            }
            let response = result?;
            let grant = response["grant"]
                .as_str()
                .ok_or_else(ApiError::unavailable)?;
            self.client = Some(Client::new(self.port, grant.to_owned())?);
            self.ticket.clear();
        }
        self.client.as_ref().ok_or_else(ApiError::unavailable)
    }

    async fn call(&mut self, name: &str, input: Value) -> Result<Value, ApiError> {
        match name {
            "ams_inbox" => {
                let input: InboxArguments =
                    serde_json::from_value(input).map_err(|_| bad_arguments())?;
                let client = self.grant().await?;
                let mut query = vec![("state", "unread")];
                let cursor = input.cursor.map(|cursor| cursor.to_string());
                if let Some(cursor) = &cursor {
                    query.push(("cursor", cursor));
                }
                client.get("/v1/inbox", &query).await
            }
            "ams_read" => {
                let input: ReadArguments =
                    serde_json::from_value(input).map_err(|_| bad_arguments())?;
                if input.message_id.len() != 32
                    || !input.message_id.bytes().all(|c| c.is_ascii_hexdigit())
                {
                    return Err(bad_arguments());
                }
                let body = Fetch {
                    operation_id: input.operation_id.unwrap_or_else(new_capability),
                };
                let path = format!("/v1/messages/{}/fetch", input.message_id);
                self.grant().await?.post(&path, &body).await
            }
            "ams_send" => {
                let input: SendArguments =
                    serde_json::from_value(input).map_err(|_| bad_arguments())?;
                let body = Send {
                    recipient_ref: input.recipient_ref,
                    text: input.text,
                    reason: input.reason,
                    operation_id: input.operation_id.unwrap_or_else(new_capability),
                };
                self.grant().await?.post("/v1/messages", &body).await
            }
            _ => Err(bad_arguments()),
        }
    }

    async fn handle(&mut self, request: Value) -> Option<Value> {
        let request_id = request.get("id")?;
        let result = match request["method"].as_str() {
            Some("initialize") => json!({
                "protocolVersion": request["params"]["protocolVersion"].as_str().unwrap_or("2024-11-05"),
                "capabilities": {"tools": {}}, "serverInfo": {"name": "ams-mcp", "version": "0.1.0"},
            }),
            Some("ping") => json!({}),
            Some("tools/list") => tools(),
            Some("tools/call") => {
                let params = &request["params"];
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self
                    .call(params["name"].as_str().unwrap_or(""), arguments)
                    .await
                {
                    Ok(value) => json!({"content": [{"type": "text", "text": value.to_string()}]}),
                    Err(error) => json!({
                        "isError": true,
                        "content": [{"type": "text", "text": json!({"code": error.code, "request_id": error.request_id}).to_string()}],
                    }),
                }
            }
            _ => {
                return Some(json!({
                    "jsonrpc": "2.0", "id": request_id, "error": {"code": -32601, "message": "Method not found"},
                }));
            }
        };
        Some(json!({"jsonrpc": "2.0", "id": request_id, "result": result}))
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let port = env::var("AC_INBOX_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let ticket = env::var("AC_INBOX_TICKET").unwrap_or_default();
    let mut shim = Shim {
        port,
        ticket,
        client: None,
    };
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    while let Some(line) = lines.next_line().await? {
        if line.len() > 64 * 1024 {
            continue;
        }
        let Ok(request) = serde_json::from_str(&line) else {
            continue;
        };
        if let Some(response) = shim.handle(request).await {
            stdout.write_all(response.to_string().as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}
