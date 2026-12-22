use std::{io, time::Duration};

use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    lifecycle::{LifecyclePhase, RequestLifecycle},
    state::AppState,
};

#[derive(Default)]
struct SseScanner {
    line: Vec<u8>,
    event: Vec<u8>,
    overflow: bool,
    token: bool,
    done: bool,
}

impl SseScanner {
    fn feed(&mut self, chunk: &[u8]) {
        // shortcut: cap the audit parser at 1 MiB per event; forwarding is unchanged.
        const MAX_EVENT_BYTES: usize = 1024 * 1024;
        for &byte in chunk {
            if byte != b'\n' {
                if self.line.len() < MAX_EVENT_BYTES {
                    self.line.push(byte);
                } else {
                    self.overflow = true;
                }
                continue;
            }
            let line = self.line.strip_suffix(b"\r").unwrap_or(&self.line);
            if line.is_empty() {
                if !self.overflow {
                    self.done |= self.event == b"[DONE]";
                    if !self.token
                        && let Ok(event) = serde_json::from_slice::<Value>(&self.event)
                    {
                        self.token = event["choices"].as_array().is_some_and(|choices| {
                            choices.iter().any(|choice| {
                                let delta = &choice["delta"];
                                ["content", "reasoning", "reasoning_content"]
                                    .iter()
                                    .any(|key| {
                                        delta[key].as_str().is_some_and(|text| !text.is_empty())
                                    })
                                    || delta["tool_calls"]
                                        .as_array()
                                        .is_some_and(|calls| !calls.is_empty())
                                    || delta["function_call"].is_object()
                            })
                        });
                    }
                }
                self.event.clear();
                self.overflow = false;
            } else if let Some(data) = line.strip_prefix(b"data:") {
                let data = data.strip_prefix(b" ").unwrap_or(data);
                if self.event.len() + data.len() < MAX_EVENT_BYTES {
                    if !self.event.is_empty() {
                        self.event.push(b'\n');
                    }
                    self.event.extend_from_slice(data);
                } else {
                    self.overflow = true;
                }
            }
            self.line.clear();
        }
    }
}

struct StreamRelay {
    upstream: reqwest::Response,
    state: AppState,
    lifecycle: Option<RequestLifecycle>,
    scanner: SseScanner,
    idle: Duration,
}

impl StreamRelay {
    fn finish(&mut self, event: &'static str, failure: Option<StatusCode>) {
        if let Some(mut lifecycle) = self.lifecycle.take() {
            lifecycle.record_event(event, json!({}));
            if let Some(status) = failure {
                lifecycle.record_failure(status, event);
            } else {
                lifecycle.record_success(self.upstream.status());
                lifecycle.record_phase(LifecyclePhase::ResponseSent);
            }
            lifecycle.emit_tracing_events();
            self.state.save_lifecycle(lifecycle.snapshot());
        }
    }
}

impl Drop for StreamRelay {
    fn drop(&mut self) {
        self.finish("stream_client_disconnected", Some(StatusCode::BAD_REQUEST));
    }
}

pub fn relay(
    upstream: reqwest::Response,
    state: AppState,
    lifecycle: RequestLifecycle,
    mut headers: HeaderMap,
    idle: Duration,
) -> Response {
    let status = upstream.status();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    headers.insert("cache-control", HeaderValue::from_static("no-cache"));
    let stream = futures_util::stream::unfold(
        StreamRelay {
            upstream,
            state,
            lifecycle: Some(lifecycle),
            scanner: SseScanner::default(),
            idle,
        },
        |mut stream| async move {
            stream.lifecycle.as_ref()?;
            let result = match tokio::time::timeout(stream.idle, stream.upstream.chunk()).await {
                Ok(Ok(Some(chunk))) => {
                    let had_token = stream.scanner.token;
                    stream.scanner.feed(&chunk);
                    if stream.scanner.token
                        && !had_token
                        && let Some(lifecycle) = &mut stream.lifecycle
                    {
                        lifecycle.record_event("stream_first_token", json!({}));
                    }
                    if stream.scanner.done {
                        stream.finish("stream_completed", None);
                    }
                    Ok(chunk)
                }
                Ok(Ok(None)) => {
                    stream.finish("stream_incomplete_eof", Some(StatusCode::BAD_GATEWAY));
                    Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "upstream stream ended before [DONE]",
                    ))
                }
                Ok(Err(_)) => {
                    stream.finish("stream_interrupted", Some(StatusCode::BAD_GATEWAY));
                    Err(io::Error::other("upstream stream interrupted"))
                }
                Err(_) => {
                    stream.finish("stream_idle_timeout", Some(StatusCode::GATEWAY_TIMEOUT));
                    Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "upstream stream idle timeout",
                    ))
                }
            };
            Some((result, stream))
        },
    );
    (status, headers, Body::from_stream(stream)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_first_delta_and_done_across_network_chunks() {
        let mut scanner = SseScanner::default();
        scanner.feed(b"data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\r\n\r\n");
        assert!(!scanner.token);
        scanner.feed(b"data: {\"choices\":[{\"delta\":{\"tool_calls\":[{");
        assert!(!scanner.token);
        scanner.feed(b"\"index\":0}]}}]}\n\ndata: [DO");
        assert!(scanner.token);
        assert!(!scanner.done);
        scanner.feed(b"NE]\r\n\r\n");
        assert!(scanner.done);
    }
}
