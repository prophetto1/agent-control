use std::{fmt, time::Duration};

use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Startup {
    pub owner: String,
    pub supervisor: String,
}

#[derive(Serialize, Deserialize)]
pub struct Ready {
    pub port: u16,
}

#[derive(Debug, Deserialize)]
pub struct ApiError {
    pub code: String,
    pub request_id: Option<String>,
    #[serde(skip)]
    pub status: Option<u16>,
}

impl ApiError {
    pub fn unavailable() -> Self {
        Self {
            code: "service_unavailable".into(),
            request_id: None,
            status: None,
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code)
    }
}

impl std::error::Error for ApiError {}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    port: u16,
    bearer: String,
}

impl Client {
    pub fn new(port: u16, bearer: String) -> Result<Self, ApiError> {
        if port == 0 {
            return Err(ApiError::unavailable());
        }
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|_| ApiError::unavailable())?;
        Ok(Self { http, port, bearer })
    }

    pub async fn get(&self, route: &str, query: &[(&str, &str)]) -> Result<Value, ApiError> {
        self.request(Method::GET, route, query, Option::<&Value>::None)
            .await
    }

    pub async fn post(&self, route: &str, body: &impl Serialize) -> Result<Value, ApiError> {
        self.request(Method::POST, route, &[], Some(body)).await
    }

    async fn request(
        &self,
        method: Method,
        route: &str,
        query: &[(&str, &str)],
        body: Option<&impl Serialize>,
    ) -> Result<Value, ApiError> {
        if !route.starts_with("/v1/") {
            return Err(ApiError::unavailable());
        }
        let mut req = self
            .http
            .request(method, format!("http://127.0.0.1:{}{route}", self.port))
            .bearer_auth(&self.bearer)
            .query(query);
        if let Some(body) = body {
            req = req.json(body);
        }
        let response = req.send().await.map_err(|_| ApiError::unavailable())?;
        let status = response.status();
        if status == StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        if !status.is_success() {
            let mut error = response
                .json::<ApiError>()
                .await
                .unwrap_or_else(|_| ApiError::unavailable());
            error.status = Some(status.as_u16());
            return Err(error);
        }
        response.json().await.map_err(|_| ApiError::unavailable())
    }
}
