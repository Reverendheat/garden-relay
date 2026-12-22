use std::{collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    auth::AuthMode,
    identity::TenantScope,
    policy::{PolicyContext, PolicyDecision, PolicyEngine, RouteMatch, StaticPolicy},
};

#[derive(Debug, Default, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoutingMode {
    #[default]
    Off,
    Shadow,
    Active,
}

#[derive(Debug, Default, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Credentials {
    #[default]
    Passthrough,
    Managed,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoutingConfig {
    pub mode: RoutingMode,
    credentials: Credentials,
    pub classifier: String,
    pub classification_timeout_ms: u64,
    pub classification_tenants: Vec<String>,
    default: String,
    models: BTreeMap<String, Target>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Target {
    id: String,
    tools: bool,
    vision: bool,
    streaming: bool,
    structured_output: bool,
    context_window: usize,
}

// shortcut: use a provider-neutral estimate until model-specific tokenizers are available.
fn text_tokens(text: &str) -> u64 {
    let ascii = text.bytes().filter(u8::is_ascii).count() as u64;
    ascii.div_ceil(3) + text.chars().filter(|c| !c.is_ascii()).count() as u64
}

fn json_tokens(value: &Value) -> u64 {
    if let Some(text) = value.as_str() {
        text_tokens(text)
    } else {
        text_tokens(&value.to_string())
    }
}

impl Target {
    fn accepts(&self, body: &Value) -> bool {
        if body
            .get("modalities")
            .and_then(Value::as_array)
            .is_some_and(|modalities| modalities.iter().any(|value| value != "text"))
        {
            return false;
        }
        let messages = body
            .get("messages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        let mut tools = body
            .get("tools")
            .and_then(Value::as_array)
            .is_some_and(|v| !v.is_empty())
            || body.get("functions").is_some()
            || body.get("function_call").is_some()
            || body
                .get("tool_choice")
                .is_some_and(|v| !v.is_null() && v != "none");
        let mut input = 3u64;
        for key in ["tools", "functions", "tool_choice", "response_format"] {
            if let Some(value) = body.get(key) {
                input += json_tokens(value);
            }
        }
        for message in messages {
            input += 4; // Role and message boundaries.
            for key in ["name", "tool_calls", "tool_call_id", "function_call"] {
                if let Some(value) = message.get(key) {
                    input += json_tokens(value);
                }
            }
            if let Some(content) = message["content"].as_str() {
                input += text_tokens(content);
            }
            tools |= message["role"] == "tool"
                || message["role"] == "function"
                || message.get("tool_calls").is_some()
                || message.get("function_call").is_some();
            for part in message
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                match part["type"].as_str() {
                    Some("text") => input += text_tokens(part["text"].as_str().unwrap_or_default()),
                    Some("image_url") if self.vision => {
                        input += if part["image_url"]["detail"] == "low" {
                            128
                        } else {
                            1024
                        };
                    }
                    _ => return false,
                }
            }
        }
        let stream = body["stream"].as_bool().unwrap_or(false);
        let structured = body
            .get("response_format")
            .is_some_and(|value| !value.is_null() && value["type"] != "text");
        let output = body["max_completion_tokens"]
            .as_u64()
            .or_else(|| body["max_tokens"].as_u64())
            .unwrap_or(1024);
        (!tools || self.tools)
            && (!stream || self.streaming)
            && (!structured || self.structured_output)
            && input.saturating_add(output) <= self.context_window as u64
    }
}

#[derive(Debug, Serialize)]
pub struct SuggestedRoute<'a> {
    pub model: &'a str,
    pub rule: Option<RouteMatch>,
    pub fallback_reason: Option<&'static str>,
}

pub fn check_resolved_model(
    engine: &PolicyEngine,
    ctx: &PolicyContext<'_>,
    scope: Option<&TenantScope>,
    model: &str,
) -> anyhow::Result<Option<PolicyDecision>> {
    let mut request = ctx.request.clone();
    request.model = model.to_owned();
    let mut body = ctx.request_body.clone();
    body["model"] = Value::from(model);
    engine.deny_resolved_model(
        &PolicyContext {
            request: &request,
            request_body: &body,
            ..*ctx
        },
        scope,
    )
}

impl RoutingConfig {
    pub fn from_file(file: &Path) -> anyhow::Result<Self> {
        Ok(serde_yaml::from_str(&std::fs::read_to_string(file)?)?)
    }

    pub fn load(
        file: Option<&Path>,
        auth: AuthMode,
        managed: Option<&[String]>,
    ) -> anyhow::Result<Self> {
        let Some(file) = file else {
            return Ok(Self::default());
        };
        let config = Self::from_file(file)?;
        anyhow::ensure!(
            (config.credentials == Credentials::Managed) == managed.is_some(),
            "routing credentials do not match configured provider credentials"
        );
        if config.mode != RoutingMode::Off {
            anyhow::ensure!(
                auth == AuthMode::Required,
                "routing requires authenticated relay clients"
            );
            anyhow::ensure!(
                !config.classifier.trim().is_empty()
                    && config.classifier != "auto"
                    && config.classification_timeout_ms > 0,
                "configure a classifier model and positive timeout"
            );
            if let Some(approved) = managed {
                anyhow::ensure!(
                    approved.contains(&config.classifier),
                    "managed classifier model is not approved"
                );
            }
            anyhow::ensure!(
                config.models.contains_key(&config.default),
                "unknown default model alias"
            );
        }
        anyhow::ensure!(
            config
                .classification_tenants
                .iter()
                .all(|id| !id.trim().is_empty()),
            "empty classification tenant ID"
        );
        for (alias, target) in &config.models {
            anyhow::ensure!(
                !alias.trim().is_empty()
                    && alias != "auto"
                    && !target.id.trim().is_empty()
                    && target.id != "auto"
                    && target.context_window > 0,
                "invalid routing target {alias}"
            );
            if let Some(approved) = managed {
                anyhow::ensure!(
                    approved.contains(&target.id),
                    "managed model for alias {alias} is not approved"
                );
            }
        }
        Ok(config)
    }

    pub fn validate_policy(&self, policy: &StaticPolicy) -> anyhow::Result<()> {
        policy.validate()?;
        if let Some(alias) = policy.route_alias()? {
            anyhow::ensure!(
                self.models.contains_key(&alias),
                "unknown model alias: {alias}"
            );
        }
        Ok(())
    }

    pub fn suggest(
        &self,
        rule: Option<RouteMatch>,
        body: &Value,
        fallback: &'static str,
    ) -> Option<SuggestedRoute<'_>> {
        if let Some(rule) = rule {
            let target = self.models.get(&rule.alias)?;
            if target.accepts(body) {
                return Some(SuggestedRoute {
                    model: &target.id,
                    rule: Some(rule),
                    fallback_reason: None,
                });
            }
            return self.default_route(body, "incompatible_target", Some(rule));
        }
        self.default_route(body, fallback, None)
    }

    pub fn accepts_resolved(&self, route: &SuggestedRoute<'_>, body: &Value) -> bool {
        let alias = match (&route.rule, route.fallback_reason) {
            (Some(rule), None) => &rule.alias,
            _ => &self.default,
        };
        self.models
            .get(alias)
            .is_some_and(|target| target.accepts(body))
    }

    fn default_route(
        &self,
        body: &Value,
        fallback: &'static str,
        rule: Option<RouteMatch>,
    ) -> Option<SuggestedRoute<'_>> {
        let target = self.models.get(&self.default)?;
        target.accepts(body).then_some(SuggestedRoute {
            model: &target.id,
            rule,
            fallback_reason: Some(fallback),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn managed_mode_requires_an_approved_classifier() {
        let file = std::env::temp_dir().join(format!("{}.yaml", uuid::Uuid::new_v4()));
        std::fs::write(&file, "mode: shadow\ncredentials: managed\nclassifier: labeler\nclassification_timeout_ms: 200\ndefault: fast\nmodels: {fast: {id: small, context_window: 2048}}\n").unwrap();
        let load = |ids: &[String]| RoutingConfig::load(Some(&file), AuthMode::Required, Some(ids));
        let rejected = load(&["small".into()]);
        let approved = load(&["small".into(), "labeler".into()]);
        std::fs::remove_file(file).unwrap();
        assert!(rejected.is_err());
        assert!(approved.is_ok());
    }

    #[test]
    fn rejects_default_that_cannot_stream_or_fit_the_request() {
        let config: RoutingConfig = serde_yaml::from_str(
            "default: fast\nmodels: {fast: {id: small, context_window: 2048}}\n",
        )
        .unwrap();
        assert!(
            config
                .suggest(None, &json!({"stream":true}), "no_match")
                .is_none()
        );
        assert!(
            config
                .suggest(None, &json!({"max_completion_tokens":4096}), "no_match")
                .is_none()
        );
        assert_eq!(
            config
                .suggest(None, &json!({"stream":false}), "no_match")
                .unwrap()
                .model,
            "small"
        );
    }

    #[test]
    fn context_accounts_for_tools_and_images_without_charging_for_base64_bytes() {
        let target = Target {
            id: "test".into(),
            context_window: 8192,
            tools: true,
            vision: true,
            ..Target::default()
        };
        let mut body = json!({"messages":[{"role":"user","content":[
            {"type":"text","text":"a long example sentence. ".repeat(450)},
            {"type":"image_url","image_url":{"url":format!("data:image/png;base64,{}", "x".repeat(50000))}}
        ]}], "max_tokens": 512});
        assert!(target.accepts(&body));
        body["tools"] = json!([{"type":"function", "function":{"description":"large tool definition ".repeat(2000)}}]);
        assert!(!target.accepts(&body));
    }

    #[test]
    fn tool_continuation_does_not_route_to_a_model_without_tools() {
        let request = json!({"messages":[{"role":"assistant","tool_calls":[{}]},{"role":"tool","content":"result"}]});
        assert!(
            !Target {
                id: "fast".into(),
                context_window: 4096,
                ..Target::default()
            }
            .accepts(&request)
        );
    }
}
