//! AI パネル（v4.0.0 R-01〜R-10）。窓の右端で、利用者が入れた AI エージェントの CLI と話す。
//!
//! - CLI とのやりとりの解釈は `crate::ai`。ここは状態・操作・見た目を受け持つ
//! - **使うには外部通信への同意が要る**（R-09。既定は切る）。同意していなければ、パネルは同意の画面を出す
//! - 文書の読み書きは、CLI に渡す MCP サーバー（`mdview --mcp`）を通す（R-06）。どの窓かは、入力に添える窓の番号で示す
//! - **mdview は資格情報を受け取らない・保存しない・表示しない**。ログインは CLI 自身の流れ（ブラウザで OAuth）に任せる（R-03）

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, row, scrollable, text, text_editor, Space};
use iced::{Element, Length, Task};

use super::{fluent, notice, App};
use crate::ai::acp::{self, AcpClient};
use crate::ai::claude::{self, LoginKind};
use crate::ai::process::{self, Output, Running};
use crate::ai::{AgentEvent, AgentKind, PermissionMode, PermissionRequest};
use crate::render::Message;

/// 会話の欄のスクロールの名前（新しい行が来たら末尾へ送る）
const LOG_ID: &str = "ai-panel-log";
/// 入力欄の名前（パネルを開いたら焦点を移す）
const INPUT_ID: &str = "ai-panel-input";
/// パネルを出しても本文に残す幅（これより狭くなるならパネルを畳む。R-01）
const MAIN_MIN_WIDTH: f32 = 480.0;
/// 会話の欄に残す項目の数（古いものから捨てる）
const ENTRIES_MAX: usize = 400;
/// 会話の一覧に残す数
const HISTORY_MAX: usize = 20;

/// AI パネルへのメッセージ
#[derive(Debug, Clone)]
pub enum AiMessage {
    /// パネルを出す・隠す
    Toggle,
    /// 外部通信に同意する（R-09）
    Consent,
    Input(text_editor::Action),
    Send,
    /// いまの答えを止める
    Stop,
    /// 子プロセスを終えて、新しい会話にする
    NewChat,
    /// 会話の子プロセスから（番号は会話ごと。古い会話のものは捨てる）
    Output(u64, Output),
    /// ログインの子プロセスから
    LoginOutput(u64, Output),
    /// ログインの状態（`claude auth status --json`）と CLI の版
    Probed(Probe),
    Login,
    CancelLogin,
    Logout,
    /// ログアウトが終わった（誤りがあればその説明）
    LoggedOut(Option<String>),
    LoginKind(LoginKind),
    /// 許可の確認への答え（選択肢の値）
    Permission(String),
    /// 答えの一部を写す・文書へ入れる
    Copy(String),
    Insert(String),
    /// 文書を添えるか
    AttachDocument(bool),
    /// 選んでいる所を添える（右クリック・メニュー）
    AskSelection,
    ClearSelection,
    /// 導入の手順・Copilot の取り消しのページを開く
    OpenUrl(&'static str),
    /// 会話の一覧を出す・隠す
    ToggleHistory,
    /// 一覧の会話を再開する
    Resume(String),
    /// 落ちた会話を起こし直す
    Restart,
}

impl AiMessage {
    /// 利用者の操作でないもの（開いているメニューを閉じない）
    pub fn is_background(&self) -> bool {
        matches!(
            self,
            AiMessage::Output(..)
                | AiMessage::LoginOutput(..)
                | AiMessage::Probed(_)
                | AiMessage::LoggedOut(_)
        )
    }
}

/// CLI を調べた結果
#[derive(Debug, Clone)]
pub struct Probe {
    pub kind: AgentKind,
    pub program: Option<PathBuf>,
    pub version: Option<String>,
    pub auth: Auth,
}

/// ログインの状態
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Auth {
    #[default]
    Unknown,
    Checking,
    /// ログイン済み（種類・プラン。個人の情報は入れない）
    In(String),
    Out,
    /// ブラウザで進めているところ
    LoggingIn,
    /// CLI が見つからない
    NotFound,
}

/// 会話の欄の 1 項目
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    User(String),
    Assistant {
        text: String,
        streaming: bool,
    },
    Tool {
        id: String,
        name: String,
        summary: String,
        state: ToolState,
    },
    Notice(String),
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Done,
    Failed,
}

/// 添えた選択範囲
#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    pub start_line: usize,
    pub end_line: usize,
    pub text: String,
}

/// 会話の一覧の 1 件（設定フォルダの `ai-sessions.json`。本文は残さない）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HistoryItem {
    pub id: String,
    pub agent: String,
    pub title: String,
    pub at: String,
}

enum Protocol {
    Claude,
    Acp(AcpClient),
}

/// 動いている会話
struct Session {
    running: Running,
    protocol: Protocol,
    kind: AgentKind,
    session_id: Option<String>,
    /// `--mcp-config` に渡した一時ファイル（終えたら消す）
    mcp_file: Option<PathBuf>,
    /// 一覧に入れる題（最初の入力）
    title: Option<String>,
    /// 始まりの知らせを受けたか
    started: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(file) = self.mcp_file.take() {
            let _ = std::fs::remove_file(file);
        }
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("kind", &self.kind)
            .field("session_id", &self.session_id)
            .finish_non_exhaustive()
    }
}

/// AI パネルの状態
#[derive(Debug, Default)]
pub struct AiPanel {
    pub input: text_editor::Content,
    pub entries: Vec<Entry>,
    pub busy: bool,
    pub auth: Auth,
    pub version: Option<String>,
    pub program: Option<PathBuf>,
    /// 調べた CLI（設定が変わったら調べ直す）
    pub probed: Option<AgentKind>,
    session: Option<Session>,
    generation: u64,
    login: Option<Running>,
    login_generation: u64,
    pub login_kind: LoginKind,
    /// 答えを待っている許可の確認（先頭から出す）
    pub pending: VecDeque<PermissionRequest>,
    /// 「この会話の間は許可」にした道具（Claude Code）
    allowed_tools: HashSet<String>,
    pub attach_document: bool,
    pub selection: Option<Selection>,
    pub history_open: bool,
    pub history: Vec<HistoryItem>,
    /// 落ちた会話（起こし直すときに再開する）
    crashed: Option<(AgentKind, Option<String>)>,
    interrupt_seq: u64,
    /// 「止める」を押した（止めた答えは CLI が誤りとして終えるため、誤りとして出さない）
    stopping: bool,
}

impl AiPanel {
    pub fn new() -> Self {
        Self {
            attach_document: true,
            history: load_history(),
            ..Self::default()
        }
    }

    /// 子プロセスを全部止める（窓を閉じるとき・アプリを終えるとき。R-10）
    pub fn shutdown(&mut self) {
        self.stopping = false;
        self.session = None;
        self.login = None;
        self.pending.clear();
        self.busy = false;
    }

    fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
        if self.entries.len() > ENTRIES_MAX {
            let extra = self.entries.len() - ENTRIES_MAX;
            self.entries.drain(..extra);
        }
    }

    /// CLI から届いたものを欄へ当てる。CLI へ返す行を返す
    fn apply(&mut self, event: AgentEvent) -> Vec<String> {
        match event {
            AgentEvent::SessionStarted { session_id, model } => {
                // Claude Code は答えのたびに知らせてくる。同じ会話なら何もしない
                let same = self.session.as_ref().is_some_and(|s| {
                    s.session_id.as_deref() == Some(session_id.as_str()) && s.started
                });
                if same {
                    return Vec::new();
                }
                if let Some(session) = self.session.as_mut() {
                    session.started = true;
                    session.session_id = Some(session_id.clone());
                    if let Some(title) = session.title.clone() {
                        remember(&mut self.history, session.kind, &session_id, &title);
                    }
                }
                if let Some(model) = model {
                    self.push(Entry::Notice(format!("モデル: {model}")));
                }
            }
            AgentEvent::TextDelta(delta) => match self.entries.last_mut() {
                Some(Entry::Assistant {
                    text,
                    streaming: true,
                }) => text.push_str(&delta),
                _ => self.push(Entry::Assistant {
                    text: delta,
                    streaming: true,
                }),
            },
            AgentEvent::Text(full) => match self.entries.last_mut() {
                Some(Entry::Assistant { text, streaming }) if *streaming => {
                    *text = full;
                    *streaming = false;
                }
                _ => self.push(Entry::Assistant {
                    text: full,
                    streaming: false,
                }),
            },
            AgentEvent::Thought(_) => {}
            AgentEvent::ToolUse { id, name, summary } => {
                self.finish_streaming();
                self.push(Entry::Tool {
                    id,
                    name,
                    summary,
                    state: ToolState::Running,
                });
            }
            AgentEvent::ToolResult { id, is_error } => {
                for entry in self.entries.iter_mut().rev() {
                    if let Entry::Tool {
                        id: tool_id, state, ..
                    } = entry
                    {
                        if *tool_id == id {
                            *state = if is_error {
                                ToolState::Failed
                            } else {
                                ToolState::Done
                            };
                            break;
                        }
                    }
                }
            }
            AgentEvent::Permission(request) => {
                let claude = matches!(
                    self.session.as_ref().map(|s| &s.protocol),
                    Some(Protocol::Claude)
                );
                // 「この会話の間は許可」にした道具は、聞かずに許す
                if claude && self.allowed_tools.contains(&request.tool) {
                    return vec![claude::encode_permission(&request, true)];
                }
                self.pending.push_back(request);
            }
            AgentEvent::TurnEnd {
                is_error,
                detail,
                cost_usd,
            } => {
                self.finish_streaming();
                self.busy = false;
                if std::mem::take(&mut self.stopping) {
                    // 止めた答え。**止まってから知らせる**（押した時に出すと、止まるまでに届いた字が別の吹き出しに分かれる）
                    self.push(Entry::Notice("止めました".into()));
                } else if is_error {
                    self.push(Entry::Error(
                        detail.unwrap_or_else(|| "誤りで終わりました".into()),
                    ));
                } else if let Some(detail) = detail {
                    self.push(Entry::Notice(format!("終わった理由: {detail}")));
                }
                if let Some(cost) = cost_usd {
                    self.push(Entry::Notice(format!("この会話の費用の目安: ${cost:.4}")));
                }
            }
            AgentEvent::AuthRequired(_) => {
                self.auth = Auth::Out;
                self.push(Entry::Error(
                    "ログインが要ります。上の「ログイン」を押すと、ブラウザでログインできます"
                        .into(),
                ));
            }
            AgentEvent::Error(message) => self.push(Entry::Error(message)),
        }
        Vec::new()
    }

    fn finish_streaming(&mut self) {
        if let Some(Entry::Assistant { streaming, .. }) = self.entries.last_mut() {
            *streaming = false;
        }
    }

    /// CLI へ行を送る（送れなければ欄に誤りを出す）
    fn send_lines(&mut self, lines: Vec<String>) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        for line in lines {
            if let Err(error) = session.running.send(&line) {
                self.entries
                    .push(Entry::Error(format!("CLI へ送れませんでした: {error}")));
                break;
            }
        }
    }
}

impl App {
    /// パネルを出すか（本文を覆う画面を出している間は出さない）
    pub(super) fn ai_panel_shown(&self) -> bool {
        self.settings.ai_panel_visible
            && !self.focus_mode
            // 窓が狭いときは本文を優先して畳む（R-01）
            && self.window_width - self.settings.ai_panel_width >= MAIN_MIN_WIDTH
            && self.settings_screen.is_none()
            && self.browser.is_none()
            && !self.about_open
            && self.figure.is_none()
            && self.diff_screen.is_none()
            && self.merge_screen.is_none()
            && self.folder_screen.is_none()
    }

    /// CLI を起こしてよいか。**試験の口では起こさない**（外へ送るため）。
    /// 手で流す確認だけ、環境変数 `<APP>_AUTOMATION_AI=1`（既定の版は `MDVIEW_AUTOMATION_AI`）で許す（CI では立てない）
    fn ai_live_allowed(&self) -> bool {
        !self.automation
            || std::env::var(mdview_core::env_name("AUTOMATION_AI")).is_ok_and(|v| v == "1")
    }

    /// 試験の口に見せる AI パネルの状態
    pub(super) fn ai_automation_state(&self) -> serde_json::Value {
        use serde_json::json;
        let entries: Vec<_> = self
            .ai
            .entries
            .iter()
            .map(|entry| match entry {
                Entry::User(t) => json!({"kind": "user", "text": t}),
                Entry::Assistant { text, streaming } => {
                    json!({"kind": "assistant", "text": text, "streaming": streaming})
                }
                Entry::Tool {
                    name,
                    summary,
                    state,
                    ..
                } => json!({
                    "kind": "tool", "name": name, "summary": summary,
                    "state": format!("{state:?}").to_lowercase(),
                }),
                Entry::Notice(t) => json!({"kind": "notice", "text": t}),
                Entry::Error(t) => json!({"kind": "error", "text": t}),
            })
            .collect();
        let pending: Vec<_> = self
            .ai
            .pending
            .iter()
            .map(|r| {
                json!({
                    "tool": r.tool, "summary": r.summary,
                    "options": r.options.iter().map(|o| o.id.clone()).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "visible": self.settings.ai_panel_visible,
            "shown": self.ai_panel_shown(),
            "enabled": self.settings.ai_panel_enabled,
            "busy": self.ai.busy,
            "auth": format!("{:?}", self.ai.auth),
            "version": self.ai.version,
            "running": self.ai.session.is_some(),
            "entries": entries,
            "pending": pending,
        })
    }

    /// 試験の口の `ai` の頼み（`send`・`answer`・`stop`・`new`・`probe`・`ask_selection`）
    pub(super) fn ai_automation(
        &mut self,
        action: &str,
        value: Option<&str>,
    ) -> Result<Task<Message>, String> {
        Ok(match action {
            "send" => {
                self.ai.input = text_editor::Content::with_text(value.ok_or("value がありません")?);
                self.ai_send()
            }
            "answer" => {
                self.ai_answer(value.ok_or("value がありません")?);
                Task::none()
            }
            "stop" => {
                self.ai_stop();
                Task::none()
            }
            "new" => self.ai_message(AiMessage::NewChat),
            "probe" => {
                self.ai.probed = None;
                self.ai.auth = Auth::Unknown;
                self.ai_probe()
            }
            "ask_selection" => self.ai_message(AiMessage::AskSelection),
            other => return Err(format!("知らない操作です: {other}")),
        })
    }

    fn ai_kind(&self) -> AgentKind {
        AgentKind::from_key(&self.settings.ai_agent).unwrap_or_default()
    }

    fn ai_mode(&self) -> PermissionMode {
        PermissionMode::from_key(&self.settings.ai_permission_mode).unwrap_or_default()
    }

    /// AI パネルを出しているときの幅のつまみ
    pub(super) fn ai_width(&mut self, delta: f32) {
        use mdview_core::io::settings::{AI_PANEL_WIDTH_MAX, AI_PANEL_WIDTH_MIN};
        // つまみはパネルの左にある。右へ動かすとパネルは狭くなる
        self.settings.ai_panel_width =
            (self.settings.ai_panel_width - delta).clamp(AI_PANEL_WIDTH_MIN, AI_PANEL_WIDTH_MAX);
        self.touch_settings();
    }

    /// 設定画面の「AI パネルを使う」（R-08・R-09）。**同意が無ければ入れず、パネルで同意を聞く**
    pub(super) fn ai_set_enabled(&mut self, on: bool) {
        if !on {
            self.settings.ai_panel_enabled = false;
            self.ai.shutdown();
            return;
        }
        if self.settings.ai_consent_at.is_empty() {
            self.settings.ai_panel_visible = true;
            self.notice = Some(notice::Notice::plain(
                "AI パネルで、外部への送信について確認してから使えるようになります",
            ));
        } else {
            self.settings.ai_panel_enabled = true;
        }
    }

    /// 同意を取り消す（R-09）。使うのも切る
    pub(super) fn ai_revoke_consent(&mut self) {
        self.settings.ai_consent_at.clear();
        self.settings.ai_panel_enabled = false;
        self.ai.shutdown();
    }

    /// 使う CLI・実行ファイルの場所が変わった（会話を終え、調べ直す）
    pub(super) fn ai_agent_changed(&mut self) {
        self.ai.shutdown();
        self.ai.probed = None;
        self.ai.auth = Auth::Unknown;
        self.ai.allowed_tools.clear();
    }

    pub(super) fn ai_message(&mut self, message: AiMessage) -> Task<Message> {
        match message {
            AiMessage::Toggle => {
                self.settings.ai_panel_visible = !self.settings.ai_panel_visible;
                self.touch_settings();
                if self.settings.ai_panel_visible {
                    if self.window_width - self.settings.ai_panel_width < MAIN_MIN_WIDTH {
                        self.notice = Some(notice::Notice::plain(
                            "窓が狭いため、AI パネルを畳んでいます（窓を広げると出ます）",
                        ));
                    }
                    return Task::batch([self.ai_probe(), self.ai_focus_input()]);
                }
            }
            AiMessage::Consent => {
                self.settings.ai_consent_at =
                    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
                self.settings.ai_panel_enabled = true;
                self.touch_settings_now();
                return Task::batch([self.ai_probe(), self.ai_focus_input()]);
            }
            AiMessage::Input(action) => self.ai.input.perform(action),
            AiMessage::Send => return self.ai_send(),
            AiMessage::Stop => self.ai_stop(),
            AiMessage::NewChat => {
                self.ai.session = None;
                self.ai.pending.clear();
                self.ai.allowed_tools.clear();
                self.ai.busy = false;
                self.ai.crashed = None;
                self.ai.entries.clear();
            }
            AiMessage::Output(generation, output) => {
                if generation == self.ai.generation {
                    return self.ai_output(output);
                }
            }
            AiMessage::LoginOutput(generation, output) => {
                if generation == self.ai.login_generation {
                    return self.ai_login_output(output);
                }
            }
            AiMessage::Probed(probe) => {
                if probe.kind == self.ai_kind() {
                    self.ai.program = probe.program;
                    self.ai.version = probe.version;
                    // ログインの途中なら、そのまま（終わってから調べ直す）
                    if self.ai.auth != Auth::LoggingIn {
                        self.ai.auth = probe.auth;
                    }
                    self.ai.probed = Some(probe.kind);
                }
            }
            AiMessage::Login => return self.ai_login(),
            AiMessage::CancelLogin => {
                self.ai.login = None;
                self.ai.auth = Auth::Unknown;
                return self.ai_probe();
            }
            AiMessage::Logout => return self.ai_logout(),
            AiMessage::LoggedOut(error) => {
                if let Some(error) = error {
                    self.ai
                        .push(Entry::Error(format!("ログアウトできませんでした: {error}")));
                }
                self.ai.auth = Auth::Unknown;
                self.ai.probed = None;
                return self.ai_probe();
            }
            AiMessage::LoginKind(kind) => self.ai.login_kind = kind,
            AiMessage::Permission(option) => self.ai_answer(&option),
            AiMessage::Copy(text) => return iced::clipboard::write(text),
            AiMessage::Insert(text) => self.ai_insert(&text),
            AiMessage::AttachDocument(on) => self.ai.attach_document = on,
            AiMessage::AskSelection => {
                self.ai.selection = self.ai_current_selection();
                if !self.settings.ai_panel_visible {
                    self.settings.ai_panel_visible = true;
                    self.touch_settings();
                    return Task::batch([self.ai_probe(), self.ai_focus_input()]);
                }
                return self.ai_focus_input();
            }
            AiMessage::ClearSelection => self.ai.selection = None,
            AiMessage::OpenUrl(url) => {
                if let Err(error) = self.launch_external(url) {
                    self.notice = Some(notice::Notice::plain(format!("開けませんでした: {error}")));
                }
            }
            AiMessage::ToggleHistory => self.ai.history_open = !self.ai.history_open,
            AiMessage::Resume(id) => {
                self.ai.history_open = false;
                self.ai.session = None;
                self.ai.entries.clear();
                self.ai.pending.clear();
                self.ai.allowed_tools.clear();
                return self.ai_start(Some(id));
            }
            AiMessage::Restart => {
                let resume = self.ai.crashed.take().and_then(|(_, id)| id);
                return self.ai_start(resume);
            }
        }
        Task::none()
    }

    /// 入力欄へ移る（パネルを開いたとき。OPEN-404）
    fn ai_focus_input(&self) -> Task<Message> {
        if self.settings.ai_panel_enabled {
            iced::widget::operation::focus(INPUT_ID)
        } else {
            Task::none()
        }
    }

    /// CLI を探し、版とログインの状態を調べる（裏のスレッドで）
    fn ai_probe(&mut self) -> Task<Message> {
        if !self.settings.ai_panel_enabled {
            return Task::none();
        }
        let kind = self.ai_kind();
        if self.ai.probed == Some(kind) && self.ai.auth != Auth::Unknown {
            return Task::none();
        }
        if !self.ai_live_allowed() {
            // 試験の口では外のプログラムを起こさない
            return Task::none();
        }
        self.ai.auth = Auth::Checking;
        let configured = self.settings.ai_agent_path.clone();
        let cwd = std::env::temp_dir();
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let program = process::resolve(&configured, kind.program());
            let Some(program) = program else {
                let _ = sender.send(Probe {
                    kind,
                    program: None,
                    version: None,
                    auth: Auth::NotFound,
                });
                return;
            };
            let version = process::run_to_end(&program, &["--version".to_owned()], &cwd)
                .ok()
                .and_then(|(code, out, _)| {
                    (code == 0).then(|| out.lines().next().unwrap_or("").trim().to_owned())
                })
                .filter(|v| !v.is_empty());
            let auth = match kind {
                AgentKind::ClaudeCode => {
                    match process::run_to_end(&program, &claude::status_args(), &cwd) {
                        Ok((_, out, _)) => match claude::parse_status(&out) {
                            Some(status) if status.logged_in => Auth::In(
                                [status.method, status.plan]
                                    .into_iter()
                                    .flatten()
                                    .collect::<Vec<_>>()
                                    .join(" / "),
                            ),
                            Some(_) => Auth::Out,
                            None => Auth::Unknown,
                        },
                        Err(_) => Auth::Unknown,
                    }
                }
                // Copilot には状態を調べる口が無い。会話を始めて分かる
                AgentKind::Copilot => Auth::Unknown,
            };
            let _ = sender.send(Probe {
                kind,
                program: Some(program),
                version,
                auth,
            });
        });
        Task::perform(receiver, move |probe| {
            Message::Ai(AiMessage::Probed(probe.unwrap_or(Probe {
                kind,
                program: None,
                version: None,
                auth: Auth::Unknown,
            })))
        })
    }

    /// CLI の作業フォルダ（R-05）。設定 → 文書のフォルダ → ホーム
    fn ai_working_dir(&self) -> PathBuf {
        let configured = self.settings.ai_working_dir.trim();
        if !configured.is_empty() && Path::new(configured).is_dir() {
            return PathBuf::from(configured);
        }
        if let Some(dir) = self.meta.path.as_deref().and_then(Path::parent) {
            if dir.is_dir() {
                return dir.to_path_buf();
            }
        }
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir)
    }

    /// 会話の子プロセスを起こす
    fn ai_start(&mut self, resume: Option<String>) -> Task<Message> {
        if !self.ai_live_allowed() {
            self.ai
                .push(Entry::Error("試験の口では CLI を起こしません".into()));
            return Task::none();
        }
        let kind = self.ai_kind();
        let Some(program) = self
            .ai
            .program
            .clone()
            .or_else(|| process::resolve(&self.settings.ai_agent_path, kind.program()))
        else {
            self.ai.auth = Auth::NotFound;
            self.ai
                .push(Entry::Error(format!("{} が見つかりません", kind.label())));
            return Task::none();
        };
        let cwd = self.ai_working_dir();
        // mdview の MCP サーバー（R-06）。切っていれば渡さない
        let exe = std::env::current_exe().ok();
        let mcp = exe.filter(|_| self.settings.mcp_enabled);
        if mcp.is_none() {
            self.ai.push(Entry::Notice(
                "MCP サーバーを切っているため、AI は開いている文書を直に読み書きできません（設定の「MCP」）".into(),
            ));
        }
        let mcp_args = vec!["--mcp".to_owned()];
        let mut mcp_file = None;
        let (args, protocol) = match kind {
            AgentKind::ClaudeCode => {
                // JSON は一時ファイルで渡す（`.cmd` 経由だと引数の引用符が崩れるため）
                let config = mcp.as_ref().and_then(|exe| {
                    let file = std::env::temp_dir().join(format!(
                        "{}-ai-mcp-{}-{}.json",
                        mdview_core::APP_NAME,
                        std::process::id(),
                        self.ai.generation + 1
                    ));
                    std::fs::write(&file, claude::mcp_config(exe, &mcp_args)).ok()?;
                    mcp_file = Some(file.clone());
                    Some(file.display().to_string())
                });
                (
                    claude::session_args(self.ai_mode(), config.as_deref(), resume.as_deref()),
                    Protocol::Claude,
                )
            }
            AgentKind::Copilot => {
                let servers = mcp
                    .iter()
                    .map(|exe| acp::McpServer {
                        name: mdview_core::APP_NAME.into(),
                        command: exe.display().to_string(),
                        args: mcp_args.clone(),
                    })
                    .collect();
                (
                    acp::session_args(),
                    Protocol::Acp(AcpClient::new(&cwd, servers)),
                )
            }
        };
        let (running, receiver) = match process::spawn(&program, &args, &cwd) {
            Ok(pair) => pair,
            Err(error) => {
                if let Some(file) = mcp_file {
                    let _ = std::fs::remove_file(file);
                }
                self.ai.push(Entry::Error(format!(
                    "{} を起こせませんでした: {error}",
                    kind.label()
                )));
                return Task::none();
            }
        };
        self.ai.generation += 1;
        let generation = self.ai.generation;
        self.ai.session = Some(Session {
            running,
            protocol,
            kind,
            session_id: resume.clone(),
            mcp_file,
            title: None,
            started: false,
        });
        self.ai.crashed = None;
        if resume.is_some() {
            self.ai.push(Entry::Notice("前の会話を再開しました".into()));
        }
        // ACP は最初に挨拶を送る
        let first = match self.ai.session.as_mut().map(|s| &mut s.protocol) {
            Some(Protocol::Acp(client)) => client.start(),
            _ => Vec::new(),
        };
        self.ai.send_lines(first);
        Task::run(receiver, move |output| {
            Message::Ai(AiMessage::Output(generation, output))
        })
    }

    /// 入力に添える前書き（R-05）。どの窓か・文書・選択範囲
    fn ai_context(&self) -> String {
        let app = mdview_core::APP_NAME;
        let mut lines = vec![format!(
            "[{app}] Markdown エディタ {app} の窓（pid {}）から送っています。開いている文書を読む・直すときは、MCP サーバー {app} の道具に pid {} を渡してください。",
            std::process::id(),
            std::process::id()
        )];
        if self.ai.attach_document {
            match self.meta.path.as_deref() {
                Some(path) => lines.push(format!("[{app}] 開いている文書: {}", path.display())),
                None => lines.push(format!("[{app}] 開いている文書: 無題（保存していない）")),
            }
        }
        if let Some(selection) = &self.ai.selection {
            lines.push(format!(
                "[{app}] 選択範囲（{}〜{} 行目）:\n````\n{}\n````",
                selection.start_line, selection.end_line, selection.text
            ));
        }
        lines.join("\n")
    }

    fn ai_send(&mut self) -> Task<Message> {
        let input = self.ai.input.text();
        let input = input.trim_end_matches('\n').to_owned();
        if input.trim().is_empty() || self.ai.busy || !self.settings.ai_panel_enabled {
            return Task::none();
        }
        let mut task = Task::none();
        if self.ai.session.is_none() {
            task = self.ai_start(None);
            if self.ai.session.is_none() {
                return task;
            }
        }
        let message = format!("{}\n\n{}", self.ai_context(), input);
        let lines = match self.ai.session.as_mut() {
            Some(session) => {
                if session.title.is_none() {
                    let title = crate::ai::one_line(&input, 60);
                    if let Some(id) = session.session_id.clone() {
                        remember(&mut self.ai.history, session.kind, &id, &title);
                    }
                    session.title = Some(title);
                }
                match &mut session.protocol {
                    Protocol::Claude => vec![claude::encode_user(&message)],
                    Protocol::Acp(client) => client.prompt(&message),
                }
            }
            None => Vec::new(),
        };
        self.ai.send_lines(lines);
        self.ai.push(Entry::User(input));
        if let Some(selection) = self.ai.selection.take() {
            self.ai.push(Entry::Notice(format!(
                "選択範囲（{}〜{} 行目）を添えました",
                selection.start_line, selection.end_line
            )));
        }
        self.ai.busy = true;
        self.ai.input = text_editor::Content::new();
        Task::batch([task, iced::widget::operation::snap_to_end(LOG_ID)])
    }

    fn ai_stop(&mut self) {
        let mut lines = Vec::new();
        // 待たせている許可の確認は取り消す
        let pending: Vec<_> = self.ai.pending.drain(..).collect();
        let interrupt_seq = {
            self.ai.interrupt_seq += 1;
            self.ai.interrupt_seq
        };
        if let Some(session) = self.ai.session.as_mut() {
            match &session.protocol {
                Protocol::Claude => {
                    for request in &pending {
                        lines.push(claude::encode_permission(request, false));
                    }
                    lines.push(claude::encode_interrupt(interrupt_seq));
                }
                Protocol::Acp(client) => {
                    for request in &pending {
                        lines.push(AcpClient::answer_permission(request, None));
                    }
                    lines.extend(client.cancel());
                }
            }
        }
        self.ai.send_lines(lines);
        self.ai.stopping = self.ai.busy;
    }

    fn ai_output(&mut self, output: Output) -> Task<Message> {
        match output {
            Output::Line(line) => {
                let (events, mut replies) = match self.ai.session.as_mut().map(|s| &mut s.protocol)
                {
                    Some(Protocol::Claude) => (claude::parse_line(&line), Vec::new()),
                    Some(Protocol::Acp(client)) => client.on_line(&line),
                    None => return Task::none(),
                };
                for event in events {
                    replies.extend(self.ai.apply(event));
                }
                self.ai.send_lines(replies);
                iced::widget::operation::snap_to_end(LOG_ID)
            }
            Output::Exited { stderr } => {
                let Some(mut session) = self.ai.session.take() else {
                    return Task::none();
                };
                let code = session.running.exit_code();
                let was_busy = self.ai.busy;
                self.ai.busy = false;
                self.ai.pending.clear();
                if was_busy || code.is_some_and(|c| c != 0) {
                    let mut message = format!(
                        "{} が終わりました（終了コード: {}）",
                        session.kind.label(),
                        code.map_or_else(|| "不明".to_owned(), |c| c.to_string())
                    );
                    let tail: Vec<_> = stderr.iter().rev().take(8).rev().cloned().collect();
                    if !tail.is_empty() {
                        message.push('\n');
                        message.push_str(&tail.join("\n"));
                    }
                    if tail.iter().any(|l| claude::looks_like_auth_error(l)) {
                        self.ai.auth = Auth::Out;
                    }
                    self.ai.push(Entry::Error(message));
                    self.ai.crashed = Some((session.kind, session.session_id.clone()));
                }
                iced::widget::operation::snap_to_end(LOG_ID)
            }
        }
    }

    fn ai_answer(&mut self, option: &str) {
        let Some(request) = self.ai.pending.pop_front() else {
            return;
        };
        let line = match self.ai.session.as_ref().map(|s| &s.protocol) {
            Some(Protocol::Claude) => {
                if option == claude::ALLOW_SESSION {
                    self.ai.allowed_tools.insert(request.tool.clone());
                }
                claude::encode_permission(&request, option != claude::DENY)
            }
            Some(Protocol::Acp(_)) => AcpClient::answer_permission(&request, Some(option)),
            None => return,
        };
        let allowed = request
            .options
            .iter()
            .find(|o| o.id == option)
            .is_some_and(|o| o.allow);
        self.ai.push(Entry::Notice(format!(
            "{}: {}{}",
            if allowed { "許可" } else { "拒否" },
            request.tool,
            if request.summary.is_empty() {
                String::new()
            } else {
                format!("（{}）", request.summary)
            }
        )));
        self.ai.send_lines(vec![line]);
    }

    /// ログイン（R-03）。CLI がブラウザを開いて OAuth を進める。**mdview は資格情報に触れない**
    fn ai_login(&mut self) -> Task<Message> {
        if !self.ai_live_allowed() {
            return Task::none();
        }
        let kind = self.ai_kind();
        let Some(program) = self.ai.program.clone() else {
            return self.ai_probe();
        };
        let args = match kind {
            AgentKind::ClaudeCode => claude::login_args(self.ai.login_kind),
            AgentKind::Copilot => acp::login_args(),
        };
        match process::spawn(&program, &args, &std::env::temp_dir()) {
            Ok((running, receiver)) => {
                self.ai.login = Some(running);
                self.ai.login_generation += 1;
                self.ai.auth = Auth::LoggingIn;
                self.ai.push(Entry::Notice(
                    "ブラウザでログインを続けてください。終わるとここに戻ります".into(),
                ));
                let generation = self.ai.login_generation;
                Task::run(receiver, move |output| {
                    Message::Ai(AiMessage::LoginOutput(generation, output))
                })
            }
            Err(error) => {
                self.ai.push(Entry::Error(format!(
                    "ログインを始められませんでした: {error}"
                )));
                Task::none()
            }
        }
    }

    fn ai_login_output(&mut self, output: Output) -> Task<Message> {
        match output {
            // ブラウザが開かなかったときのため、CLI の案内（URL・確認の番号）を出す
            Output::Line(line) => {
                let line = line.trim();
                if !line.is_empty() {
                    self.ai.push(Entry::Notice(line.to_owned()));
                }
                iced::widget::operation::snap_to_end(LOG_ID)
            }
            Output::Exited { stderr } => {
                let code = self.ai.login.as_mut().and_then(Running::exit_code);
                self.ai.login = None;
                if code.is_some_and(|c| c != 0) {
                    let tail = stderr
                        .iter()
                        .rev()
                        .take(4)
                        .rev()
                        .cloned()
                        .collect::<Vec<_>>();
                    self.ai.push(Entry::Error(format!(
                        "ログインが終わりませんでした（終了コード: {}）{}{}",
                        code.unwrap_or(-1),
                        if tail.is_empty() { "" } else { "\n" },
                        tail.join("\n")
                    )));
                }
                self.ai.auth = Auth::Unknown;
                self.ai.probed = None;
                self.ai_probe()
            }
        }
    }

    fn ai_logout(&mut self) -> Task<Message> {
        match self.ai_kind() {
            // Copilot には取り消すコマンドが無い。GitHub の設定を開く
            AgentKind::Copilot => self.ai_message(AiMessage::OpenUrl(acp::REVOKE_URL)),
            AgentKind::ClaudeCode => {
                if !self.ai_live_allowed() {
                    return Task::none();
                }
                let Some(program) = self.ai.program.clone() else {
                    return Task::none();
                };
                self.ai.session = None;
                self.ai.auth = Auth::Checking;
                // **画面のスレッドで待たない**
                let (sender, receiver) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || {
                    let result = process::run_to_end(
                        &program,
                        &claude::logout_args(),
                        &std::env::temp_dir(),
                    )
                    .map_err(|error| error.to_string())
                    .and_then(|(code, _, err)| {
                        if code == 0 {
                            Ok(())
                        } else {
                            Err(crate::ai::one_line(&err, 200))
                        }
                    });
                    let _ = sender.send(result.err());
                });
                Task::perform(receiver, |error| {
                    Message::Ai(AiMessage::LoggedOut(error.unwrap_or_default()))
                })
            }
        }
    }

    /// 選んでいる所（R-05）
    fn ai_current_selection(&self) -> Option<Selection> {
        let range = self.selected()?;
        let text = self.document.text().byte_slice(range.clone()).to_string();
        if text.is_empty() {
            return None;
        }
        let all = self.document.text();
        let start_line = all.byte_to_line(range.start) + 1;
        let end_line = all.byte_to_line(range.end.saturating_sub(1).max(range.start)) + 1;
        Some(Selection {
            start_line,
            end_line,
            text,
        })
    }

    /// 答えの一部を文書へ入れる（R-06。選んでいれば置き換え。1 つの編集）
    fn ai_insert(&mut self, text: &str) {
        if self.read_only {
            self.notice = Some(notice::Notice::plain("読み取り専用の窓には入れられません"));
            return;
        }
        self.insert(text);
    }

    /// パネルの見た目
    pub(super) fn ai_panel_view(&self) -> Element<'_, Message> {
        let kind = self.ai_kind();
        let header = row![
            text("AI パネル").size(14),
            Space::new().width(Length::Fill),
            small_button("履歴", AiMessage::ToggleHistory),
            small_button("新しい会話", AiMessage::NewChat),
            small_button("✕", AiMessage::Toggle),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let body: Element<'_, Message> = if !self.settings.ai_panel_enabled {
            self.ai_consent_view(kind)
        } else if self.ai.history_open {
            self.ai_history_view(kind)
        } else {
            self.ai_chat_view(kind)
        };
        container(column![header, body].spacing(8))
            .padding(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(fluent::card)
            .into()
    }

    /// 外部通信への同意（R-09）
    fn ai_consent_view(&self, kind: AgentKind) -> Element<'_, Message> {
        let body = column![
            text("外部への送信について").size(13),
            text(format!(
                "AI パネルは、あなたのコンピューターに入っている AI エージェントの CLI（いまは {}）を起こして話します。使い始めると、次のものが CLI を通じてその提供元（Anthropic・GitHub など）へ送られます。",
                kind.label()
            ))
            .size(12),
            text("・あなたの入力と、添えたもの（開いている文書の場所・選択範囲）").size(12),
            text("・CLI の道具が読んだ、作業フォルダのファイルの中身（道具を使うときは確認します）").size(12),
            text(format!("送り先は CLI の提供元で、{app} の作者ではありません。ログインは CLI がブラウザで行い、{app} はパスワードやトークンを受け取りません。同意は設定の「AI パネル」から取り消せます。", app = mdview_core::APP_NAME)).size(12),
            row![
                button(text("同意して使う").size(12))
                    .style(fluent::accent)
                    .padding([4, 12])
                    .on_press(Message::Ai(AiMessage::Consent)),
                button(text("閉じる").size(12))
                    .style(fluent::standard)
                    .padding([4, 12])
                    .on_press(Message::Ai(AiMessage::Toggle)),
            ]
            .spacing(8),
        ]
        .spacing(8);
        scrollable(body).height(Length::Fill).into()
    }

    fn ai_history_view(&self, kind: AgentKind) -> Element<'_, Message> {
        let mut list = column![text("前の会話（選ぶと再開します）").size(12)].spacing(4);
        let items: Vec<_> = self
            .ai
            .history
            .iter()
            .filter(|item| item.agent == kind.key())
            .collect();
        if items.is_empty() {
            list = list.push(text("まだありません").size(12));
        }
        if kind == AgentKind::Copilot {
            list =
                list.push(text("GitHub Copilot CLI の会話は、ここからは再開できません").size(11));
        }
        for item in items {
            let entry = button(
                column![
                    text(item.title.clone()).size(12),
                    text(item.at.clone()).size(10)
                ]
                .spacing(2),
            )
            .width(Length::Fill)
            .style(fluent::standard)
            .on_press_maybe(
                (kind == AgentKind::ClaudeCode)
                    .then(|| Message::Ai(AiMessage::Resume(item.id.clone()))),
            );
            list = list.push(entry);
        }
        scrollable(list).height(Length::Fill).into()
    }

    fn ai_status_line(&self, kind: AgentKind) -> Element<'_, Message> {
        let name = match &self.ai.version {
            Some(version) => format!("{} {version}", kind.label()),
            None => kind.label().to_owned(),
        };
        let mut line = row![text(name).size(11)]
            .spacing(6)
            .align_y(iced::Alignment::Center);
        line = line.push(Space::new().width(Length::Fill));
        match &self.ai.auth {
            Auth::NotFound => {
                line = line.push(text("見つかりません").size(11));
                line = line.push(small_button(
                    "導入の手順",
                    AiMessage::OpenUrl(kind.install_url()),
                ));
            }
            Auth::Checking => line = line.push(text("調べています…").size(11)),
            Auth::LoggingIn => {
                line = line.push(text("ブラウザでログイン中…").size(11));
                line = line.push(small_button("やめる", AiMessage::CancelLogin));
            }
            Auth::In(what) => {
                line = line.push(text(format!("ログイン済み（{what}）")).size(11));
                line = line.push(small_button("ログアウト", AiMessage::Logout));
            }
            Auth::Out | Auth::Unknown => {
                if self.ai.auth == Auth::Out {
                    line = line.push(text("未ログイン").size(11));
                }
                if kind == AgentKind::ClaudeCode {
                    line = line.push(
                        fluent::pick_list(LoginKind::ALL.to_vec(), Some(self.ai.login_kind), |k| {
                            Message::Ai(AiMessage::LoginKind(k))
                        })
                        .text_size(11),
                    );
                }
                line = line.push(small_button("ログイン", AiMessage::Login));
                if kind == AgentKind::Copilot {
                    line = line.push(small_button("ログアウト", AiMessage::Logout));
                }
            }
        }
        line.into()
    }

    fn ai_chat_view(&self, kind: AgentKind) -> Element<'_, Message> {
        let mut log = column![].spacing(8).padding([0, 4]);
        if self.ai.entries.is_empty() {
            log = log.push(
                text("開いている文書について聞いたり、直してもらったりできます。エディタで選んだ所を右クリックし「選択範囲を AI パネルで聞く」で、その部分を添えられます。")
                    .size(12),
            );
        }
        for entry in &self.ai.entries {
            log = log.push(entry_view(entry));
        }
        let log = scrollable(log)
            .id(LOG_ID)
            // スクロールバーを文字に重ねない（右端の字が隠れる）
            .spacing(6)
            .height(Length::Fill)
            .width(Length::Fill);

        let mut bottom = column![].spacing(6);
        // 許可の確認（R-07）
        if let Some(request) = self.ai.pending.front() {
            let mut options = row![].spacing(6);
            for option in &request.options {
                options = options.push(
                    button(text(option.label.clone()).size(12))
                        .padding([3, 10])
                        .style(if option.allow {
                            fluent::accent
                        } else {
                            fluent::standard
                        })
                        .on_press(Message::Ai(AiMessage::Permission(option.id.clone()))),
                );
            }
            bottom = bottom.push(
                container(
                    column![
                        text(format!("許可しますか: {}", request.tool)).size(12),
                        text(request.summary.clone()).size(11),
                        options,
                    ]
                    .spacing(6),
                )
                .padding(8)
                .width(Length::Fill)
                .style(fluent::card),
            );
        }
        // 添えるもの（R-05）
        let mut attach = row![iced::widget::checkbox(self.ai.attach_document)
            .label("文書の場所を添える")
            .text_size(11)
            .on_toggle(|on| Message::Ai(AiMessage::AttachDocument(on)))]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        if let Some(selection) = &self.ai.selection {
            attach = attach.push(
                text(format!(
                    "選択範囲 {}〜{} 行目",
                    selection.start_line, selection.end_line
                ))
                .size(11),
            );
            attach = attach.push(small_button("外す", AiMessage::ClearSelection));
        }
        bottom = bottom.push(attach);
        let ctrl_enter = self.settings.ai_send_ctrl_enter;
        let input = text_editor(&self.ai.input)
            .id(INPUT_ID)
            .placeholder(if ctrl_enter {
                "Ctrl+Enter で送る"
            } else {
                "Enter で送る・Shift+Enter で改行"
            })
            .height(Length::Fixed(90.0))
            .size(13)
            .on_action(|action| Message::Ai(AiMessage::Input(action)))
            .key_binding(move |press| {
                use iced::keyboard::key::Named;
                use iced::keyboard::Key;
                if press.key == Key::Named(Named::Enter)
                    && matches!(press.status, text_editor::Status::Focused { .. })
                {
                    let send = if ctrl_enter {
                        press.modifiers.command()
                    } else {
                        !press.modifiers.shift() && !press.modifiers.command()
                    };
                    if send {
                        return Some(text_editor::Binding::Custom(Message::Ai(AiMessage::Send)));
                    }
                }
                text_editor::Binding::from_key_press(press)
            });
        bottom = bottom.push(input);
        let mut actions = row![].spacing(6).align_y(iced::Alignment::Center);
        if let Some((crashed, _)) = &self.ai.crashed {
            if *crashed == kind {
                actions = actions.push(small_button("起こし直す", AiMessage::Restart));
            }
        }
        actions = actions.push(Space::new().width(Length::Fill));
        if self.ai.busy {
            actions = actions.push(text("答えています…").size(11));
            actions = actions.push(small_button("止める", AiMessage::Stop));
        } else {
            actions = actions.push(
                button(text("送る").size(12))
                    .padding([3, 14])
                    .style(fluent::accent)
                    .on_press_maybe(
                        (self.ai.auth != Auth::NotFound).then_some(Message::Ai(AiMessage::Send)),
                    ),
            );
        }
        bottom = bottom.push(actions);
        column![self.ai_status_line(kind), log, bottom]
            .spacing(8)
            .height(Length::Fill)
            .into()
    }
}

impl App {
    /// 設定画面の「AI パネル」（R-08）
    pub(super) fn ai_page(&self) -> Element<'_, Message> {
        use super::settings_view::{heading, line, note, toggle, with_reset, SettingChange};
        let s = &self.settings;
        let d = crate::io::settings::Settings::default();
        let kind = self.ai_kind();
        let mode = self.ai_mode();
        let mut page = column![
            heading("AI パネル"),
            with_reset(
                toggle(
                    "AI パネルを使う（入れると、外部への送信について確認します）",
                    s.ai_panel_enabled,
                    SettingChange::AiEnabled
                ),
                s.ai_panel_enabled.then_some(SettingChange::AiEnabled(false)),
            ),
            note("あなたのコンピューターに入っている AI エージェントの CLI を、窓の右端のパネルから使います。表示メニューの「AI パネル」（Ctrl+Shift+A）で出します。モバイル版にはありません。"),
            with_reset(
                line(
                    "使う CLI",
                    fluent::pick_list(AgentKind::ALL.to_vec(), Some(kind), |kind| {
                        Message::Setting(SettingChange::AiAgent(kind))
                    })
                    .text_size(12),
                ),
                (s.ai_agent != d.ai_agent).then(|| SettingChange::AiAgent(AgentKind::default())),
            ),
            with_reset(
                line(
                    "実行ファイルの場所（空なら PATH から探す）",
                    fluent::field(kind.program(), &s.ai_agent_path)
                        .on_input(|v| Message::Setting(SettingChange::AiAgentPath(v)))
                        .size(12)
                        .width(Length::Fixed(280.0)),
                ),
                (!s.ai_agent_path.is_empty()).then(|| SettingChange::AiAgentPath(String::new())),
            ),
            with_reset(
                line(
                    "道具を使う前の確認",
                    fluent::pick_list(PermissionMode::ALL.to_vec(), Some(mode), |mode| {
                        Message::Setting(SettingChange::AiPermissionMode(mode))
                    })
                    .text_size(12),
                ),
                (mode != PermissionMode::default())
                    .then(|| SettingChange::AiPermissionMode(PermissionMode::default())),
            ),
            note("確認なしで何でも動かすモードは選べません。変えたものは、次の会話から効きます。"),
            with_reset(
                line(
                    "作業フォルダ（空なら文書のフォルダ）",
                    fluent::field("", &s.ai_working_dir)
                        .on_input(|v| Message::Setting(SettingChange::AiWorkingDir(v)))
                        .size(12)
                        .width(Length::Fixed(280.0)),
                ),
                (!s.ai_working_dir.is_empty()).then(|| SettingChange::AiWorkingDir(String::new())),
            ),
            with_reset(
                toggle(
                    "Ctrl+Enter で送る（切ると Enter で送り、Shift+Enter で改行）",
                    s.ai_send_ctrl_enter,
                    SettingChange::AiSendCtrlEnter
                ),
                (s.ai_send_ctrl_enter != d.ai_send_ctrl_enter)
                    .then_some(SettingChange::AiSendCtrlEnter(d.ai_send_ctrl_enter)),
            ),
            heading("外部への送信の同意"),
        ]
        .spacing(8);
        if s.ai_consent_at.is_empty() {
            page = page.push(note("まだ同意していません。"));
        } else {
            page = page.push(
                row![
                    text(format!("{} に同意しました", s.ai_consent_at)).size(12),
                    button(text("同意を取り消す").size(11))
                        .padding([2, 10])
                        .style(fluent::standard)
                        .on_press(Message::Setting(SettingChange::AiRevokeConsent)),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
            );
        }
        page = page.push(text(format!("入力と添えたもの（文書の場所・選択範囲）、CLI の道具が読んだファイルの中身は、CLI を通じてその提供元へ送られます。ログインは CLI がブラウザで行い、{} はパスワードやトークンを受け取りません。", mdview_core::APP_NAME)).size(11));
        page.into()
    }
}

fn small_button(label: &str, message: AiMessage) -> Element<'_, Message> {
    button(text(label).size(11))
        .padding([2, 8])
        .style(fluent::standard)
        .on_press(Message::Ai(message))
        .into()
}

/// 答えを、地の文とコードブロックに分ける（コードブロックには「写す」「文書へ入れる」を付ける）
pub fn split_code_blocks(text: &str) -> Vec<(bool, String)> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut fence: Option<String> = None;
    for line in text.split('\n') {
        let trimmed = line.trim_start();
        match &fence {
            None if trimmed.starts_with("```") || trimmed.starts_with("~~~") => {
                let marker: String = trimmed
                    .chars()
                    .take_while(|c| *c == '`' || *c == '~')
                    .collect();
                if !current.trim().is_empty() {
                    parts.push((false, current.trim_end().to_owned()));
                }
                current.clear();
                fence = Some(marker);
            }
            Some(marker)
                if trimmed.starts_with(marker.as_str()) && trimmed.trim() == marker.as_str() =>
            {
                parts.push((true, current.trim_end_matches('\n').to_owned()));
                current.clear();
                fence = None;
            }
            _ => {
                current.push_str(line);
                current.push('\n');
            }
        }
    }
    if !current.trim().is_empty() {
        // 閉じていないコードブロック（届いている途中）もコードとして出す
        parts.push((fence.is_some(), current.trim_end().to_owned()));
    }
    parts
}

fn entry_view(entry: &Entry) -> Element<'_, Message> {
    match entry {
        Entry::User(input) => container(text(input.clone()).size(13))
            .padding(8)
            .width(Length::Fill)
            .style(fluent::card)
            .into(),
        Entry::Assistant {
            text: answer,
            streaming,
        } => {
            let mut parts = column![].spacing(6);
            for (code, part) in split_code_blocks(answer) {
                if code {
                    parts = parts.push(
                        container(
                            column![
                                text(part.clone())
                                    .size(12)
                                    .font(crate::render::fonts::mono()),
                                row![
                                    small_button("写す", AiMessage::Copy(part.clone())),
                                    small_button("文書へ入れる", AiMessage::Insert(part)),
                                ]
                                .spacing(6),
                            ]
                            .spacing(4),
                        )
                        .padding(6)
                        .width(Length::Fill)
                        .style(container::rounded_box),
                    );
                } else {
                    parts = parts.push(text(part).size(13));
                }
            }
            if !*streaming && !answer.is_empty() {
                parts = parts.push(small_button("答えを写す", AiMessage::Copy(answer.clone())));
            }
            parts.into()
        }
        Entry::Tool {
            name,
            summary,
            state,
            ..
        } => {
            let mark = match state {
                ToolState::Running => "…",
                ToolState::Done => "✓",
                ToolState::Failed => "✗",
            };
            text(if summary.is_empty() {
                format!("{mark} {name}")
            } else {
                format!("{mark} {name}: {summary}")
            })
            .size(11)
            .into()
        }
        Entry::Notice(note) => text(note.clone()).size(11).into(),
        Entry::Error(error) => container(text(error.clone()).size(12))
            .padding(6)
            .width(Length::Fill)
            .style(container::danger)
            .into(),
    }
}

/// 会話の一覧の置き場（設定フォルダの中）
fn history_path() -> Option<PathBuf> {
    crate::io::settings::settings_path()?
        .parent()
        .map(|dir| dir.join("ai-sessions.json"))
}

fn load_history() -> Vec<HistoryItem> {
    history_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// 一覧の先頭に入れて書く（同じ番号は 1 件にする）
fn remember(history: &mut Vec<HistoryItem>, kind: AgentKind, id: &str, title: &str) {
    history.retain(|item| item.id != id);
    history.insert(
        0,
        HistoryItem {
            id: id.to_owned(),
            agent: kind.key().to_owned(),
            title: title.to_owned(),
            at: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        },
    );
    history.truncate(HISTORY_MAX);
    if cfg!(test) {
        return;
    }
    if let (Some(path), Ok(text)) = (history_path(), serde_json::to_string_pretty(history)) {
        let _ = std::fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_blocks_are_split_out() {
        let parts = split_code_blocks("前\n```rust\nfn a() {}\n```\n後");
        assert_eq!(
            parts,
            [
                (false, "前".to_owned()),
                (true, "fn a() {}".to_owned()),
                (false, "後".to_owned())
            ]
        );
        // 届いている途中の、閉じていないブロック
        let parts = split_code_blocks("```\nabc");
        assert_eq!(parts, [(true, "abc".to_owned())]);
        // 長いフェンスの中の短いフェンスでは閉じない
        let parts = split_code_blocks("````md\n```\nx\n```\n````");
        assert_eq!(parts, [(true, "```\nx\n```".to_owned())]);
    }

    #[test]
    fn deltas_join_and_full_text_replaces() {
        let mut panel = AiPanel::default();
        panel.apply(AgentEvent::TextDelta("こん".into()));
        panel.apply(AgentEvent::TextDelta("にちは".into()));
        assert_eq!(
            panel.entries,
            [Entry::Assistant {
                text: "こんにちは".into(),
                streaming: true
            }]
        );
        panel.apply(AgentEvent::Text("こんにちは。".into()));
        panel.apply(AgentEvent::ToolUse {
            id: "t".into(),
            name: "Read".into(),
            summary: "a.md".into(),
        });
        panel.apply(AgentEvent::ToolResult {
            id: "t".into(),
            is_error: false,
        });
        panel.apply(AgentEvent::TextDelta("次".into()));
        assert_eq!(panel.entries.len(), 3);
        assert!(matches!(
            panel.entries[1],
            Entry::Tool {
                state: ToolState::Done,
                ..
            }
        ));
        panel.busy = true;
        panel.apply(AgentEvent::TurnEnd {
            is_error: false,
            detail: None,
            cost_usd: None,
        });
        assert!(!panel.busy);
        assert!(matches!(
            panel.entries[2],
            Entry::Assistant {
                streaming: false,
                ..
            }
        ));
    }

    #[test]
    fn history_keeps_one_per_session() {
        let mut history = Vec::new();
        remember(&mut history, AgentKind::ClaudeCode, "a", "一");
        remember(&mut history, AgentKind::ClaudeCode, "b", "二");
        remember(&mut history, AgentKind::ClaudeCode, "a", "一");
        assert_eq!(
            history.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
    }

    /// 止めた答えは誤りとして出さない（Claude Code は `error_during_execution` で終える）
    #[test]
    fn stopped_turn_is_not_an_error() {
        let mut panel = AiPanel {
            busy: true,
            stopping: true,
            ..AiPanel::default()
        };
        panel.apply(AgentEvent::TurnEnd {
            is_error: true,
            detail: Some("error_during_execution".into()),
            cost_usd: None,
        });
        assert!(!panel.entries.iter().any(|e| matches!(e, Entry::Error(_))));
        assert!(!panel.stopping);
    }

    #[test]
    fn auth_error_marks_logged_out() {
        let mut panel = AiPanel::default();
        panel.apply(AgentEvent::AuthRequired("Not logged in".into()));
        assert_eq!(panel.auth, Auth::Out);
    }
}
