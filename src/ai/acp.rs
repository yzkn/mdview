//! ACP（Agent Client Protocol）。GitHub Copilot CLI（`copilot --acp --stdio`）と、1 行 1 件の JSON-RPC 2.0 で話す。
//!
//! 流れ: `initialize` → `session/new`（作業フォルダと MCP サーバー）→ `session/prompt`（答えが終わると結果が返る）。
//! 答えの途中は `session/update` の通知で届く。CLI からの頼み `session/request_permission` には、利用者が選んだ
//! `optionId` で答える。止めるのは `session/cancel`（通知）。
//!
//! mdview はファイルの読み書きと端末を**引き受けない**（`clientCapabilities` を偽にする）。CLI が自分で読み書きする。
//! Copilot の ACP は公開プレビューで変わりうるため、**知らない通知・頼みは読み飛ばし、知らない頼みには誤りで答える**。

use std::collections::HashMap;
use std::path::Path;

use serde_json::{json, Value};

use super::{one_line, AgentEvent, PermissionOption, PermissionRequest};

/// 送った頼みが何だったか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Initialize,
    NewSession,
    Prompt,
}

/// MCP サーバーの起こし方（`session/new` に渡す）
#[derive(Debug, Clone, PartialEq)]
pub struct McpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

/// ACP の相手との状態
#[derive(Debug, Default)]
pub struct AcpClient {
    next_id: u64,
    pending: HashMap<u64, Pending>,
    session_id: Option<String>,
    /// 会話が始まる前に送られた入力（始まったら送る）
    queued: Vec<String>,
    cwd: String,
    mcp: Vec<McpServer>,
}

pub fn session_args() -> Vec<String> {
    vec!["--acp".into(), "--stdio".into()]
}

/// ブラウザで OAuth（`copilot login --web-flow`）
pub fn login_args() -> Vec<String> {
    vec!["login".into(), "--web-flow".into()]
}

/// ログアウトは GitHub の設定で取り消す（ACP にもコマンドにも口が無い）
pub const REVOKE_URL: &str = "https://github.com/settings/applications";

impl AcpClient {
    pub fn new(cwd: &Path, mcp: Vec<McpServer>) -> Self {
        Self {
            cwd: cwd.display().to_string(),
            mcp,
            ..Self::default()
        }
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    fn request(&mut self, method: &str, params: Value, kind: Pending) -> String {
        self.next_id += 1;
        self.pending.insert(self.next_id, kind);
        json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params})
            .to_string()
    }

    /// 最初に送る行
    pub fn start(&mut self) -> Vec<String> {
        vec![self.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": {"readTextFile": false, "writeTextFile": false},
                    "terminal": false,
                },
                "clientInfo": {"name": mdview_core::APP_NAME, "version": env!("CARGO_PKG_VERSION")},
            }),
            Pending::Initialize,
        )]
    }

    /// 利用者の入力。会話がまだ始まっていなければ、始まってから送る
    pub fn prompt(&mut self, text: &str) -> Vec<String> {
        let Some(session_id) = self.session_id.clone() else {
            self.queued.push(text.to_owned());
            return Vec::new();
        };
        vec![self.request(
            "session/prompt",
            json!({"sessionId": session_id, "prompt": [{"type": "text", "text": text}]}),
            Pending::Prompt,
        )]
    }

    /// いまの答えを止める
    pub fn cancel(&self) -> Vec<String> {
        match &self.session_id {
            Some(id) => vec![json!({
                "jsonrpc": "2.0",
                "method": "session/cancel",
                "params": {"sessionId": id},
            })
            .to_string()],
            None => Vec::new(),
        }
    }

    /// 許可の確認への答え（`option` が無ければ取り消し）
    pub fn answer_permission(request: &PermissionRequest, option: Option<&str>) -> String {
        let outcome = match option {
            Some(id) => json!({"outcome": "selected", "optionId": id}),
            None => json!({"outcome": "cancelled"}),
        };
        json!({"jsonrpc": "2.0", "id": request.reply_to, "result": {"outcome": outcome}})
            .to_string()
    }

    /// CLI の 1 行を読む。画面へ渡すものと、CLI へ返す行を返す
    pub fn on_line(&mut self, line: &str) -> (Vec<AgentEvent>, Vec<String>) {
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            return (Vec::new(), Vec::new());
        };
        let method = value.get("method").and_then(Value::as_str);
        let id = value.get("id").cloned();
        match (method, id) {
            // CLI からの頼み
            (Some(method), Some(id)) => self.on_request(method, id, &value["params"]),
            // CLI からの通知
            (Some("session/update"), None) => (on_update(&value["params"]["update"]), Vec::new()),
            (Some(_), None) => (Vec::new(), Vec::new()),
            // こちらの頼みへの答え
            (None, Some(id)) => self.on_response(&id, &value),
            (None, None) => (Vec::new(), Vec::new()),
        }
    }

    fn on_request(
        &mut self,
        method: &str,
        id: Value,
        params: &Value,
    ) -> (Vec<AgentEvent>, Vec<String>) {
        if method != "session/request_permission" {
            let reply = json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("{} does not handle {method}", mdview_core::APP_NAME)},
            });
            return (Vec::new(), vec![reply.to_string()]);
        }
        let call = &params["toolCall"];
        let options = params["options"]
            .as_array()
            .map(|options| {
                options
                    .iter()
                    .filter_map(|option| {
                        let kind = option.get("kind").and_then(Value::as_str).unwrap_or("");
                        Some(PermissionOption {
                            id: option.get("optionId")?.as_str()?.to_owned(),
                            label: option
                                .get("name")
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                                .unwrap_or_else(|| kind.to_owned()),
                            allow: kind.starts_with("allow"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        // 名前は題（Copilot 1.0.126 は MCP の道具の名前を題に入れ、種類は `other`）。要約は渡す値から
        let input = call.get("rawInput").cloned().unwrap_or(Value::Null);
        let title = call
            .get("title")
            .and_then(Value::as_str)
            .map(|t| one_line(t, 80))
            .filter(|t| !t.is_empty());
        let kind = call.get("kind").and_then(Value::as_str).unwrap_or("tool");
        let request = PermissionRequest {
            reply_to: id,
            tool: title.clone().unwrap_or_else(|| kind.to_owned()),
            summary: super::summarize_input(&input),
            input,
            options,
        };
        (vec![AgentEvent::Permission(request)], Vec::new())
    }

    fn on_response(&mut self, id: &Value, value: &Value) -> (Vec<AgentEvent>, Vec<String>) {
        let Some(kind) = id.as_u64().and_then(|id| self.pending.remove(&id)) else {
            return (Vec::new(), Vec::new());
        };
        if let Some(error) = value.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("error")
                .to_owned();
            let auth = error.get("code").and_then(Value::as_i64) == Some(-32000)
                || message.to_lowercase().contains("auth")
                || message.to_lowercase().contains("login");
            let mut events = Vec::new();
            if auth {
                events.push(AgentEvent::AuthRequired(message.clone()));
            }
            events.push(if kind == Pending::Prompt {
                AgentEvent::TurnEnd {
                    is_error: true,
                    detail: Some(message),
                    cost_usd: None,
                }
            } else {
                AgentEvent::Error(message)
            });
            return (events, Vec::new());
        }
        let result = &value["result"];
        match kind {
            Pending::Initialize => {
                let mcp: Vec<Value> = self
                    .mcp
                    .iter()
                    .map(|server| {
                        json!({"name": server.name, "command": server.command, "args": server.args, "env": []})
                    })
                    .collect();
                let cwd = self.cwd.clone();
                let line = self.request(
                    "session/new",
                    json!({"cwd": cwd, "mcpServers": mcp}),
                    Pending::NewSession,
                );
                (Vec::new(), vec![line])
            }
            Pending::NewSession => {
                let Some(session_id) = result.get("sessionId").and_then(Value::as_str) else {
                    return (
                        vec![AgentEvent::Error(
                            "session/new returned no sessionId".into(),
                        )],
                        Vec::new(),
                    );
                };
                self.session_id = Some(session_id.to_owned());
                let model = result["models"]["currentModelId"]
                    .as_str()
                    .map(str::to_owned);
                let events = vec![AgentEvent::SessionStarted {
                    session_id: session_id.to_owned(),
                    model,
                }];
                let queued = std::mem::take(&mut self.queued);
                let lines = queued.iter().flat_map(|text| self.prompt(text)).collect();
                (events, lines)
            }
            Pending::Prompt => {
                let reason = result.get("stopReason").and_then(Value::as_str);
                let cancelled = reason == Some("cancelled");
                (
                    vec![AgentEvent::TurnEnd {
                        is_error: false,
                        detail: (cancelled || reason.is_some_and(|r| r != "end_turn"))
                            .then(|| reason.unwrap_or_default().to_owned()),
                        cost_usd: None,
                    }],
                    Vec::new(),
                )
            }
        }
    }
}

/// `session/update` の中身
fn on_update(update: &Value) -> Vec<AgentEvent> {
    let text = || {
        update["content"]
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let id = || {
        update
            .get("toolCallId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    match update.get("sessionUpdate").and_then(Value::as_str) {
        Some("agent_message_chunk") => text().map(AgentEvent::TextDelta).into_iter().collect(),
        Some("agent_thought_chunk") => text().map(AgentEvent::Thought).into_iter().collect(),
        Some("tool_call") => vec![AgentEvent::ToolUse {
            id: id(),
            name: update
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_owned(),
            summary: update
                .get("title")
                .and_then(Value::as_str)
                .map(|t| one_line(t, 120))
                .unwrap_or_default(),
        }],
        Some("tool_call_update") => match update.get("status").and_then(Value::as_str) {
            Some("completed") => vec![AgentEvent::ToolResult {
                id: id(),
                is_error: false,
            }],
            Some("failed") => vec![AgentEvent::ToolResult {
                id: id(),
                is_error: true,
            }],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Value {
        serde_json::from_str(line).unwrap()
    }

    fn client() -> AcpClient {
        AcpClient::new(
            Path::new("/work"),
            vec![McpServer {
                name: "mdview".into(),
                command: "mdview".into(),
                args: vec!["--mcp".into()],
            }],
        )
    }

    #[test]
    fn handshake_then_queued_prompt() {
        let mut acp = client();
        let init = parse(&acp.start()[0]);
        assert_eq!(init["method"], "initialize");
        assert_eq!(init["params"]["clientCapabilities"]["terminal"], false);
        // 始まる前の入力は待たせる
        assert!(acp.prompt("こんにちは").is_empty());
        let (events, lines) =
            acp.on_line(r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#);
        assert!(events.is_empty());
        let new = parse(&lines[0]);
        assert_eq!(new["method"], "session/new");
        assert_eq!(new["params"]["cwd"], "/work");
        assert_eq!(new["params"]["mcpServers"][0]["args"][0], "--mcp");
        let (events, lines) =
            acp.on_line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#);
        assert_eq!(
            events,
            [AgentEvent::SessionStarted {
                session_id: "s1".into(),
                model: None
            }]
        );
        let prompt = parse(&lines[0]);
        assert_eq!(prompt["method"], "session/prompt");
        assert_eq!(prompt["params"]["sessionId"], "s1");
        assert_eq!(prompt["params"]["prompt"][0]["text"], "こんにちは");
        let (events, _) =
            acp.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!(
            events,
            [AgentEvent::TurnEnd {
                is_error: false,
                detail: None,
                cost_usd: None
            }]
        );
        assert_eq!(parse(&acp.cancel()[0])["method"], "session/cancel");
    }

    #[test]
    fn updates_become_events() {
        let mut acp = client();
        let (events, _) = acp.on_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"はい"}}}}"#,
        );
        assert_eq!(events, [AgentEvent::TextDelta("はい".into())]);
        let (events, _) = acp.on_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"c1","title":"Reading a.md","kind":"read","status":"pending"}}}"#,
        );
        assert_eq!(
            events,
            [AgentEvent::ToolUse {
                id: "c1".into(),
                name: "read".into(),
                summary: "Reading a.md".into()
            }]
        );
        let (events, _) = acp.on_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"failed"}}}"#,
        );
        assert_eq!(
            events,
            [AgentEvent::ToolResult {
                id: "c1".into(),
                is_error: true
            }]
        );
    }

    #[test]
    fn permission_request_and_answer() {
        let mut acp = client();
        let (events, lines) = acp.on_line(
            r#"{"jsonrpc":"2.0","id":"p7","method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"c1","title":"Run ls","kind":"execute"},"options":[{"optionId":"a1","name":"Allow","kind":"allow_once"},{"optionId":"r1","name":"Reject","kind":"reject_once"}]}}"#,
        );
        assert!(lines.is_empty());
        let [AgentEvent::Permission(request)] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!(request.tool, "Run ls");
        assert!(request.options[0].allow && !request.options[1].allow);
        let answer = parse(&AcpClient::answer_permission(request, Some("a1")));
        assert_eq!(answer["id"], "p7");
        assert_eq!(answer["result"]["outcome"]["optionId"], "a1");
        let cancel = parse(&AcpClient::answer_permission(request, None));
        assert_eq!(cancel["result"]["outcome"]["outcome"], "cancelled");
    }

    #[test]
    fn unknown_requests_get_an_error_reply() {
        let mut acp = client();
        let (_, lines) =
            acp.on_line(r#"{"jsonrpc":"2.0","id":5,"method":"fs/read_text_file","params":{}}"#);
        let reply = parse(&lines[0]);
        assert_eq!(reply["id"], 5);
        assert_eq!(reply["error"]["code"], -32601);
    }

    #[test]
    fn auth_error_on_new_session() {
        let mut acp = client();
        acp.start();
        let (_, _) = acp.on_line(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#);
        let (events, _) = acp.on_line(
            r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"Authentication required"}}"#,
        );
        assert!(matches!(events[0], AgentEvent::AuthRequired(_)));
        assert!(matches!(events[1], AgentEvent::Error(_)));
    }
}
