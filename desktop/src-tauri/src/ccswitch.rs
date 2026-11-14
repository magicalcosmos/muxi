//! Read-only access to the model providers configured in CC Switch.
//!
//! CC Switch keeps its Claude providers in `~/.cc-switch/cc-switch.db`. Muxi
//! only exposes the provider id, display name and request model to the webview;
//! endpoints, tokens and other credential material stay in the backend.

use muxi_provider::anthropic::AnthropicAuthKind;
use rusqlite::{Connection, OpenFlags, params};
use secrecy::SecretString;
use serde::Serialize;
use std::{collections::HashSet, path::PathBuf};

const APP_TYPE: &str = "claude";

/// Public description of one selectable model. Must never contain credentials.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModelOption {
    pub id: String,
    pub name: String,
    pub model: String,
}

/// Credentials for one CC Switch provider; kept inside the backend only.
pub struct ProviderConfig {
    pub model: String,
    pub base_url: String,
    pub token: SecretString,
    pub auth_kind: AnthropicAuthKind,
}

#[derive(Default, serde::Deserialize)]
struct StoredConfig {
    #[serde(default)]
    env: StoredEnv,
}

#[derive(Default, serde::Deserialize)]
struct StoredEnv {
    #[serde(rename = "ANTHROPIC_AUTH_TOKEN")]
    auth_token: Option<String>,
    #[serde(rename = "ANTHROPIC_API_KEY")]
    api_key: Option<String>,
    #[serde(rename = "ANTHROPIC_BASE_URL")]
    base_url: Option<String>,
    #[serde(rename = "ANTHROPIC_MODEL")]
    model: Option<String>,
    #[serde(rename = "ANTHROPIC_DEFAULT_SONNET_MODEL")]
    sonnet_model: Option<String>,
    #[serde(rename = "ANTHROPIC_DEFAULT_OPUS_MODEL")]
    opus_model: Option<String>,
    #[serde(rename = "ANTHROPIC_DEFAULT_HAIKU_MODEL")]
    haiku_model: Option<String>,
}

fn database_path() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|base| base.home_dir().join(".cc-switch").join("cc-switch.db"))
}

fn open() -> Option<Connection> {
    let path = database_path()?;
    if !path.is_file() {
        return None;
    }
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    // CC Switch may be writing at the same time; wait briefly instead of
    // treating a busy database as "no models configured".
    connection
        .busy_timeout(std::time::Duration::from_millis(750))
        .ok()?;
    Some(connection)
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

fn parse_config(raw: &str) -> Option<ProviderConfig> {
    let stored: StoredConfig = serde_json::from_str(raw).ok()?;
    let env = stored.env;
    let model = non_empty(env.model)
        .or_else(|| non_empty(env.sonnet_model))
        .or_else(|| non_empty(env.opus_model))
        .or_else(|| non_empty(env.haiku_model))?;
    let base_url = non_empty(env.base_url)?;
    let (token, auth_kind) = match (non_empty(env.auth_token), non_empty(env.api_key)) {
        (Some(token), _) => (token, AnthropicAuthKind::Bearer),
        (None, Some(key)) => (key, AnthropicAuthKind::ApiKey),
        (None, None) => return None,
    };
    Some(ProviderConfig {
        model,
        base_url,
        token: SecretString::from(token),
        auth_kind,
    })
}

/// Lists the Claude providers configured in CC Switch. Credentials are never
/// part of the returned values. A missing or unreadable database yields an
/// empty list rather than an error, so the app keeps its default model.
pub fn options() -> Vec<ModelOption> {
    let Some(connection) = open() else {
        return Vec::new();
    };
    options_from(&connection)
}

fn options_from(connection: &Connection) -> Vec<ModelOption> {
    let Ok(mut statement) = connection.prepare(
        "SELECT id, name, settings_config FROM providers \
         WHERE app_type = ?1 ORDER BY sort_index, id",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = statement.query_map(params![APP_TYPE], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    }) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut options = Vec::new();
    for row in rows {
        let Ok((id, name, raw)) = row else {
            continue;
        };
        let Some(config) = parse_config(&raw) else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || !seen.insert((name.to_owned(), config.model.clone())) {
            continue;
        }
        options.push(ModelOption {
            id,
            name: name.to_owned(),
            model: config.model,
        });
    }
    options
}

/// Resolves a provider selected in the UI. `None` means the id is unknown or
/// that provider no longer has a usable Anthropic configuration.
pub fn resolve(id: &str) -> Option<ProviderConfig> {
    let connection = open()?;
    resolve_from(&connection, id)
}

fn resolve_from(connection: &Connection, id: &str) -> Option<ProviderConfig> {
    let raw: String = connection
        .query_row(
            "SELECT settings_config FROM providers WHERE app_type = ?1 AND id = ?2",
            params![APP_TYPE, id],
            |row| row.get(0),
        )
        .ok()?;
    parse_config(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_anthropic_provider_with_bearer_token() {
        let raw = r#"{"env":{
            "ANTHROPIC_AUTH_TOKEN":"secret-token",
            "ANTHROPIC_BASE_URL":"https://gateway.example",
            "ANTHROPIC_MODEL":"gpt-5.6"
        }}"#;
        let config = parse_config(raw).expect("parse");
        assert_eq!(config.model, "gpt-5.6");
        assert_eq!(config.base_url, "https://gateway.example");
        assert_eq!(config.auth_kind, AnthropicAuthKind::Bearer);
    }

    #[test]
    fn explicit_model_wins_and_sonnet_is_the_fallback() {
        let explicit = parse_config(
            r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"t","ANTHROPIC_BASE_URL":"https://x",
                "ANTHROPIC_MODEL":"custom","ANTHROPIC_DEFAULT_SONNET_MODEL":"sonnet"}}"#,
        )
        .expect("parse");
        assert_eq!(explicit.model, "custom");

        let fallback = parse_config(
            r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"t","ANTHROPIC_BASE_URL":"https://x",
                "ANTHROPIC_DEFAULT_SONNET_MODEL":" sonnet "}}"#,
        )
        .expect("parse");
        assert_eq!(fallback.model, "sonnet");
    }

    #[test]
    fn api_key_is_used_when_no_auth_token_exists() {
        let config = parse_config(
            r#"{"env":{"ANTHROPIC_API_KEY":"key","ANTHROPIC_BASE_URL":"https://x",
                "ANTHROPIC_MODEL":"m"}}"#,
        )
        .expect("parse");
        assert_eq!(config.auth_kind, AnthropicAuthKind::ApiKey);
    }

    #[test]
    fn incomplete_providers_are_skipped() {
        for raw in [
            r#"{}"#,
            r#"{"env":{}}"#,
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://x","ANTHROPIC_MODEL":"m"}}"#,
            r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"t","ANTHROPIC_MODEL":"m"}}"#,
            r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"t","ANTHROPIC_BASE_URL":"https://x"}}"#,
            r#"not json"#,
        ] {
            assert!(parse_config(raw).is_none(), "must skip {raw}");
        }
    }

    #[test]
    fn public_options_contain_no_credentials() {
        let option = ModelOption {
            id: "provider-id".into(),
            name: "deepseek-v4-flash".into(),
            model: "deepseek-v4-flash".into(),
        };
        let json = serde_json::to_string(&option).expect("serialize");
        assert!(!json.contains("token"));
        assert!(!json.contains("base_url"));
        assert_eq!(
            json,
            r#"{"id":"provider-id","name":"deepseek-v4-flash","model":"deepseek-v4-flash"}"#
        );
    }

    fn provider_json(token: &str, model: &str) -> String {
        format!(
            r#"{{"env":{{"ANTHROPIC_AUTH_TOKEN":"{token}","ANTHROPIC_BASE_URL":"https://{token}.example","ANTHROPIC_MODEL":"{model}"}}}}"#
        )
    }

    fn seeded() -> Connection {
        let connection = Connection::open_in_memory().expect("memory db");
        connection
            .execute_batch(
                "CREATE TABLE providers (
                    id TEXT PRIMARY KEY,
                    app_type TEXT NOT NULL,
                    name TEXT NOT NULL,
                    settings_config TEXT NOT NULL,
                    sort_index INTEGER NOT NULL
                 );",
            )
            .expect("schema");
        let rows = [
            ("c", "claude", "late", provider_json("c", "m-late"), 3),
            ("a", "claude", "first", provider_json("a", "m-first"), 1),
            (
                "other",
                "codex",
                "ignored",
                provider_json("other", "m-ignored"),
                2,
            ),
            ("b", "claude", "second", provider_json("b", "m-second"), 2),
            ("broken", "claude", "broken", r#"{"env":{}}"#.to_owned(), 4),
            ("dup", "claude", "first", provider_json("dup", "m-first"), 5),
        ];
        for (id, app_type, name, config, sort_index) in rows {
            connection
                .execute(
                    "INSERT INTO providers (id, app_type, name, settings_config, sort_index) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, app_type, name, config, sort_index],
                )
                .expect("insert");
        }
        connection
    }

    #[test]
    fn options_follow_cc_switch_order_and_skip_unusable_rows() {
        let connection = seeded();
        let options = options_from(&connection);
        assert_eq!(
            options,
            vec![
                ModelOption {
                    id: "a".into(),
                    name: "first".into(),
                    model: "m-first".into(),
                },
                ModelOption {
                    id: "b".into(),
                    name: "second".into(),
                    model: "m-second".into(),
                },
                ModelOption {
                    id: "c".into(),
                    name: "late".into(),
                    model: "m-late".into(),
                },
            ]
        );
    }

    #[test]
    fn options_serialize_without_credentials() {
        let json = serde_json::to_string(&options_from(&seeded())).expect("serialize");
        for secret in ["token", "example", "base_url", "AUTH"] {
            assert!(!json.contains(secret), "leaked {secret} in {json}");
        }
    }

    #[test]
    fn resolve_reads_one_claude_provider_only() {
        let connection = seeded();

        let resolved = resolve_from(&connection, "b").expect("resolve");
        assert_eq!(resolved.model, "m-second");
        assert_eq!(resolved.base_url, "https://b.example");
        assert_eq!(resolved.auth_kind, AnthropicAuthKind::Bearer);

        assert!(resolve_from(&connection, "other").is_none(), "other app");
        assert!(resolve_from(&connection, "broken").is_none(), "no config");
        assert!(resolve_from(&connection, "missing").is_none(), "unknown id");
    }

    #[test]
    fn missing_table_yields_no_options() {
        let connection = Connection::open_in_memory().expect("memory db");
        assert!(options_from(&connection).is_empty());
        assert!(resolve_from(&connection, "a").is_none());
    }
}
