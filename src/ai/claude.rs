//! Claude Code の `stream-json`（`claude -p --input-format stream-json --output-format stream-json`）。
//!
//! 1 行 1 件の JSON。CLI → mdview は `system`（`init`）・`stream_event`（途中の字）・`assistant`・`user`（道具の結果）・
//! `result`（1 回の答えの終わり）・`control_request`（許可の確認）。mdview → CLI は `user`（入力）・
//! `control_response`（許可の答え）・`control_request`（`interrupt`）。
//!
//! 使うオプションは 2.1.347 の `--help` で確かめた（要件定義書 §0.5）。**知らない種類の行は黙って読み飛ばす**
//! （CLI の版が上がって種類が増えても止まらないように）。

use std::path::Path;

use serde_json::{json, Value};

use super::{summarize_input, AgentEvent, PermissionMode, PermissionOption, PermissionRequest};

/// 許可の答え: 今回だけ許す
pub const ALLOW: &str = "allow";
/// 許可の答え: この会話の間は、同じ道具を許す（mdview の側で覚えて答える）
pub const ALLOW_SESSION: &str = "allow-session";
/// 許可の答え: 拒む
pub const DENY: &str = "deny";

/// Claude Code のモデルの別名（v4.1.0 R-15。`claude --help` の `--model`）。正式名は設定画面で入れる
pub const MODEL_ALIASES: [&str; 4] = ["fable", "opus", "sonnet", "haiku"];

/// 会話の子プロセスに渡す引数。`model` は `--model` に渡す（無ければ CLI の既定）
pub fn session_args(
    mode: PermissionMode,
    mcp_config: Option<&str>,
    resume: Option<&str>,
    model: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
        "--permission-prompts",
        "host",
        // **これが無いと、確認は mdview へ来ずに拒まれる**（2.1.347 で確かめた。Agent SDK と同じ指定）
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    args.push(
        match mode {
            PermissionMode::Ask => "manual",
            PermissionMode::AcceptEdits => "acceptEdits",
            PermissionMode::Plan => "plan",
        }
        .to_owned(),
    );
    if let Some(config) = mcp_config {
        args.push("--mcp-config".to_owned());
        args.push(config.to_owned());
    }
    if let Some(id) = resume {
        args.push("--resume".to_owned());
        args.push(id.to_owned());
    }
    if let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) {
        args.push("--model".to_owned());
        args.push(model.to_owned());
    }
    args
}

/// ログインの種類（R-03。**どれも外さない**。要件定義書 §0.7）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoginKind {
    #[default]
    Subscription,
    Console,
    Sso,
}

impl LoginKind {
    pub const ALL: [LoginKind; 3] = [LoginKind::Subscription, LoginKind::Console, LoginKind::Sso];

    pub fn label(self) -> &'static str {
        match self {
            LoginKind::Subscription => "Claude のサブスクリプション",
            LoginKind::Console => "Anthropic Console（API の従量課金）",
            LoginKind::Sso => "SSO",
        }
    }

    pub fn flag(self) -> &'static str {
        match self {
            LoginKind::Subscription => "--claudeai",
            LoginKind::Console => "--console",
            LoginKind::Sso => "--sso",
        }
    }
}

impl std::fmt::Display for LoginKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

pub fn login_args(kind: LoginKind) -> Vec<String> {
    vec!["auth".into(), "login".into(), kind.flag().into()]
}

pub fn logout_args() -> Vec<String> {
    vec!["auth".into(), "logout".into()]
}

pub fn status_args() -> Vec<String> {
    vec!["auth".into(), "status".into(), "--json".into()]
}

/// `claude auth status --json` の結果のうち、画面に出すもの。**メールアドレス・組織は読まない**
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthStatus {
    pub logged_in: bool,
    /// `claude.ai`・`console` など
    pub method: Option<String>,
    /// `max`・`pro` など
    pub plan: Option<String>,
}

pub fn parse_status(output: &str) -> Option<AuthStatus> {
    let value: Value = serde_json::from_str(output.trim()).ok()?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    Some(AuthStatus {
        logged_in: value.get("loggedIn").and_then(Value::as_bool)?,
        method: text("authMethod"),
        plan: text("subscriptionType"),
    })
}

/// 利用者の入力を 1 行にする
pub fn encode_user(text: &str) -> String {
    json!({
        "type": "user",
        "message": {"role": "user", "content": [{"type": "text", "text": text}]},
    })
    .to_string()
}

/// 許可の確認への答え。許すときは、CLI から来た値をそのまま返す
pub fn encode_permission(request: &PermissionRequest, allow: bool) -> String {
    let response = if allow {
        json!({"behavior": "allow", "updatedInput": request.input})
    } else {
        json!({"behavior": "deny", "message": "利用者が拒否しました"})
    };
    json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request.reply_to,
            "response": response,
        },
    })
    .to_string()
}

/// いまの答えを止める
pub fn encode_interrupt(request_id: u64) -> String {
    json!({
        "type": "control_request",
        "request_id": format!("{}-{request_id}", mdview_core::APP_NAME),
        "request": {"subtype": "interrupt"},
    })
    .to_string()
}

/// 許可の確認の選択肢（Claude Code は決まった 3 つ）
pub fn permission_options() -> Vec<PermissionOption> {
    vec![
        PermissionOption {
            id: ALLOW.into(),
            label: "許可".into(),
            allow: true,
        },
        PermissionOption {
            id: ALLOW_SESSION.into(),
            label: "この会話の間は許可".into(),
            allow: true,
        },
        PermissionOption {
            id: DENY.into(),
            label: "拒否".into(),
            allow: false,
        },
    ]
}

/// CLI の 1 行を読む
pub fn parse_line(line: &str) -> Vec<AgentEvent> {
    let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
        return Vec::new();
    };
    let str_of = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    match value.get("type").and_then(Value::as_str) {
        // 利用者の Claude Code の設定で拒まれた（確認は来ない）
        Some("system")
            if value.get("subtype").and_then(Value::as_str) == Some("permission_denied") =>
        {
            vec![AgentEvent::Error(format!(
                "{} は許可されませんでした: {}",
                str_of(&value, "tool_name").unwrap_or_default(),
                str_of(&value, "message").unwrap_or_default()
            ))]
        }
        Some("system") if value.get("subtype").and_then(Value::as_str) == Some("init") => {
            match str_of(&value, "session_id") {
                Some(session_id) => vec![AgentEvent::SessionStarted {
                    session_id,
                    model: str_of(&value, "model"),
                }],
                None => Vec::new(),
            }
        }
        Some("stream_event") => {
            let delta = &value["event"]["delta"];
            match delta.get("type").and_then(Value::as_str) {
                Some("text_delta") => str_of(delta, "text")
                    .map(AgentEvent::TextDelta)
                    .into_iter()
                    .collect(),
                Some("thinking_delta") => str_of(delta, "thinking")
                    .map(AgentEvent::Thought)
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            }
        }
        Some("assistant") => content_blocks(&value)
            .filter_map(|block| match block.get("type").and_then(Value::as_str) {
                Some("text") => str_of(block, "text").map(AgentEvent::Text),
                Some("tool_use") => Some(AgentEvent::ToolUse {
                    id: str_of(block, "id").unwrap_or_default(),
                    name: str_of(block, "name").unwrap_or_default(),
                    summary: summarize_input(&block["input"]),
                }),
                _ => None,
            })
            .collect(),
        Some("user") => content_blocks(&value)
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
            .map(|block| AgentEvent::ToolResult {
                id: str_of(block, "tool_use_id").unwrap_or_default(),
                is_error: block
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
            .collect(),
        Some("result") => {
            let is_error = value
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let detail = if is_error {
                str_of(&value, "result").or_else(|| str_of(&value, "subtype"))
            } else {
                None
            };
            let mut events = Vec::new();
            if is_error && detail.as_deref().is_some_and(looks_like_auth_error) {
                events.push(AgentEvent::AuthRequired(detail.clone().unwrap_or_default()));
            }
            events.push(AgentEvent::TurnEnd {
                is_error,
                detail,
                cost_usd: value.get("total_cost_usd").and_then(Value::as_f64),
            });
            events
        }
        Some("control_request") => {
            let request = &value["request"];
            if request.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
                return Vec::new();
            }
            let Some(reply_to) = value.get("request_id").cloned() else {
                return Vec::new();
            };
            let input = request.get("input").cloned().unwrap_or(Value::Null);
            vec![AgentEvent::Permission(PermissionRequest {
                reply_to,
                tool: str_of(request, "tool_name").unwrap_or_default(),
                summary: summarize_input(&input),
                input,
                options: permission_options(),
            })]
        }
        _ => Vec::new(),
    }
}

/// `message.content` の各ブロック
fn content_blocks(value: &Value) -> impl Iterator<Item = &Value> {
    value["message"]["content"]
        .as_array()
        .map(|blocks| blocks.iter())
        .into_iter()
        .flatten()
}

/// ログインが切れている誤りらしいか
pub fn looks_like_auth_error(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "/login",
        "not logged in",
        "invalid api key",
        "authentication",
        "oauth token",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

/// `--mcp-config` に渡す JSON（mdview の MCP サーバーを stdio で起こす）
pub fn mcp_config(exe: &Path, args: &[String]) -> String {
    let mut servers = serde_json::Map::new();
    servers.insert(
        mdview_core::APP_NAME.to_owned(),
        json!({
            "command": exe.display().to_string(),
            "args": args,
        }),
    );
    json!({ "mcpServers": servers }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_never_bypass_permissions() {
        for mode in PermissionMode::ALL {
            let args = session_args(mode, None, None, None);
            assert!(!args.iter().any(|a| a == "--model"));
            assert!(!args
                .iter()
                .any(|a| a.contains("bypass") || a.contains("dangerously")));
            assert!(args
                .windows(2)
                .any(|w| w[0] == "--permission-prompts" && w[1] == "host"));
            assert!(args
                .windows(2)
                .any(|w| w[0] == "--permission-prompt-tool" && w[1] == "stdio"));
        }
        let args = session_args(PermissionMode::Ask, Some("{}"), Some("abc"), Some("sonnet"));
        assert!(args.windows(2).any(|w| w[0] == "--resume" && w[1] == "abc"));
        // モデルを変えたら、`--model` と `--resume` で起動し直す（v4.1.0 R-15）
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--model" && w[1] == "sonnet"));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--mcp-config" && w[1] == "{}"));
    }

    #[test]
    fn login_keeps_every_method() {
        let flags: Vec<_> = LoginKind::ALL.iter().map(|k| k.flag()).collect();
        assert_eq!(flags, ["--claudeai", "--console", "--sso"]);
    }

    #[test]
    fn status_reads_only_public_fields() {
        let status = parse_status(
            r#"{"loggedIn":true,"authMethod":"claude.ai","email":"a@example.com","subscriptionType":"max"}"#,
        )
        .unwrap();
        assert_eq!(
            status,
            AuthStatus {
                logged_in: true,
                method: Some("claude.ai".into()),
                plan: Some("max".into()),
            }
        );
        assert!(parse_status("not json").is_none());
    }

    #[test]
    fn reads_session_text_tools_and_result() {
        let init =
            parse_line(r#"{"type":"system","subtype":"init","session_id":"s1","model":"m"}"#);
        assert_eq!(
            init,
            [AgentEvent::SessionStarted {
                session_id: "s1".into(),
                model: Some("m".into())
            }]
        );
        let delta = parse_line(
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"こん"}}}"#,
        );
        assert_eq!(delta, [AgentEvent::TextDelta("こん".into())]);
        let assistant = parse_line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"こんにちは"},{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"a.md"}}]}}"#,
        );
        assert_eq!(
            assistant,
            [
                AgentEvent::Text("こんにちは".into()),
                AgentEvent::ToolUse {
                    id: "t1".into(),
                    name: "Read".into(),
                    summary: "a.md".into()
                }
            ]
        );
        let result = parse_line(
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","is_error":true}]}}"#,
        );
        assert_eq!(
            result,
            [AgentEvent::ToolResult {
                id: "t1".into(),
                is_error: true
            }]
        );
        let end = parse_line(
            r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.5}"#,
        );
        assert_eq!(
            end,
            [AgentEvent::TurnEnd {
                is_error: false,
                detail: None,
                cost_usd: Some(0.5)
            }]
        );
    }

    #[test]
    fn auth_error_is_reported() {
        let events = parse_line(
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#,
        );
        assert!(matches!(events[0], AgentEvent::AuthRequired(_)));
        assert!(matches!(
            events[1],
            AgentEvent::TurnEnd { is_error: true, .. }
        ));
    }

    #[test]
    fn permission_round_trip() {
        let events = parse_line(
            r#"{"type":"control_request","request_id":"r9","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"}}}"#,
        );
        let [AgentEvent::Permission(request)] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!(request.tool, "Bash");
        assert_eq!(request.summary, "ls");
        let allow: Value = serde_json::from_str(&encode_permission(request, true)).unwrap();
        assert_eq!(allow["response"]["request_id"], "r9");
        assert_eq!(allow["response"]["response"]["behavior"], "allow");
        assert_eq!(
            allow["response"]["response"]["updatedInput"]["command"],
            "ls"
        );
        let deny: Value = serde_json::from_str(&encode_permission(request, false)).unwrap();
        assert_eq!(deny["response"]["response"]["behavior"], "deny");
    }

    /// 2.1.347 の実際の行（2026-12-15 に記録したもの。番号は縮めた）
    #[test]
    fn reads_recorded_lines() {
        let events = parse_line(
            r#"{"type":"control_request","request_id":"1037","request":{"subtype":"can_use_tool","tool_name":"Write","display_name":"Write","description":"","input":{"file_path":"C:\\w\\perm-test.txt","content":"ok"},"permission_suggestions":[],"tool_use_id":"toolu_1"}}"#,
        );
        assert!(
            matches!(&events[0], AgentEvent::Permission(r) if r.tool == "Write" && r.summary.ends_with("perm-test.txt"))
        );
        let denied = parse_line(
            r#"{"type":"system","subtype":"permission_denied","tool_name":"Write","tool_use_id":"t","message":"not granted"}"#,
        );
        assert!(matches!(&denied[0], AgentEvent::Error(m) if m.contains("Write")));
        let stopped = parse_line(
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["[ede_diagnostic] result_type=user"]}"#,
        );
        assert!(matches!(
            stopped[0],
            AgentEvent::TurnEnd { is_error: true, .. }
        ));
        let control = parse_line(
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"mdview-1","response":{"still_queued":[]}}}"#,
        );
        assert!(control.is_empty());
    }

    #[test]
    fn unknown_lines_are_ignored() {
        assert!(parse_line("").is_empty());
        assert!(parse_line("{\"type\":\"rate_limit_event\"}").is_empty());
        assert!(parse_line("garbage").is_empty());
    }

    #[test]
    fn user_line_is_single_line_json() {
        let line = encode_user("一行目\n二行目");
        assert!(!line.contains('\n'));
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["message"]["content"][0]["text"], "一行目\n二行目");
    }
}
