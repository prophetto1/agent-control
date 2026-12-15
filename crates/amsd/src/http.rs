use std::{net::SocketAddr, sync::Arc, time::Instant};

use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Query as AxumQuery, Request, State},
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    store::{
        Context, Error, Result, Store, forbidden, id, invalid, missing, path_reference,
        unauthorized,
    },
    wire::Query,
};

struct Service {
    store: Store,
    host: String,
}

pub fn router(store: Store, address: SocketAddr) -> Router {
    assert!(address.is_ipv4() && address.ip().is_loopback());
    Router::new().fallback(handle).with_state(Arc::new(Service {
        store,
        host: address.to_string(),
    }))
}

fn admit(headers: &HeaderMap, expected: &str) -> Result<String> {
    let hosts = headers.get_all(header::HOST);
    if hosts.iter().count() != 1
        || hosts.iter().next().and_then(|h| h.to_str().ok()) != Some(expected)
        || headers.contains_key(header::ORIGIN)
    {
        return Err(forbidden("local_client_required"));
    }
    let creds = headers.get_all(header::AUTHORIZATION);
    let bearer = creds
        .iter()
        .next()
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .filter(|t| t.len() >= 32 && t.len() <= 256 && !t.bytes().any(|b| b.is_ascii_whitespace()));
    if creds.iter().count() != 1 {
        return Err(unauthorized());
    }
    bearer.map(str::to_owned).ok_or_else(unauthorized)
}

async fn handle(State(service): State<Arc<Service>>, request: Request) -> Response {
    let request_id = id();
    let started = Instant::now();
    let (parts, body) = request.into_parts();
    let (event, target) = describe(&parts.uri);
    let trace_id = request_id.clone();
    let outcome = async {
        let token = admit(&parts.headers, &service.host)?;
        let read_only = parts.method == Method::GET;
        let bytes = if parts.method == Method::POST {
            if !parts
                .headers
                .get(header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok())
                .is_some_and(|h| h.split(';').next() == Some("application/json"))
            {
                return Err(invalid("expected_json"));
            }
            to_bytes(body, 64 * 1024)
                .await
                .map_err(|_| invalid("request_body_too_large"))?
                .to_vec()
        } else {
            Vec::new()
        };
        tokio::task::spawn_blocking(move || {
            service.store.request(
                Some(&token),
                &trace_id,
                event,
                read_only,
                target.as_deref(),
                |ctx| route(ctx, &parts.method, &parts.uri, &bytes, &token),
            )
        })
        .await
        .map_err(|_| Error::Rejected(StatusCode::INTERNAL_SERVER_ERROR, "store_unavailable"))?
    }
    .await;
    if parts_method_is_mutation_for_log(event, &outcome) {
        let code = outcome.as_ref().err().map_or("ok", Error::code);
        let category = if code == "store_error" || code == "store_unavailable" {
            "inbox.store_error"
        } else {
            event
        };
        eprintln!(
            "{}",
            json!({
                "event": category, "request_id": request_id, "outcome": code,
                "duration_ms": started.elapsed().as_millis(),
            })
        );
    }
    match outcome {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (
            error.status(),
            Json(json!({"code": error.code(), "request_id": request_id})),
        )
            .into_response(),
    }
}

fn parts_method_is_mutation_for_log(event: &str, outcome: &Result<Option<Value>>) -> bool {
    outcome.is_err()
        || matches!(
            event,
            "inbox.binding" | "inbox.confirmation" | "inbox.fetch" | "inbox.receipt"
        )
}

fn describe(uri: &Uri) -> (&'static str, Option<String>) {
    let parts = uri.path().split('/').skip(1).collect::<Vec<_>>();
    let (event, reference) = match parts.as_slice() {
        ["v1", "bindings", "by-launch", launch] => ("inbox.binding", Some(*launch)),
        ["v1", "bindings", binding, _] | ["v1", "receipt-observers", binding, _] => {
            ("inbox.binding", Some(*binding))
        }
        ["v1", "bindings", ..] => ("inbox.binding", None),
        ["v1", "messages", message, "fetch"] => ("inbox.fetch", Some(*message)),
        ["v1", "messages", message, "trail"] => ("inbox.history", Some(*message)),
        ["v1", "messages"] => ("inbox.confirmation", None),
        ["v1", "confirmations", confirmation, ..] => ("inbox.confirmation", Some(*confirmation)),
        ["v1", "confirmations"] => ("inbox.confirmation", None),
        ["v1", "receipts"] => ("inbox.receipt", None),
        _ => ("inbox.local_api", None),
    };
    // Record opaque daemon IDs only. A caller can put arbitrary content in the path.
    (
        event,
        reference
            .filter(|r| r.len() == 32 && r.bytes().all(|c| c.is_ascii_hexdigit()))
            .map(str::to_owned),
    )
}

fn json_body<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|_| invalid("invalid_json"))
}

fn query(uri: &Uri) -> Result<Query> {
    AxumQuery::<Query>::try_from_uri(uri)
        .map(|query| query.0)
        .map_err(|_| invalid("invalid_query"))
}

fn route(
    ctx: &Context<'_>,
    method: &Method,
    uri: &Uri,
    body: &[u8],
    token: &str,
) -> Result<Option<Value>> {
    let parts = uri.path().split('/').skip(1).collect::<Vec<_>>();
    match (method, parts.as_slice()) {
        (&Method::POST, ["v1", "bindings"]) => ctx.reserve(json_body(body)?).map(Some),
        (&Method::GET, ["v1", "bindings", "by-launch", launch]) => {
            path_reference(launch)?;
            ctx.binding_metadata(launch).map(Some)
        }
        (&Method::POST, ["v1", "bindings", "redeem"]) => ctx.redeem(Some(token)).map(Some),
        (&Method::POST, ["v1", "bindings", binding, action]) => {
            path_reference(binding)?;
            match *action {
                "activate" => ctx.activate(binding, json_body(body)?).map(|()| None),
                "recover" => ctx.recover(binding, json_body(body)?).map(Some),
                "revoke" => ctx.revoke(binding, json_body(body)?).map(|()| None),
                "receipt-observers" => ctx.open_observer(binding, json_body(body)?).map(Some),
                _ => Err(missing()),
            }
        }
        (&Method::GET, ["v1", "inbox"]) => ctx.inbox(query(uri)?).map(Some),
        (&Method::POST, ["v1", "messages"]) => ctx.request_send(json_body(body)?).map(Some),
        (&Method::GET, ["v1", "confirmations"]) => ctx.pending_confirmations(query(uri)?).map(Some),
        (&Method::GET, ["v1", "confirmations", confirmation]) => {
            path_reference(confirmation)?;
            ctx.confirmation(confirmation).map(Some)
        }
        (&Method::POST, ["v1", "confirmations", confirmation, "decision"]) => {
            path_reference(confirmation)?;
            ctx.decide(confirmation, json_body(body)?).map(Some)
        }
        (&Method::POST, ["v1", "receipt-observers", observer, "close"]) => {
            path_reference(observer)?;
            ctx.close_observer(observer, json_body(body)?)
                .map(|()| None)
        }
        (&Method::POST, ["v1", "messages", message, "fetch"]) => {
            path_reference(message)?;
            ctx.fetch(message, json_body(body)?).map(Some)
        }
        (&Method::POST, ["v1", "receipts"]) => ctx.receive(json_body(body)?).map(Some),
        (&Method::GET, ["v1", "messages", message, "trail"]) => {
            path_reference(message)?;
            ctx.trail(message).map(Some)
        }
        _ => Err(missing()),
    }
}
