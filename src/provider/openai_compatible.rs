use std::time::Duration;

use axum::http::StatusCode;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderValue};
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct OpenAiCompatibleClient {
    http: reqwest::Client,
    base_url: String,
    completion_timeout: Duration,
}

impl OpenAiCompatibleClient {
    #[cfg(test)]
    pub fn new(base_url: String) -> Self {
        Self::with_timeouts(base_url, Duration::from_secs(5), Duration::from_secs(120)).unwrap()
    }

    pub fn with_timeouts(
        base_url: String,
        connect_timeout: Duration,
        completion_timeout: Duration,
    ) -> anyhow::Result<Self> {
        let url = reqwest::Url::parse(&base_url)?;
        anyhow::ensure!(
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "expected an HTTP(S) upstream URL without credentials, query or fragment"
        );
        Ok(Self {
            http: reqwest::Client::builder()
                .connect_timeout(connect_timeout)
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            base_url: base_url.trim_end_matches('/').to_owned(),
            completion_timeout,
        })
    }

    pub async fn chat_completions(
        &self,
        authorization: HeaderValue,
        body: &Value,
    ) -> Result<ProviderJsonResponse, ProviderError> {
        let response = self
            .request(authorization, body)
            .timeout(self.completion_timeout)
            .send()
            .await
            .map_err(ProviderError::request)?;
        read_json(response).await
    }

    pub async fn start_stream(
        &self,
        authorization: HeaderValue,
        body: &Value,
    ) -> Result<reqwest::Response, ProviderError> {
        tokio::time::timeout(
            self.completion_timeout,
            self.request(authorization, body)
                .header(ACCEPT, "text/event-stream")
                .send(),
        )
        .await
        .map_err(|_| ProviderError::deadline())?
        .map_err(ProviderError::request)
    }

    pub async fn read_stream_error(
        &self,
        response: reqwest::Response,
    ) -> Result<ProviderJsonResponse, ProviderError> {
        tokio::time::timeout(self.completion_timeout, read_json(response))
            .await
            .map_err(|_| ProviderError::deadline())?
    }

    fn request(&self, authorization: HeaderValue, body: &Value) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}/v1/chat/completions", self.base_url))
            .header(AUTHORIZATION, authorization)
            .json(body)
    }
}

async fn read_json(response: reqwest::Response) -> Result<ProviderJsonResponse, ProviderError> {
    let status = response.status();
    let body = response.json().await.map_err(ProviderError::response)?;
    Ok(ProviderJsonResponse { status, body })
}

#[derive(Debug)]
pub struct ProviderJsonResponse {
    pub status: StatusCode,
    pub body: Value,
}

#[derive(Debug)]
pub struct ProviderError {
    pub message: String,
    pub status: StatusCode,
}

impl ProviderError {
    fn deadline() -> Self {
        Self {
            message: "provider deadline exceeded".into(),
            status: StatusCode::GATEWAY_TIMEOUT,
        }
    }

    fn request(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self::deadline();
        }
        Self {
            message: "provider request failed".into(),
            status: StatusCode::BAD_GATEWAY,
        }
    }

    fn response(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self::deadline();
        }
        Self {
            message: "provider returned an unreadable JSON response".into(),
            status: StatusCode::BAD_GATEWAY,
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::{
        Json, Router,
        http::{HeaderMap, header::AUTHORIZATION},
        routing::post,
    };
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    #[ignore = "binds a local mock upstream; run explicitly when local networking is available"]
    async fn forwards_authorization_and_json_body() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("mock listener");
        let addr = listener.local_addr().expect("mock listener addr");
        let app = Router::new().route("/v1/chat/completions", post(mock_chat_completions));
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("mock server");
        });

        let client = OpenAiCompatibleClient::new(format!("http://{addr}"));
        let response = client
            .chat_completions(
                "Bearer sk-pass-through".parse().unwrap(),
                &json!({
                    "model": "gpt-4.1-mini",
                    "messages": [{ "role": "user", "content": "hello" }]
                }),
            )
            .await
            .expect("provider response");

        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.body["authorization"], "Bearer sk-pass-through");
        assert_eq!(response.body["model"], "gpt-4.1-mini");
    }

    async fn mock_chat_completions(headers: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
        Json(json!({
            "authorization": headers
                .get(AUTHORIZATION)
                .and_then(|value| value.to_str().ok())
                .unwrap_or(""),
            "model": body["model"],
        }))
    }
}
