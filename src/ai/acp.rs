//! ACP（Agent Client Protocol）。GitHub Copilot CLI（`copilot --acp --stdio`）・Gemini CLI（`gemini --acp`）などと、
//! 1 行 1 件の JSON-RPC 2.0 で話す。
//!
//! 流れ: `initialize` → `session/new`（作業フォルダと MCP サーバー）→ `session/prompt`（答えが終わると結果が返る）。
//! 答えの途中は `session/update` の通知で届く。CLI からの頼み `session/request_permission` には、利用者が選んだ
//! `optionId` で答える。止めるのは `session/cancel`（通知）。
//!
//! mdview はファイルの読み書きと端末を**引き受けない**（`clientCapabilities` を偽にする）。CLI が自分で読み書きする。
//! Copilot の ACP は公開プレビューで変わりうるため、**知らない通知・頼みは読み飛ばし、知らない頼みには誤りで答える**。
//!
//! モデルの切り替え（v4.1.0 R-15）: `session/new` の応答の `configOptions` のうち category が `model` の項目を選択肢にし、
//! `session/set_config_option` で切り替える。無ければ旧方式（不安定版）の `models` と `session/set_model` を使う。
//! ログイン（v4.1.0 R-13）: `initialize` の応答の `authMethods` を覚え、`session/new` が認証の誤りなら選択肢として出す。
//! 選んだら `authenticate` を送り、通ったら `session/new` を送り直す

use std::collections::HashMap;
use std::path::Path;

use serde_json::{json, Value};

use super::{one_line, AgentEvent, AuthMethod, ModelChoices, PermissionOption, PermissionRequest};

/// 送った頼みが何だったか
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Initialize,
    NewSession,
    Prompt,
    Authenticate,
    /// `session/set_config_option`（応答に選択肢がそろって返る）
    SetConfig,
    /// 旧方式の `session/set_model`（応答に選択肢は無い。選んだ値を覚えておく）
    SetModel(String),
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
    /// `session/new` が認証以外の理由で失敗した（次の入力で送り直す）
    session_failed: bool,
    cwd: String,
    mcp: Vec<McpServer>,
    /// `initialize` の応答の認証の方法（v4.1.0 R-13）
    auth_methods: Vec<AuthMethod>,
    /// 選べるモデル（v4.1.0 R-15）
    models: Option<ModelChoices>,
}

/// Copilot のブラウザでの OAuth（`copilot login --web-flow`）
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

    pub fn models(&self) -> Option<&ModelChoices> {
        self.models.as_ref()
    }

    pub fn auth_methods(&self) -> &[AuthMethod] {
        &self.auth_methods
    }

    /// 認証の方法を選んだ（`authenticate`）
    pub fn authenticate(&mut self, method_id: &str) -> Vec<String> {
        vec![self.request(
            "authenticate",
            json!({"methodId": method_id}),
            Pending::Authenticate,
        )]
    }

    /// モデルを切り替える（v4.1.0 R-15）。会話が始まっていない・選択肢に無い・いまと同じなら何も送らない
    pub fn set_model(&mut self, value: &str) -> Vec<String> {
        let (Some(session_id), Some(models)) = (self.session_id.clone(), self.models.as_ref())
        else {
            return Vec::new();
        };
        if models.current == value || !models.options.iter().any(|(v, _)| v == value) {
            return Vec::new();
        }
        match models.config_id.clone() {
            Some(config_id) => vec![self.request(
                "session/set_config_option",
                json!({"sessionId": session_id, "configId": config_id, "value": value}),
                Pending::SetConfig,
            )],
            None => vec![self.request(
                "session/set_model",
                json!({"sessionId": session_id, "modelId": value}),
                Pending::SetModel(value.to_owned()),
            )],
        }
    }

    fn new_session(&mut self) -> String {
        let mcp: Vec<Value> = self
            .mcp
            .iter()
            .map(|server| {
                json!({"name": server.name, "command": server.command, "args": server.args, "env": []})
            })
            .collect();
        let cwd = self.cwd.clone();
        self.request(
            "session/new",
            json!({"cwd": cwd, "mcpServers": mcp}),
            Pending::NewSession,
        )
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
            if std::mem::take(&mut self.session_failed) {
                return vec![self.new_session()];
            }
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
            // CLI からの通知。モデルの選択肢が変わった知らせは、ここで覚える（v4.1.0 R-15）
            (Some("session/update"), None) => {
                let update = &value["params"]["update"];
                if update.get("sessionUpdate").and_then(Value::as_str)
                    == Some("config_option_update")
                {
                    return (self.take_models(update), Vec::new());
                }
                (on_update(update), Vec::new())
            }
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
                // ACP で選べる認証の方法があれば出す（v4.1.0 R-13）
                if !self.auth_methods.is_empty() && kind != Pending::Authenticate {
                    events.push(AgentEvent::AuthMethods(self.auth_methods.clone()));
                }
            }
            // 会話を始められなかった（使えないモデルなど）。待たせていた入力は捨てて往復を終え、
            // 次の入力で送り直す。認証の誤りは、ログインの後に送り直す
            let new_session_failed = kind == Pending::NewSession && !auth;
            if new_session_failed {
                self.queued.clear();
                self.session_failed = true;
            }
            events.push(if kind == Pending::Prompt || new_session_failed {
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
                self.auth_methods = result["authMethods"]
                    .as_array()
                    .map(|methods| {
                        methods
                            .iter()
                            .filter_map(|m| {
                                let id = m.get("id")?.as_str()?.to_owned();
                                let name = m
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .map_or_else(|| id.clone(), |n| one_line(n, 60));
                                Some(AuthMethod { id, name })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                (Vec::new(), vec![self.new_session()])
            }
            Pending::Authenticate => {
                let lines = if self.session_id.is_none() {
                    vec![self.new_session()]
                } else {
                    Vec::new()
                };
                (vec![AgentEvent::Authenticated], lines)
            }
            Pending::SetConfig => (self.take_models(result), Vec::new()),
            Pending::SetModel(value) => {
                let mut events = Vec::new();
                if let Some(models) = self.models.as_mut() {
                    models.current = value;
                    events.push(AgentEvent::Models(models.clone()));
                }
                (events, Vec::new())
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
                let mut events = self.take_models(result);
                let model = self.models.as_ref().map(|m| m.current_name().to_owned());
                events.insert(
                    0,
                    AgentEvent::SessionStarted {
                        session_id: session_id.to_owned(),
                        model,
                    },
                );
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

impl AcpClient {
    /// 応答・通知からモデルの選択肢を読んで覚える（読めたら [`AgentEvent::Models`]）
    fn take_models(&mut self, value: &Value) -> Vec<AgentEvent> {
        match parse_models(value) {
            Some(models) => {
                self.models = Some(models.clone());
                vec![AgentEvent::Models(models)]
            }
            None => Vec::new(),
        }
    }
}

/// モデルの選択肢を読む。`configOptions` の category `model` を優先し、無ければ旧方式の `models`（v4.1.0 R-15）
pub fn parse_models(value: &Value) -> Option<ModelChoices> {
    if let Some(option) = value["configOptions"].as_array().and_then(|options| {
        options.iter().find(|o| {
            o.get("category").and_then(Value::as_str) == Some("model")
                && o.get("type").and_then(Value::as_str).unwrap_or("select") == "select"
        })
    }) {
        let mut choices = Vec::new();
        for item in option["options"].as_array().into_iter().flatten() {
            // 分類の入れ子（`group`）は平らにする
            let inner = item["options"].as_array();
            for choice in inner.map_or_else(|| vec![item], |list| list.iter().collect()) {
                if let Some(v) = choice.get("value").and_then(Value::as_str) {
                    let name = choice.get("name").and_then(Value::as_str).unwrap_or(v);
                    choices.push((v.to_owned(), one_line(name, 60)));
                }
            }
        }
        return Some(ModelChoices {
            config_id: option.get("id").and_then(Value::as_str).map(str::to_owned),
            current: option
                .get("currentValue")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            options: choices,
        });
    }
    let legacy = &value["models"];
    let current = legacy.get("currentModelId").and_then(Value::as_str)?;
    let options = legacy["availableModels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m.get("modelId")?.as_str()?;
            let name = m.get("name").and_then(Value::as_str).unwrap_or(id);
            Some((id.to_owned(), one_line(name, 60)))
        })
        .collect();
    Some(ModelChoices {
        config_id: None,
        current: current.to_owned(),
        options,
    })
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
        Some("tool_call") => {
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .map(|t| one_line(t, 120))
                .unwrap_or_default();
            // `kind` は read・edit などの分類。`other` は何も伝えないので、
            // そのときは題（Copilot では道具の名前）を名前にする（v4.0.1）
            let (name, summary) = match update.get("kind").and_then(Value::as_str) {
                Some(kind) if kind != "other" => (kind.to_owned(), title),
                _ if title.is_empty() => ("tool".to_owned(), String::new()),
                _ => (title, String::new()),
            };
            vec![AgentEvent::ToolUse {
                id: id(),
                name,
                summary,
            }]
        }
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
        // `kind` が other なら、題（道具の名前）を名前にする（v4.0.1）
        let (events, _) = acp.on_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"c2","title":"mdview-replace_range","kind":"other","status":"pending"}}}"#,
        );
        assert_eq!(
            events,
            [AgentEvent::ToolUse {
                id: "c2".into(),
                name: "mdview-replace_range".into(),
                summary: String::new()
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

    /// 認証以外の理由で会話を始められなければ、往復を誤りとして終え、次の入力で送り直す
    #[test]
    fn failed_new_session_ends_the_turn_and_retries() {
        let mut acp = client();
        acp.start();
        let _ = acp.on_line(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#);
        assert!(acp.prompt("こんにちは").is_empty());
        let (events, lines) = acp.on_line(
            r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"Model \"x\" is not available."}}"#,
        );
        assert!(lines.is_empty());
        assert!(matches!(
            &events[..],
            [AgentEvent::TurnEnd { is_error: true, detail: Some(d), .. }] if d.contains("not available")
        ));
        let lines = acp.prompt("もう一度");
        assert_eq!(parse(&lines[0])["method"], "session/new");
        let (_, lines) = acp.on_line(r#"{"jsonrpc":"2.0","id":3,"result":{"sessionId":"s1"}}"#);
        let sent = parse(&lines[0]);
        assert_eq!(sent["method"], "session/prompt");
        assert_eq!(sent["params"]["prompt"][0]["text"], "もう一度");
    }

    /// 会話を始めるまで進める（`initialize` の応答は `init`）
    fn started(init: &str, new_session: &str) -> (AcpClient, Vec<AgentEvent>) {
        let mut acp = client();
        acp.start();
        acp.on_line(init);
        let (events, _) = acp.on_line(new_session);
        (acp, events)
    }

    /// `configOptions` の category `model` を選択肢にし、`session/set_config_option` で切り替える（v4.1.0 R-15）
    #[test]
    fn models_come_from_config_options() {
        let (mut acp, events) = started(
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1","configOptions":[
                {"id":"mode","name":"Mode","category":"mode","type":"select","currentValue":"ask","options":[{"value":"ask","name":"Ask"}]},
                {"id":"model","name":"Model","category":"model","type":"select","currentValue":"gpt-5","options":[
                    {"group":"cloud","name":"Cloud","options":[{"value":"gpt-5","name":"GPT-5"},{"value":"sonnet","name":"Claude Sonnet"}]},
                    {"value":"ollama/llama3","name":"llama3 (local)"}]}]}}"#,
        );
        assert_eq!(
            events[0],
            AgentEvent::SessionStarted {
                session_id: "s1".into(),
                model: Some("GPT-5".into())
            }
        );
        let models = acp.models().unwrap().clone();
        assert_eq!(models.config_id.as_deref(), Some("model"));
        assert_eq!(
            models
                .options
                .iter()
                .map(|(v, _)| v.as_str())
                .collect::<Vec<_>>(),
            ["gpt-5", "sonnet", "ollama/llama3"]
        );
        assert_eq!(events[1], AgentEvent::Models(models));
        // いまと同じ・選択肢に無いものは送らない
        assert!(acp.set_model("gpt-5").is_empty());
        assert!(acp.set_model("nothing").is_empty());
        let line = parse(&acp.set_model("sonnet")[0]);
        assert_eq!(line["method"], "session/set_config_option");
        assert_eq!(line["params"]["configId"], "model");
        assert_eq!(line["params"]["value"], "sonnet");
        let id = line["id"].as_u64().unwrap();
        let (events, _) = acp.on_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"result":{{"configOptions":[{{"id":"model","category":"model","type":"select","currentValue":"sonnet","options":[{{"value":"gpt-5","name":"GPT-5"}},{{"value":"sonnet","name":"Claude Sonnet"}}]}}]}}}}"#
        ));
        assert!(matches!(&events[0], AgentEvent::Models(m) if m.current == "sonnet"));
        // CLI が自分で切り替えた知らせ
        let (events, _) = acp.on_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"config_option_update","configOptions":[{"id":"model","category":"model","type":"select","currentValue":"gpt-5","options":[{"value":"gpt-5","name":"GPT-5"}]}]}}}"#,
        );
        assert!(matches!(&events[0], AgentEvent::Models(m) if m.current == "gpt-5"));
        assert_eq!(acp.models().unwrap().current, "gpt-5");
    }

    /// `configOptions` が無ければ、旧方式の `models` と `session/set_model`
    #[test]
    fn legacy_models_use_set_model() {
        let (mut acp, events) = started(
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1","models":{"currentModelId":"a","availableModels":[{"modelId":"a","name":"A"},{"modelId":"b","name":"B"}]}}}"#,
        );
        assert!(
            matches!(&events[0], AgentEvent::SessionStarted { model: Some(m), .. } if m == "A")
        );
        let line = parse(&acp.set_model("b")[0]);
        assert_eq!(line["method"], "session/set_model");
        assert_eq!(line["params"]["modelId"], "b");
        let id = line["id"].as_u64().unwrap();
        let (events, _) = acp.on_line(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{}}}}"#));
        assert!(matches!(&events[0], AgentEvent::Models(m) if m.current == "b"));
        // 選択肢が無い CLI
        let (acp, _) = started(
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s1"}}"#,
        );
        assert!(acp.models().is_none());
    }

    /// 認証の誤りなら `authMethods` を出し、`authenticate` が通ったら `session/new` を送り直す（v4.1.0 R-13）
    #[test]
    fn auth_methods_then_new_session_again() {
        let mut acp = client();
        acp.start();
        acp.on_line(
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"authMethods":[{"id":"oauth-personal","name":"Log in with Google"},{"id":"api-key"}]}}"#,
        );
        assert_eq!(acp.auth_methods().len(), 2);
        let (events, _) = acp.on_line(
            r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"Authentication required"}}"#,
        );
        assert!(matches!(events[0], AgentEvent::AuthRequired(_)));
        assert_eq!(
            events[1],
            AgentEvent::AuthMethods(vec![
                AuthMethod {
                    id: "oauth-personal".into(),
                    name: "Log in with Google".into()
                },
                AuthMethod {
                    id: "api-key".into(),
                    name: "api-key".into()
                }
            ])
        );
        let line = parse(&acp.authenticate("oauth-personal")[0]);
        assert_eq!(line["method"], "authenticate");
        assert_eq!(line["params"]["methodId"], "oauth-personal");
        let id = line["id"].as_u64().unwrap();
        let (events, lines) =
            acp.on_line(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{}}}}"#));
        assert_eq!(events, [AgentEvent::Authenticated]);
        assert_eq!(parse(&lines[0])["method"], "session/new");
    }
}
