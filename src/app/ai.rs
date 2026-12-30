//! AI パネル（v4.0.0 R-01〜R-10・v4.1.0 R-11〜R-15）。窓の右端で、利用者が入れた AI エージェントの CLI と話す。
//!
//! - CLI とのやりとりの解釈は `crate::ai`。ここは状態と操作を受け持つ（見た目は `ai_view.rs`）
//! - **使うには外部通信への同意が要る**（v4.0.0 R-09。既定は切る）。v4.1.0 から同意は質問先ごと（R-13）
//! - 質問先は入力ごとに切り替えられる（v4.1.0 R-14）。質問先ごとに会話（子プロセス）を保ち、
//!   切り替えたときは、その質問先がまだ見ていない直近のやりとりを添える（設定で切れる）
//! - 文書の読み書きは、CLI に渡す MCP サーバー（`mdview --mcp`）を通す（R-06）。どの窓かは、入力に添える窓の番号で示す
//! - **mdview は資格情報を受け取らない・保存しない・表示しない**。ログインは CLI 自身の流れ（ブラウザで OAuth）に任せる（R-03）

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use iced::widget::text_editor;
use iced::Task;

use super::{notice, App};
use crate::ai::acp::{self, AcpClient};
use crate::ai::claude::{self, LoginKind};
use crate::ai::custom::{self, CustomAgent};
use crate::ai::process::{self, Output, Running};
use crate::ai::{
    AgentEvent, AgentKind, AuthMethod, ModelChoices, PermissionMode, PermissionRequest, Turn, Wire,
};
use crate::io::settings::{ai_map_get, ai_map_set};
use crate::render::Message;

/// 会話の欄のスクロールの名前（新しい行が来たら末尾へ送る）
pub(super) const LOG_ID: &str = "ai-panel-log";
/// 入力欄の名前（パネルを開いたら焦点を移す）
pub(super) const INPUT_ID: &str = "ai-panel-input";
/// パネルを出しても本文に残す幅（これより狭くなるならパネルを畳む。R-01）
const MAIN_MIN_WIDTH: f32 = 480.0;
/// 会話の欄に残す項目の数（古いものから捨てる）
const ENTRIES_MAX: usize = 400;
/// 会話の一覧に残す数
const HISTORY_MAX: usize = 20;
/// 覚えておく往復の数（直近のやりとりを添えるのに使う。添えるのは [`crate::ai::SHARE_TURNS`] まで）
const TURNS_MAX: usize = 50;

/// AI パネルへのメッセージ
#[derive(Debug, Clone)]
pub enum AiMessage {
    /// パネルを出す・隠す
    Toggle,
    /// いまの質問先の外部通信に同意する（R-09・v4.1.0 R-13）
    Consent,
    Input(text_editor::Action),
    Send,
    /// いまの答えを止める
    Stop,
    /// 子プロセスを全部終えて、新しい会話にする
    NewChat,
    /// 会話の子プロセスから（番号は子プロセスごと。古いもの・知らないものは捨てる）
    Output(u64, Output),
    /// ログインの子プロセスから
    LoginOutput(u64, Output),
    /// ログインの状態と CLI の版
    Probed(Probe),
    /// 質問先を選ぶ（v4.1.0 R-14）
    Target(AgentKind),
    /// いまの質問先のモデルを選ぶ（v4.1.0 R-15。空なら既定）
    Model(String),
    /// 質問先の状態を出す・隠す（v4.1.0 R-13）
    ToggleStatus,
    Login(AgentKind),
    CancelLogin,
    Logout(AgentKind),
    /// ログアウトが終わった（誤りがあればその説明）
    LoggedOut(AgentKind, Option<String>),
    LoginKind(LoginKind),
    /// ACP の認証の方法を選んだ（v4.1.0 R-13）
    Authenticate(String),
    /// 許可の確認への答え（選択肢の値）
    Permission(String),
    /// 答えの一部をコピーする・文書へ入れる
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
                | AiMessage::LoggedOut(..)
        )
    }
}

/// 設定画面の AI パネルの項目の変更（v4.1.0。`SettingChange::Ai`）
#[derive(Debug, Clone)]
pub enum AiSetting {
    /// 質問先を使うか（R-13）
    Use(AgentKind, bool),
    /// 質問先の実行ファイルの場所
    Path(AgentKind, String),
    /// 質問先のモデル（R-15。Claude Code の正式名もここで入れる）
    Model(AgentKind, String),
    ShareRecent(bool),
    CopilotOffline(bool),
    /// 1 つの質問先の同意を取り消す
    RevokeConsent(AgentKind),
    /// 登録した CLI（R-11）
    CustomAdd,
    CustomRemove(u8),
    CustomName(u8, String),
    CustomProgram(u8, String),
    CustomArgs(u8, String),
    /// 試験の口から、設定ファイルの値のまま入れる
    Agents(String),
    Paths(String),
    Models(String),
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

/// 質問先ごとの調べた結果
#[derive(Debug, Clone, Default)]
pub struct AgentState {
    pub program: Option<PathBuf>,
    pub version: Option<String>,
    pub auth: Auth,
    /// 調べ終えたか（設定が変わったら調べ直す）
    pub probed: bool,
}

/// 会話の欄の 1 項目
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    User(String),
    /// 答えの見出し（質問先とモデル。v4.1.0 R-14）
    Speaker(String),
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

/// 会話の一覧の 1 件（設定フォルダの `ai-sessions.json`。本文は残さない）。
///
/// v4.1.0 から 1 つの会話に複数の質問先のセッションを持つ（`sessions`）。v4.0.0 の形（`id` と `agent` だけ）も読める
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HistoryItem {
    /// 会話の番号（最初に始まったセッションの番号）
    pub id: String,
    /// 最初に答えた質問先
    pub agent: String,
    pub title: String,
    pub at: String,
    /// 質問先の鍵 → セッションの番号
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sessions: BTreeMap<String, String>,
}

impl HistoryItem {
    /// 質問先ごとのセッション（v4.0.0 の形なら `agent` と `id`）
    pub fn session_map(&self) -> BTreeMap<String, String> {
        if self.sessions.is_empty() {
            [(self.agent.clone(), self.id.clone())]
                .into_iter()
                .collect()
        } else {
            self.sessions.clone()
        }
    }
}

pub(super) enum Protocol {
    Claude,
    Acp(Box<AcpClient>),
}

/// 動いている会話（質問先ごとに 1 つ）
pub(super) struct Session {
    running: Running,
    pub(super) protocol: Protocol,
    /// 出力を見分ける番号
    generation: u64,
    session_id: Option<String>,
    /// `--mcp-config` に渡した一時ファイル（終えたら消す）
    mcp_file: Option<PathBuf>,
    /// 始まりの知らせを受けたか
    started: bool,
    /// Claude Code に `--model` で渡したモデル（v4.1.0 R-15。変えたら起こし直す）
    model_arg: Option<String>,
    /// CLI が知らせてきたモデル
    pub(super) model: Option<String>,
    /// 設定のモデルを、始まった後に当てたか（ACP。1 回だけ）
    model_applied: bool,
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
            .field("generation", &self.generation)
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
    /// 選んでいる質問先（無ければ設定の既定の質問先）
    pub target: Option<AgentKind>,
    /// 質問先ごとの調べた結果
    pub agents: BTreeMap<AgentKind, AgentState>,
    pub(super) sessions: BTreeMap<AgentKind, Session>,
    /// 答えている質問先
    answering: Option<AgentKind>,
    /// 答えている質問先の表示名（見出しに使う）と、答えの見出しをまだ出していないか
    answer_label: String,
    speaker_pending: bool,
    generation: u64,
    login: Option<(AgentKind, Running)>,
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
    /// いまの会話の番号（一覧の 1 件）と題
    conversation: Option<String>,
    title: Option<String>,
    /// 一覧から再開するセッション（質問先へ初めて送るときに `--resume` で起こす）
    resume: BTreeMap<AgentKind, String>,
    /// 落ちた会話（起こし直すときに再開する）
    pub(super) crashed: Option<(AgentKind, Option<String>)>,
    interrupt_seq: u64,
    /// 「止める」を押した（止めた答えは CLI が誤りとして終えるため、誤りとして出さない）
    stopping: bool,
    /// 会話の往復（v4.1.0 R-14）と、質問先ごとの見た往復の数
    turns: Vec<Turn>,
    seen: BTreeMap<AgentKind, usize>,
    /// いま答えている往復の入力
    asking: Option<String>,
    /// 質問先ごとの選べるモデル（会話から分かったもの。会話を終えても覚えておく。v4.1.0 R-15）
    pub models: BTreeMap<AgentKind, ModelChoices>,
    /// ACP の認証の方法の選択肢（v4.1.0 R-13）
    pub auth_methods: Option<(AgentKind, Vec<AuthMethod>)>,
    /// 質問先の状態を出しているか
    pub status_open: bool,
    /// 登録した CLI（v4.1.0 R-11）
    pub custom: Vec<CustomAgent>,
}

impl AiPanel {
    pub fn new() -> Self {
        Self {
            attach_document: true,
            history: load_history(),
            custom: custom::load(),
            ..Self::default()
        }
    }

    /// 子プロセスを全部止める（窓を閉じるとき・アプリを終えるとき。R-10）
    pub fn shutdown(&mut self) {
        self.stopping = false;
        self.sessions.clear();
        self.login = None;
        self.pending.clear();
        self.busy = false;
        self.answering = None;
        self.auth_methods = None;
    }

    /// 1 つの質問先の子プロセスを止める
    fn stop_session(&mut self, kind: AgentKind) {
        if self.sessions.remove(&kind).is_some() && self.answering == Some(kind) {
            self.busy = false;
            self.answering = None;
            self.pending.clear();
        }
    }

    pub fn state(&self, kind: AgentKind) -> AgentState {
        self.agents.get(&kind).cloned().unwrap_or_default()
    }

    fn state_mut(&mut self, kind: AgentKind) -> &mut AgentState {
        self.agents.entry(kind).or_default()
    }

    pub(super) fn session(&self, kind: AgentKind) -> Option<&Session> {
        self.sessions.get(&kind)
    }

    fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
        if self.entries.len() > ENTRIES_MAX {
            let extra = self.entries.len() - ENTRIES_MAX;
            self.entries.drain(..extra);
        }
    }

    /// 答えの見出し（質問先とモデル）を、答えの最初の中身の前に 1 回だけ出す
    fn speaker(&mut self) {
        if !std::mem::take(&mut self.speaker_pending) {
            return;
        }
        let Some(kind) = self.answering else {
            return;
        };
        let model = self
            .sessions
            .get(&kind)
            .and_then(|s| s.model.clone().or_else(|| s.model_arg.clone()))
            .or_else(|| self.models.get(&kind).map(|m| m.current_name().to_owned()))
            .filter(|m| !m.is_empty());
        let label = match model {
            Some(model) => format!("{} · {model}", self.answer_label),
            None => self.answer_label.clone(),
        };
        self.push(Entry::Speaker(label));
    }

    /// CLI から届いたものを欄へ当てる。CLI へ返す行を返す
    fn apply(&mut self, kind: AgentKind, event: AgentEvent) -> Vec<String> {
        match event {
            AgentEvent::SessionStarted { session_id, model } => {
                // Claude Code は答えのたびに知らせてくる。同じ会話なら、モデルだけ覚え直す
                let Some(session) = self.sessions.get_mut(&kind) else {
                    return Vec::new();
                };
                if model.is_some() {
                    session.model = model;
                }
                let same =
                    session.session_id.as_deref() == Some(session_id.as_str()) && session.started;
                if same {
                    return Vec::new();
                }
                session.started = true;
                session.session_id = Some(session_id.clone());
                let conversation = self
                    .conversation
                    .get_or_insert_with(|| session_id.clone())
                    .clone();
                if let Some(title) = self.title.clone() {
                    remember(&mut self.history, &conversation, kind, &session_id, &title);
                }
            }
            // 設定のモデルを当てるのは `App::ai_output`
            AgentEvent::Models(models) => {
                self.models.insert(kind, models);
            }
            AgentEvent::AuthMethods(methods) => {
                self.auth_methods = Some((kind, methods));
                self.push(Entry::Notice(
                    "ログインの方法を選んでください（入力欄の上に表示しています）".into(),
                ));
            }
            AgentEvent::Authenticated => {
                self.auth_methods = None;
                self.state_mut(kind).auth = Auth::In("ACP".into());
                self.push(Entry::Notice("ログインしました".into()));
            }
            AgentEvent::TextDelta(delta) => {
                self.speaker();
                match self.entries.last_mut() {
                    Some(Entry::Assistant {
                        text,
                        streaming: true,
                    }) => text.push_str(&delta),
                    _ => self.push(Entry::Assistant {
                        text: delta,
                        streaming: true,
                    }),
                }
            }
            AgentEvent::Text(full) => {
                self.speaker();
                match self.entries.last_mut() {
                    Some(Entry::Assistant { text, streaming }) if *streaming => {
                        *text = full;
                        *streaming = false;
                    }
                    _ => self.push(Entry::Assistant {
                        text: full,
                        streaming: false,
                    }),
                }
            }
            AgentEvent::Thought(_) => {}
            AgentEvent::ToolUse { id, name, summary } => {
                self.speaker();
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
                self.speaker();
                // 「この会話の間は許可」にした道具は、聞かずに許す（Claude Code）
                if kind.wire() == Wire::Claude && self.allowed_tools.contains(&request.tool) {
                    return vec![claude::encode_permission(&request, true)];
                }
                self.pending.push_back(request);
            }
            AgentEvent::TurnEnd {
                is_error,
                detail,
                cost_usd,
            } => {
                if self.answering != Some(kind) {
                    return Vec::new();
                }
                self.finish_streaming();
                self.busy = false;
                self.answering = None;
                self.speaker_pending = false;
                self.record_turn(kind);
                if std::mem::take(&mut self.stopping) {
                    // 止めた答え。**止まってから知らせる**（押した時に出すと、止まるまでに届いた字が別の吹き出しに分かれる）
                    self.push(Entry::Notice("停止しました".into()));
                } else if is_error {
                    self.push(Entry::Error(
                        detail.unwrap_or_else(|| "エラーで終了しました".into()),
                    ));
                } else if let Some(detail) = detail {
                    self.push(Entry::Notice(format!("終了した理由: {detail}")));
                }
                if let Some(cost) = cost_usd {
                    self.push(Entry::Notice(format!("この会話の費用の目安: ${cost:.4}")));
                }
            }
            AgentEvent::AuthRequired(_) => {
                self.state_mut(kind).auth = Auth::Out;
                let message = if kind.has_login_command() {
                    "ログインが必要です。上の [ログイン] を押すと、ブラウザーでログインできます"
                } else {
                    "ログインが必要です"
                };
                self.push(Entry::Error(message.into()));
            }
            AgentEvent::Error(message) => self.push(Entry::Error(message)),
        }
        Vec::new()
    }

    /// 答え終わった往復を覚える（直近のやりとりを添えるため。v4.1.0 R-14）
    fn record_turn(&mut self, kind: AgentKind) {
        let Some(user) = self.asking.take() else {
            return;
        };
        let start = self
            .entries
            .iter()
            .rposition(|e| matches!(e, Entry::User(_)))
            .map_or(0, |i| i + 1);
        let answer = self.entries[start..]
            .iter()
            .filter_map(|e| match e {
                Entry::Assistant { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        // 答えが無い往復（会話を始められなかったなど）は、ほかの質問先へ添えない
        if answer.trim().is_empty() {
            return;
        }
        self.turns.push(Turn {
            by: self.answer_label.clone(),
            user,
            answer,
        });
        if self.turns.len() > TURNS_MAX {
            let extra = self.turns.len() - TURNS_MAX;
            self.turns.drain(..extra);
            for seen in self.seen.values_mut() {
                *seen = seen.saturating_sub(extra);
            }
        }
        self.seen.insert(kind, self.turns.len());
    }

    /// `kind` がまだ見ていない往復の前書き（添えなくても、見たことにする）
    fn unseen_exchanges(&mut self, kind: AgentKind, share: bool) -> Option<(String, usize)> {
        let from = self
            .seen
            .get(&kind)
            .copied()
            .unwrap_or(0)
            .min(self.turns.len());
        self.seen.insert(kind, self.turns.len());
        if !share {
            return None;
        }
        crate::ai::recent_exchanges(
            &self.turns[from..],
            crate::ai::SHARE_TURNS,
            crate::ai::SHARE_CHARS,
        )
    }

    fn finish_streaming(&mut self) {
        if let Some(Entry::Assistant { streaming, .. }) = self.entries.last_mut() {
            *streaming = false;
        }
    }

    /// CLI へ行を送る（送れなければ欄に誤りを出す）
    fn send_lines(&mut self, kind: AgentKind, lines: Vec<String>) {
        let Some(session) = self.sessions.get_mut(&kind) else {
            return;
        };
        for line in lines {
            if let Err(error) = session.running.send(&line) {
                self.entries
                    .push(Entry::Error(format!("CLI に送信できませんでした: {error}")));
                break;
            }
        }
    }
}

/// 質問先の選択肢（`pick_list` に出す）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChoice {
    pub kind: AgentKind,
    pub label: String,
}

impl std::fmt::Display for AgentChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// モデルの選択肢（値と表示名。値が空なら既定）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub value: String,
    pub label: String,
}

impl std::fmt::Display for ModelChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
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
            && self.folder_search.is_none()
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
                Entry::Speaker(t) => json!({"kind": "speaker", "text": t}),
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
        let target = self.ai_target();
        let state = self.ai.state(target);
        let agents: Vec<_> = self
            .ai_enabled_agents()
            .into_iter()
            .map(|kind| {
                let state = self.ai.state(kind);
                json!({
                    "key": kind.key(),
                    "label": self.ai_choice_label(kind),
                    "consented": self.ai_consented(kind),
                    "auth": format!("{:?}", state.auth),
                    "version": state.version,
                    "running": self.ai.sessions.contains_key(&kind),
                })
            })
            .collect();
        let models = self.ai_model_choices(target);
        json!({
            "visible": self.settings.ai_panel_visible,
            "shown": self.ai_panel_shown(),
            "enabled": self.settings.ai_panel_enabled,
            "busy": self.ai.busy,
            "target": target.key(),
            "consented": self.ai_consented(target),
            "auth": format!("{:?}", state.auth),
            "version": state.version,
            "running": self.ai.sessions.contains_key(&target),
            "agents": agents,
            "model": self.ai_model_selected(target).map(|m| m.value),
            "models": models.iter().map(|m| m.value.clone()).collect::<Vec<_>>(),
            "status_open": self.ai.status_open,
            "turns": self.ai.turns.len(),
            "entries": entries,
            "pending": pending,
        })
    }

    /// 試験の口の `ai` の頼み（`send`・`answer`・`stop`・`new`・`probe`・`ask_selection`・`target`・`model`・`status`）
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
                let kind = self.ai_target();
                self.ai.agents.remove(&kind);
                self.ai_probe(kind)
            }
            "ask_selection" => self.ai_message(AiMessage::AskSelection),
            "target" => {
                let key = value.ok_or("value がありません")?;
                let kind = AgentKind::from_key(key)
                    .filter(|kind| self.ai_enabled_agents().contains(kind))
                    .ok_or_else(|| format!("使う質問先にありません: {key}"))?;
                self.ai_message(AiMessage::Target(kind))
            }
            "model" => self.ai_message(AiMessage::Model(value.unwrap_or_default().to_owned())),
            "status" => self.ai_message(AiMessage::ToggleStatus),
            other => return Err(format!("知らない操作です: {other}")),
        })
    }

    /// 使う質問先（設定の並び。登録していない CLI は除く）。空にはならない（既定の質問先を入れる）
    pub(super) fn ai_enabled_agents(&self) -> Vec<AgentKind> {
        let mut out: Vec<AgentKind> = self
            .settings
            .ai_agents
            .split(',')
            .filter_map(AgentKind::from_key)
            .filter(|kind| self.ai_known(*kind))
            .collect();
        let default = self.ai_default_agent();
        if !out.contains(&default) {
            out.insert(0, default);
        }
        out.sort();
        out.dedup();
        out
    }

    /// 登録してある質問先か（登録した CLI は `ai-agents.json` にあるものだけ）
    fn ai_known(&self, kind: AgentKind) -> bool {
        match kind {
            AgentKind::Custom(slot) => self.ai.custom.iter().any(|a| a.slot == slot),
            _ => true,
        }
    }

    pub(super) fn ai_default_agent(&self) -> AgentKind {
        AgentKind::from_key(&self.settings.ai_agent)
            .filter(|kind| self.ai_known(*kind))
            .unwrap_or_default()
    }

    /// いまの質問先
    pub(super) fn ai_target(&self) -> AgentKind {
        self.ai
            .target
            .filter(|kind| self.ai_enabled_agents().contains(kind))
            .unwrap_or_else(|| self.ai_default_agent())
    }

    fn ai_custom(&self, kind: AgentKind) -> Option<&CustomAgent> {
        match kind {
            AgentKind::Custom(slot) => self.ai.custom.iter().find(|a| a.slot == slot),
            _ => None,
        }
    }

    /// 画面に出す名前（登録した CLI は登録した名前）
    pub(super) fn ai_label(&self, kind: AgentKind) -> String {
        match self.ai_custom(kind) {
            Some(agent) => agent.label(),
            None => kind.label().to_owned(),
        }
    }

    /// 選択肢に出す名前（本物の CLI で確かめていなければ「（動作未確認）」。v4.1.0 R-11）
    pub(super) fn ai_choice_label(&self, kind: AgentKind) -> String {
        let label = self.ai_label(kind);
        if kind.verified() {
            label
        } else {
            format!("{label}（動作未確認）")
        }
    }

    pub(super) fn ai_choices(&self) -> Vec<AgentChoice> {
        self.ai_enabled_agents()
            .into_iter()
            .map(|kind| AgentChoice {
                kind,
                label: self.ai_choice_label(kind),
            })
            .collect()
    }

    /// 質問先の外部通信に同意しているか（v4.1.0 R-13）
    pub(super) fn ai_consented(&self, kind: AgentKind) -> bool {
        ai_map_get(&self.settings.ai_consents, kind.key()).is_some()
    }

    /// 質問先の実行ファイルの場所（設定。空なら `PATH` から探す）
    pub(super) fn ai_agent_path(&self, kind: AgentKind) -> &str {
        ai_map_get(&self.settings.ai_agent_paths, kind.key()).unwrap_or("")
    }

    /// 探す実行ファイルの名前（登録した CLI は登録した名前・場所）
    pub(super) fn ai_program_name(&self, kind: AgentKind) -> String {
        match self.ai_custom(kind) {
            Some(agent) => agent.program.trim().to_owned(),
            None => kind.program().to_owned(),
        }
    }

    /// 実行ファイルの場所を決める（設定の場所 → 登録した場所 → `PATH`）
    fn ai_resolve(&self, kind: AgentKind) -> Option<PathBuf> {
        let configured = self.ai_agent_path(kind);
        let program = self.ai_program_name(kind);
        if configured.is_empty() && (program.contains('/') || program.contains('\\')) {
            return process::resolve(&program, "");
        }
        if program.is_empty() && configured.is_empty() {
            return None;
        }
        process::resolve(configured, &program)
    }

    /// 設定のモデル（v4.1.0 R-15。無ければ既定）
    fn ai_model_setting(&self, kind: AgentKind) -> Option<String> {
        ai_map_get(&self.settings.ai_models, kind.key()).map(str::to_owned)
    }

    /// モデルを起動の引数で渡すか（v4.1.0 R-15）。Claude Code と、ACP でモデルの一覧が
    /// 分からない CLI のうち起動の引数を持つもの（Copilot CLI）。変えたら次の送信で起こし直す
    pub(super) fn ai_model_by_launch(&self, kind: AgentKind) -> bool {
        kind.wire() == Wire::Claude
            || (kind.model_flag().is_some()
                && self
                    .ai
                    .models
                    .get(&kind)
                    .is_none_or(|m| m.options.is_empty()))
    }

    /// モデルの選択肢（v4.1.0 R-15）。Claude Code は既定と別名と設定の正式名。
    /// 起動の引数で渡す ACP の CLI は既定と `auto` と設定の正式名。
    /// ほかの ACP は会話から分かったもの（まだ分からなければ空）
    pub(super) fn ai_model_choices(&self, kind: AgentKind) -> Vec<ModelChoice> {
        if kind.wire() == Wire::Acp && self.ai_model_by_launch(kind) {
            let mut out = vec![
                ModelChoice {
                    value: String::new(),
                    label: "既定のモデル".into(),
                },
                ModelChoice {
                    value: "auto".into(),
                    label: "auto".into(),
                },
            ];
            if let Some(model) = self.ai_model_setting(kind).filter(|m| m != "auto") {
                out.push(ModelChoice {
                    value: model.clone(),
                    label: model,
                });
            }
            return out;
        }
        if kind.wire() == Wire::Claude {
            let mut out = vec![ModelChoice {
                value: String::new(),
                label: "既定のモデル".into(),
            }];
            for alias in claude::MODEL_ALIASES {
                out.push(ModelChoice {
                    value: alias.into(),
                    label: alias.into(),
                });
            }
            if let Some(model) = self.ai_model_setting(kind) {
                if !claude::MODEL_ALIASES.contains(&model.as_str()) {
                    out.push(ModelChoice {
                        value: model.clone(),
                        label: model,
                    });
                }
            }
            return out;
        }
        self.ai
            .models
            .get(&kind)
            .map(|models| {
                models
                    .options
                    .iter()
                    .map(|(value, label)| ModelChoice {
                        value: value.clone(),
                        label: label.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// いま選ばれているモデル（Claude Code は設定。ACP は会話のいまのモデル）
    pub(super) fn ai_model_selected(&self, kind: AgentKind) -> Option<ModelChoice> {
        let choices = self.ai_model_choices(kind);
        let current = if self.ai_model_by_launch(kind) {
            self.ai_model_setting(kind).unwrap_or_default()
        } else {
            self.ai.models.get(&kind)?.current.clone()
        };
        choices.into_iter().find(|c| c.value == current)
    }

    /// 会話を始める前に表示する、設定のモデル（ACP。v4.1.0 R-15）
    pub(super) fn ai_model_remembered(&self, kind: AgentKind) -> Option<String> {
        self.ai_model_setting(kind)
    }

    pub(super) fn ai_mode(&self) -> PermissionMode {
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

    /// 設定画面の「AI パネルを使う」（R-08・R-09）。**どの質問先にも同意していなければ入れず、パネルで同意を聞く**
    pub(super) fn ai_set_enabled(&mut self, on: bool) {
        if !on {
            self.settings.ai_panel_enabled = false;
            self.ai.shutdown();
            return;
        }
        if self.settings.ai_consents.is_empty() {
            self.settings.ai_panel_visible = true;
            self.notice = Some(notice::Notice::plain(
                "AI パネルで、外部への送信について確認してから使えるようになります",
            ));
        } else {
            self.settings.ai_panel_enabled = true;
        }
    }

    /// 同意をすべて取り消す（R-09）。使うのも切る
    pub(super) fn ai_revoke_consent(&mut self) {
        self.settings.ai_consent_at.clear();
        self.settings.ai_consents.clear();
        self.settings.ai_panel_enabled = false;
        self.ai.shutdown();
    }

    /// 既定の質問先が変わった（v4.1.0。会話は止めない。選んでいる質問先を既定に戻す）
    pub(super) fn ai_agent_changed(&mut self) {
        let default = self.settings.ai_agent.clone();
        if !self.settings.ai_agents.split(',').any(|k| k == default) {
            self.settings.ai_agents =
                sorted_keys(&format!("{default},{}", self.settings.ai_agents));
        }
        if !self.ai.busy {
            self.ai.target = None;
        }
    }

    /// 質問先の場所・登録が変わった（その質問先の会話を終え、調べ直す）
    fn ai_agent_reset(&mut self, kind: AgentKind) {
        self.ai.stop_session(kind);
        self.ai.agents.remove(&kind);
        self.ai.models.remove(&kind);
        if kind.wire() == Wire::Claude {
            self.ai.allowed_tools.clear();
        }
    }

    /// 設定画面の AI パネルの項目（v4.1.0）
    pub(super) fn apply_ai_setting(&mut self, change: AiSetting) {
        match change {
            AiSetting::Use(kind, on) => {
                let mut keys: Vec<String> = self
                    .settings
                    .ai_agents
                    .split(',')
                    .filter(|k| !k.is_empty() && *k != kind.key())
                    .map(str::to_owned)
                    .collect();
                if on {
                    keys.push(kind.key().to_owned());
                } else {
                    // 既定の質問先は外せない
                    if kind == self.ai_default_agent() {
                        self.notice = Some(notice::Notice::plain(
                            "既定の質問先は外せません。先に既定の質問先を変更してください",
                        ));
                        return;
                    }
                    self.ai_agent_reset(kind);
                    if self.ai.target == Some(kind) {
                        self.ai.target = None;
                    }
                }
                self.settings.ai_agents = sorted_keys(&keys.join(","));
            }
            AiSetting::Path(kind, path) => {
                if ai_map_set(&mut self.settings.ai_agent_paths, kind.key(), path.trim()) {
                    self.ai_agent_reset(kind);
                }
            }
            AiSetting::Model(kind, model) => {
                let _ = ai_map_set(&mut self.settings.ai_models, kind.key(), model.trim());
            }
            AiSetting::ShareRecent(on) => self.settings.ai_share_recent = on,
            AiSetting::CopilotOffline(on) => {
                self.settings.ai_copilot_offline = on;
                // 次の会話から（起動のときの環境変数のため）
                self.ai_agent_reset(AgentKind::Copilot);
            }
            AiSetting::RevokeConsent(kind) => {
                let _ = ai_map_set(&mut self.settings.ai_consents, kind.key(), "");
                self.ai_agent_reset(kind);
                if self.settings.ai_consents.is_empty() {
                    self.ai_revoke_consent();
                }
            }
            AiSetting::CustomAdd => {
                let Some(slot) = custom::free_slot(&self.ai.custom) else {
                    self.notice = Some(notice::Notice::plain(format!(
                        "登録できる CLI は {} 件までです",
                        custom::MAX
                    )));
                    return;
                };
                self.ai.custom.push(CustomAgent {
                    slot,
                    ..CustomAgent::default()
                });
                self.ai.custom = custom::normalize(std::mem::take(&mut self.ai.custom));
                self.ai_save_custom();
            }
            AiSetting::CustomRemove(slot) => {
                let kind = AgentKind::Custom(slot);
                self.ai_agent_reset(kind);
                self.ai.custom.retain(|a| a.slot != slot);
                let keys: Vec<&str> = self
                    .settings
                    .ai_agents
                    .split(',')
                    .filter(|k| *k != kind.key())
                    .collect();
                self.settings.ai_agents = keys.join(",");
                if self.settings.ai_agent == kind.key() {
                    self.settings.ai_agent = AgentKind::default().key().to_owned();
                    self.ai_agent_changed();
                }
                for map in [
                    &mut self.settings.ai_agent_paths,
                    &mut self.settings.ai_models,
                    &mut self.settings.ai_consents,
                ] {
                    let _ = ai_map_set(map, kind.key(), "");
                }
                self.ai_save_custom();
            }
            AiSetting::CustomName(slot, value) => self.ai_edit_custom(slot, |a| a.name = value),
            AiSetting::CustomProgram(slot, value) => {
                self.ai_edit_custom(slot, |a| a.program = value);
                self.ai_agent_reset(AgentKind::Custom(slot));
            }
            AiSetting::CustomArgs(slot, value) => {
                self.ai_edit_custom(slot, |a| a.args = value);
                self.ai_agent_reset(AgentKind::Custom(slot));
            }
            AiSetting::Agents(value) => {
                self.settings.ai_agents = sorted_keys(&value);
                self.ai_agent_changed();
            }
            AiSetting::Paths(value) => {
                if !value.contains(['"', '\n', '\r']) {
                    self.settings.ai_agent_paths = value;
                    self.ai.agents.clear();
                }
            }
            AiSetting::Models(value) => {
                if !value.contains(['"', '\n', '\r']) {
                    self.settings.ai_models = value;
                }
            }
        }
    }

    fn ai_edit_custom(&mut self, slot: u8, edit: impl FnOnce(&mut CustomAgent)) {
        if let Some(agent) = self.ai.custom.iter_mut().find(|a| a.slot == slot) {
            edit(agent);
            self.ai_save_custom();
        }
    }

    fn ai_save_custom(&mut self) {
        if let Err(error) = custom::save(&self.ai.custom) {
            self.notice = Some(notice::Notice::plain(format!(
                "登録した CLI を保存できませんでした: {error}"
            )));
        }
    }

    pub(super) fn ai_message(&mut self, message: AiMessage) -> Task<Message> {
        match message {
            AiMessage::Toggle => {
                self.settings.ai_panel_visible = !self.settings.ai_panel_visible;
                self.touch_settings();
                if self.settings.ai_panel_visible {
                    if self.window_width - self.settings.ai_panel_width < MAIN_MIN_WIDTH {
                        self.notice = Some(notice::Notice::plain(
                            "ウィンドウが狭いため、AI パネルを折りたたんでいます（ウィンドウを広げると表示されます）",
                        ));
                    }
                    return Task::batch([self.ai_probe(self.ai_target()), self.ai_focus_input()]);
                }
            }
            AiMessage::Consent => {
                let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
                let kind = self.ai_target();
                let _ = ai_map_set(&mut self.settings.ai_consents, kind.key(), &now);
                if self.settings.ai_consent_at.is_empty() {
                    self.settings.ai_consent_at = now;
                }
                self.settings.ai_panel_enabled = true;
                self.touch_settings_now();
                return Task::batch([self.ai_probe(kind), self.ai_focus_input()]);
            }
            AiMessage::Input(action) => self.ai.input.perform(action),
            AiMessage::Send => return self.ai_send(),
            AiMessage::Stop => self.ai_stop(),
            AiMessage::NewChat => {
                self.ai.sessions.clear();
                self.ai.pending.clear();
                self.ai.allowed_tools.clear();
                self.ai.busy = false;
                self.ai.answering = None;
                self.ai.crashed = None;
                self.ai.entries.clear();
                self.ai.turns.clear();
                self.ai.seen.clear();
                self.ai.conversation = None;
                self.ai.title = None;
                self.ai.resume.clear();
                self.ai.auth_methods = None;
            }
            AiMessage::Output(generation, output) => {
                let kind = self
                    .ai
                    .sessions
                    .iter()
                    .find(|(_, s)| s.generation == generation)
                    .map(|(kind, _)| *kind);
                if let Some(kind) = kind {
                    return self.ai_output(kind, output);
                }
            }
            AiMessage::LoginOutput(generation, output) => {
                if generation == self.ai.login_generation {
                    return self.ai_login_output(output);
                }
            }
            AiMessage::Probed(probe) => {
                let state = self.ai.state_mut(probe.kind);
                state.program = probe.program;
                state.version = probe.version;
                state.probed = true;
                // ログインの途中なら、そのまま（終わってから調べ直す）
                if state.auth != Auth::LoggingIn {
                    state.auth = probe.auth;
                }
            }
            AiMessage::Target(kind) => {
                // 答えの途中は切り替えない（v4.1.0 R-14）
                if self.ai.busy || !self.ai_enabled_agents().contains(&kind) {
                    return Task::none();
                }
                self.ai.target = Some(kind);
                return Task::batch([self.ai_probe(kind), self.ai_focus_input()]);
            }
            AiMessage::Model(value) => return self.ai_select_model(&value),
            AiMessage::ToggleStatus => {
                self.ai.status_open = !self.ai.status_open;
                self.ai.history_open = false;
                if self.ai.status_open {
                    let kinds: Vec<_> = self
                        .ai_enabled_agents()
                        .into_iter()
                        .filter(|kind| self.ai_consented(*kind))
                        .collect();
                    let probes: Vec<_> =
                        kinds.into_iter().map(|kind| self.ai_probe(kind)).collect();
                    return Task::batch(probes);
                }
            }
            AiMessage::Login(kind) => return self.ai_login(kind),
            AiMessage::CancelLogin => {
                if let Some((kind, _)) = self.ai.login.take() {
                    self.ai.agents.remove(&kind);
                    return self.ai_probe(kind);
                }
            }
            AiMessage::Logout(kind) => return self.ai_logout(kind),
            AiMessage::LoggedOut(kind, error) => {
                if let Some(error) = error {
                    self.ai
                        .push(Entry::Error(format!("ログアウトできませんでした: {error}")));
                }
                self.ai.agents.remove(&kind);
                return self.ai_probe(kind);
            }
            AiMessage::LoginKind(kind) => self.ai.login_kind = kind,
            AiMessage::Authenticate(method) => {
                if let Some((kind, _)) = self.ai.auth_methods.take() {
                    let lines = match self.ai.sessions.get_mut(&kind).map(|s| &mut s.protocol) {
                        Some(Protocol::Acp(client)) => client.authenticate(&method),
                        _ => Vec::new(),
                    };
                    self.ai.state_mut(kind).auth = Auth::LoggingIn;
                    self.ai.push(Entry::Notice(
                        "ログインを開始しました。ブラウザーが開いたら、そちらで続けてください"
                            .into(),
                    ));
                    self.ai.send_lines(kind, lines);
                }
            }
            AiMessage::Permission(option) => self.ai_answer(&option),
            AiMessage::Copy(text) => return iced::clipboard::write(text),
            AiMessage::Insert(text) => self.ai_insert(&text),
            AiMessage::AttachDocument(on) => self.ai.attach_document = on,
            AiMessage::AskSelection => {
                self.ai.selection = self.ai_current_selection();
                if !self.settings.ai_panel_visible {
                    self.settings.ai_panel_visible = true;
                    self.touch_settings();
                    return Task::batch([self.ai_probe(self.ai_target()), self.ai_focus_input()]);
                }
                return self.ai_focus_input();
            }
            AiMessage::ClearSelection => self.ai.selection = None,
            AiMessage::OpenUrl(url) => {
                if let Err(error) = self.launch_external(url) {
                    self.notice = Some(notice::Notice::plain(format!("開けませんでした: {error}")));
                }
            }
            AiMessage::ToggleHistory => {
                self.ai.history_open = !self.ai.history_open;
                self.ai.status_open = false;
            }
            AiMessage::Resume(id) => return self.ai_resume(&id),
            AiMessage::Restart => {
                if let Some((kind, resume)) = self.ai.crashed.take() {
                    return self.ai_start(kind, resume);
                }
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

    /// 一覧の会話を再開する（v4.1.0 R-14）。再開できる質問先（Claude Code）は、初めて送るときに `--resume` で起こす
    fn ai_resume(&mut self, id: &str) -> Task<Message> {
        let Some(item) = self.ai.history.iter().find(|h| h.id == id).cloned() else {
            return Task::none();
        };
        let _ = self.ai_message(AiMessage::NewChat);
        self.ai.history_open = false;
        self.ai.conversation = Some(item.id.clone());
        self.ai.title = Some(item.title.clone());
        for (key, session) in item.session_map() {
            if let Some(kind) = AgentKind::from_key(&key) {
                if kind.wire() == Wire::Claude && self.ai_known(kind) {
                    self.ai.resume.insert(kind, session);
                }
            }
        }
        if self.ai.resume.is_empty() {
            self.ai.push(Entry::Notice(
                "この会話は再開できないため、新しい会話として始めます".into(),
            ));
            return Task::none();
        }
        // 最初に答えた質問先が再開できるなら、それを選ぶ
        if let Some(kind) = AgentKind::from_key(&item.agent) {
            if self.ai.resume.contains_key(&kind) && self.ai_enabled_agents().contains(&kind) {
                self.ai.target = Some(kind);
            }
        }
        let kind = self.ai_target();
        match self.ai.resume.remove(&kind) {
            Some(session) => self.ai_start(kind, Some(session)),
            None => Task::none(),
        }
    }

    /// CLI を探し、版とログインの状態を調べる（裏のスレッドで）
    pub(super) fn ai_probe(&mut self, kind: AgentKind) -> Task<Message> {
        if !self.settings.ai_panel_enabled || !self.ai_consented(kind) {
            return Task::none();
        }
        let state = self.ai.state(kind);
        if (state.probed && state.auth != Auth::Unknown) || state.auth == Auth::Checking {
            return Task::none();
        }
        if !self.ai_live_allowed() {
            // 試験の口では外のプログラムを起こさない
            return Task::none();
        }
        self.ai.state_mut(kind).auth = Auth::Checking;
        let program = self.ai_resolve(kind);
        let cwd = std::env::temp_dir();
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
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
                    (code == 0).then(|| crate::ai::version_number(out.lines().next().unwrap_or("")))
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
                // ACP の CLI には状態を調べる口が無い。会話を始めて分かる
                _ => Auth::Unknown,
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

    /// Copilot をローカルのモデルだけで動かすか（v4.1.0 R-12）
    pub(super) fn ai_offline(&self, kind: AgentKind) -> bool {
        kind == AgentKind::Copilot && self.settings.ai_copilot_offline
    }

    /// 会話の子プロセスを起こす
    fn ai_start(&mut self, kind: AgentKind, resume: Option<String>) -> Task<Message> {
        if !self.ai_live_allowed() {
            self.ai.push(Entry::Error(
                "テスト用の自動操作では CLI を起動しません".into(),
            ));
            return Task::none();
        }
        let label = self.ai_label(kind);
        let Some(program) = self
            .ai
            .state(kind)
            .program
            .or_else(|| self.ai_resolve(kind))
        else {
            self.ai.state_mut(kind).auth = Auth::NotFound;
            self.ai
                .push(Entry::Error(format!("{label} が見つかりません")));
            return Task::none();
        };
        let cwd = self.ai_working_dir();
        // mdview の MCP サーバー（R-06）。切っていれば渡さない
        let exe = std::env::current_exe().ok();
        let mcp = exe.filter(|_| self.settings.mcp_enabled);
        if mcp.is_none() {
            self.ai.push(Entry::Notice(
                "MCP サーバーがオフのため、AI は開いている文書を直接読み書きできません（設定の「MCP」）".into(),
            ));
        }
        let mcp_args = vec!["--mcp".to_owned()];
        let mut mcp_file = None;
        let generation = self.ai.generation + 1;
        let model_arg = if self.ai_model_by_launch(kind) && self.ai_custom(kind).is_none() {
            self.ai_model_setting(kind)
        } else {
            None
        };
        let (args, protocol) = match kind.wire() {
            Wire::Claude => {
                // JSON は一時ファイルで渡す（`.cmd` 経由だと引数の引用符が崩れるため）
                let config = mcp.as_ref().and_then(|exe| {
                    let file = std::env::temp_dir().join(format!(
                        "{}-ai-mcp-{}-{}.json",
                        mdview_core::APP_NAME,
                        std::process::id(),
                        generation
                    ));
                    std::fs::write(&file, claude::mcp_config(exe, &mcp_args)).ok()?;
                    mcp_file = Some(file.clone());
                    Some(file.display().to_string())
                });
                (
                    claude::session_args(
                        self.ai_mode(),
                        config.as_deref(),
                        resume.as_deref(),
                        model_arg.as_deref(),
                    ),
                    Protocol::Claude,
                )
            }
            Wire::Acp => {
                let servers = mcp
                    .iter()
                    .map(|exe| acp::McpServer {
                        name: mdview_core::APP_NAME.into(),
                        command: exe.display().to_string(),
                        args: mcp_args.clone(),
                    })
                    .collect();
                let mut args = match self.ai_custom(kind) {
                    Some(agent) => agent.arg_list(),
                    None => kind.acp_args(),
                };
                if let (Some(flag), Some(model)) = (kind.model_flag(), &model_arg) {
                    args.extend([flag.to_owned(), model.clone()]);
                }
                (args, Protocol::Acp(Box::new(AcpClient::new(&cwd, servers))))
            }
        };
        // ローカルのモデルだけを使う（v4.1.0 R-12）。**資格情報は渡さない**
        let env: &[(&str, &str)] = if self.ai_offline(kind) {
            &[("COPILOT_OFFLINE", "true")]
        } else {
            &[]
        };
        let (running, receiver) = match process::spawn_with_env(&program, &args, &cwd, env) {
            Ok(pair) => pair,
            Err(error) => {
                if let Some(file) = mcp_file {
                    let _ = std::fs::remove_file(file);
                }
                self.ai.push(Entry::Error(format!(
                    "{label} を起動できませんでした: {error}"
                )));
                return Task::none();
            }
        };
        self.ai.generation = generation;
        self.ai.sessions.insert(
            kind,
            Session {
                running,
                protocol,
                generation,
                session_id: resume.clone(),
                mcp_file,
                started: false,
                model_arg,
                model: None,
                model_applied: false,
            },
        );
        self.ai.crashed = None;
        if resume.is_some() {
            self.ai
                .push(Entry::Notice(format!("{label} の前の会話を再開しました")));
        }
        // ACP は最初に挨拶を送る
        let first = match self.ai.sessions.get_mut(&kind).map(|s| &mut s.protocol) {
            Some(Protocol::Acp(client)) => client.start(),
            _ => Vec::new(),
        };
        self.ai.send_lines(kind, first);
        Task::run(receiver, move |output| {
            Message::Ai(AiMessage::Output(generation, output))
        })
    }

    /// 入力に添える前書き（R-05）。どの窓か・文書・選択範囲
    fn ai_context(&self) -> String {
        let app = mdview_core::APP_NAME;
        let mut lines = vec![format!(
            "[{app}] Markdown エディタ {app} のウィンドウ（pid {}）から送信しています。開いている文書を読み取り・編集するときは、MCP サーバー {app} のツールに pid {} を渡してください。",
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
        let kind = self.ai_target();
        if !self.ai_consented(kind) {
            return Task::none();
        }
        let label = self.ai_label(kind);
        let mut task = Task::none();
        // モデルを変えていたら、`--model` を付けて起こし直す（v4.1.0 R-15）。
        // Claude Code は `--resume` で会話を続ける。ACP の CLI は新しいセッションで始め、
        // その質問先とのやりとりも直近のやりとりとして添える
        if self.ai_model_by_launch(kind) {
            let wanted = self.ai_model_setting(kind);
            let claude = kind.wire() == Wire::Claude;
            let restart = self
                .ai
                .sessions
                .get(&kind)
                .filter(|s| s.model_arg != wanted)
                .map(|s| if claude { s.session_id.clone() } else { None });
            if let Some(resume) = restart {
                self.ai.stop_session(kind);
                let model = wanted.as_deref().unwrap_or("既定のモデル");
                let notice = if claude {
                    format!("{label} のモデルを {model} に切り替えて、会話を続けます")
                } else {
                    self.ai.seen.remove(&kind);
                    format!("{label} のモデルを {model} に切り替えて、新しいセッションで続けます")
                };
                self.ai.push(Entry::Notice(notice));
                task = self.ai_start(kind, resume);
                if !self.ai.sessions.contains_key(&kind) {
                    return task;
                }
            }
        }
        if !self.ai.sessions.contains_key(&kind) {
            let resume = self.ai.resume.remove(&kind);
            task = self.ai_start(kind, resume);
            if !self.ai.sessions.contains_key(&kind) {
                return task;
            }
        }
        // ほかの質問先との直近のやりとり（v4.1.0 R-14）
        let shared = self
            .ai
            .unseen_exchanges(kind, self.settings.ai_share_recent);
        let mut message = self.ai_context();
        if let Some((text, _)) = &shared {
            message.push_str("\n\n");
            message.push_str(text);
        }
        message.push_str("\n\n");
        message.push_str(&input);
        if self.ai.title.is_none() {
            self.ai.title = Some(crate::ai::one_line(&input, 60));
        }
        let lines = match self.ai.sessions.get_mut(&kind).map(|s| &mut s.protocol) {
            Some(Protocol::Claude) => vec![claude::encode_user(&message)],
            Some(Protocol::Acp(client)) => client.prompt(&message),
            None => Vec::new(),
        };
        self.ai.send_lines(kind, lines);
        self.ai.push(Entry::User(input.clone()));
        if let Some((_, count)) = shared {
            self.ai.push(Entry::Notice(format!(
                "直近のやりとりを添えました（{count} 往復）"
            )));
        }
        if let Some(selection) = self.ai.selection.take() {
            self.ai.push(Entry::Notice(format!(
                "選択範囲（{}〜{} 行目）を添えました",
                selection.start_line, selection.end_line
            )));
        }
        self.ai.busy = true;
        self.ai.answering = Some(kind);
        self.ai.answer_label = label;
        self.ai.speaker_pending = true;
        self.ai.asking = Some(input);
        self.ai.input = text_editor::Content::new();
        Task::batch([task, iced::widget::operation::snap_to_end(LOG_ID)])
    }

    /// モデルを選んだ（v4.1.0 R-15）。設定に残し、ACP の会話が動いていればすぐ切り替える。
    /// Claude Code は次に送るときに起こし直す
    fn ai_select_model(&mut self, value: &str) -> Task<Message> {
        let kind = self.ai_target();
        if self.ai.busy || !ai_map_set(&mut self.settings.ai_models, kind.key(), value) {
            return Task::none();
        }
        self.touch_settings();
        if self.ai_model_by_launch(kind) {
            if self.ai.sessions.contains_key(&kind) {
                self.ai.push(Entry::Notice(format!(
                    "次の送信から {} を使います",
                    if value.is_empty() {
                        "既定のモデル"
                    } else {
                        value
                    }
                )));
            }
        } else {
            let lines = match self.ai.sessions.get_mut(&kind).map(|s| &mut s.protocol) {
                Some(Protocol::Acp(client)) => client.set_model(value),
                _ => Vec::new(),
            };
            self.ai.send_lines(kind, lines);
        }
        Task::none()
    }

    fn ai_stop(&mut self) {
        let Some(kind) = self.ai.answering else {
            return;
        };
        let mut lines = Vec::new();
        // 待たせている許可の確認は取り消す
        let pending: Vec<_> = self.ai.pending.drain(..).collect();
        let interrupt_seq = {
            self.ai.interrupt_seq += 1;
            self.ai.interrupt_seq
        };
        if let Some(session) = self.ai.sessions.get(&kind) {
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
        self.ai.send_lines(kind, lines);
        self.ai.stopping = self.ai.busy;
    }

    fn ai_output(&mut self, kind: AgentKind, output: Output) -> Task<Message> {
        match output {
            Output::Line(line) => {
                let (events, mut replies) =
                    match self.ai.sessions.get_mut(&kind).map(|s| &mut s.protocol) {
                        Some(Protocol::Claude) => (claude::parse_line(&line), Vec::new()),
                        Some(Protocol::Acp(client)) => client.on_line(&line),
                        None => return Task::none(),
                    };
                for event in events {
                    if let AgentEvent::Models(models) = &event {
                        replies.extend(self.ai_apply_model_setting(kind, models));
                    }
                    let error = matches!(
                        event,
                        AgentEvent::Error(_)
                            | AgentEvent::AuthRequired(_)
                            | AgentEvent::TurnEnd { is_error: true, .. }
                    );
                    replies.extend(self.ai.apply(kind, event));
                    // ローカルのモデルだけを使うときの案内（v4.1.0 R-12）
                    if error && self.ai_offline(kind) {
                        self.ai.push(Entry::Notice(
                            "ローカルのモデルだけを使う設定です。ローカルのモデルが見つからない場合は、`copilot help providers-local` の手順で設定してください".into(),
                        ));
                    }
                }
                self.ai.send_lines(kind, replies);
                iced::widget::operation::snap_to_end(LOG_ID)
            }
            Output::Exited { stderr } => {
                let Some(mut session) = self.ai.sessions.remove(&kind) else {
                    return Task::none();
                };
                let code = session.running.exit_code();
                let was_busy = self.ai.answering == Some(kind);
                if was_busy {
                    self.ai.busy = false;
                    self.ai.answering = None;
                    self.ai.pending.clear();
                }
                if was_busy || code.is_some_and(|c| c != 0) {
                    let mut message = format!(
                        "{} が終了しました（終了コード: {}）",
                        self.ai_label(kind),
                        code.map_or_else(|| "不明".to_owned(), |c| c.to_string())
                    );
                    let tail: Vec<_> = stderr.iter().rev().take(8).rev().cloned().collect();
                    if !tail.is_empty() {
                        message.push('\n');
                        message.push_str(&tail.join("\n"));
                    }
                    if tail.iter().any(|l| claude::looks_like_auth_error(l)) {
                        self.ai.state_mut(kind).auth = Auth::Out;
                    }
                    self.ai.push(Entry::Error(message));
                    self.ai.crashed = Some((kind, session.session_id.clone()));
                }
                iced::widget::operation::snap_to_end(LOG_ID)
            }
        }
    }

    /// 会話が始まってモデルの選択肢が分かったら、設定のモデルを 1 回だけ当てる（v4.1.0 R-15。ACP）
    fn ai_apply_model_setting(&mut self, kind: AgentKind, models: &ModelChoices) -> Vec<String> {
        let wanted = self.ai_model_setting(kind);
        let Some(session) = self.ai.sessions.get_mut(&kind) else {
            return Vec::new();
        };
        if std::mem::replace(&mut session.model_applied, true) {
            return Vec::new();
        }
        let Some(wanted) = wanted else {
            return Vec::new();
        };
        if wanted == models.current || !models.options.iter().any(|(v, _)| *v == wanted) {
            return Vec::new();
        }
        match &mut session.protocol {
            Protocol::Acp(client) => {
                // 応答は `on_line` より後に届く。いまのうちに選択肢を覚えさせておく
                client.set_model(&wanted)
            }
            Protocol::Claude => Vec::new(),
        }
    }

    fn ai_answer(&mut self, option: &str) {
        let Some(kind) = self.ai.answering else {
            return;
        };
        let Some(request) = self.ai.pending.pop_front() else {
            return;
        };
        let line = match self.ai.sessions.get(&kind).map(|s| &s.protocol) {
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
        self.ai.send_lines(kind, vec![line]);
    }

    /// ログイン（R-03・v4.1.0 R-13）。CLI がブラウザを開いて OAuth を進める。**mdview は資格情報に触れない**。
    /// ログインのコマンドが無い ACP の CLI は、会話を始めて `authMethods` から選ぶ
    fn ai_login(&mut self, kind: AgentKind) -> Task<Message> {
        if !self.ai_live_allowed() || !self.ai_consented(kind) {
            return Task::none();
        }
        if !kind.has_login_command() {
            if self.ai.sessions.contains_key(&kind) {
                return Task::none();
            }
            self.ai.push(Entry::Notice(format!(
                "{} を起動して、ログインが必要か確認します",
                self.ai_label(kind)
            )));
            return self.ai_start(kind, None);
        }
        let Some(program) = self.ai.state(kind).program else {
            return self.ai_probe(kind);
        };
        let args = match kind {
            AgentKind::ClaudeCode => claude::login_args(self.ai.login_kind),
            _ => acp::login_args(),
        };
        match process::spawn(&program, &args, &std::env::temp_dir()) {
            Ok((running, receiver)) => {
                self.ai.login = Some((kind, running));
                self.ai.login_generation += 1;
                self.ai.state_mut(kind).auth = Auth::LoggingIn;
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
                    "ログインを開始できませんでした: {error}"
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
                let Some((kind, mut running)) = self.ai.login.take() else {
                    return Task::none();
                };
                let code = running.exit_code();
                if code.is_some_and(|c| c != 0) {
                    let tail = stderr
                        .iter()
                        .rev()
                        .take(4)
                        .rev()
                        .cloned()
                        .collect::<Vec<_>>();
                    self.ai.push(Entry::Error(format!(
                        "ログインが完了しませんでした（終了コード: {}）{}{}",
                        code.unwrap_or(-1),
                        if tail.is_empty() { "" } else { "\n" },
                        tail.join("\n")
                    )));
                }
                self.ai.agents.remove(&kind);
                self.ai_probe(kind)
            }
        }
    }

    fn ai_logout(&mut self, kind: AgentKind) -> Task<Message> {
        match kind {
            // Copilot には取り消すコマンドが無い。GitHub の設定を開く
            AgentKind::Copilot => self.ai_message(AiMessage::OpenUrl(acp::REVOKE_URL)),
            AgentKind::ClaudeCode => {
                if !self.ai_live_allowed() {
                    return Task::none();
                }
                let Some(program) = self.ai.state(kind).program else {
                    return Task::none();
                };
                self.ai.stop_session(kind);
                self.ai.state_mut(kind).auth = Auth::Checking;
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
                Task::perform(receiver, move |error| {
                    Message::Ai(AiMessage::LoggedOut(kind, error.unwrap_or_default()))
                })
            }
            _ => {
                self.ai.push(Entry::Notice(format!(
                    "{} のログアウトは、その CLI の手順で行ってください",
                    self.ai_label(kind)
                )));
                Task::none()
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
            self.notice = Some(notice::Notice::plain(
                "読み取り専用のウィンドウには挿入できません",
            ));
            return;
        }
        self.insert(text);
    }
}

/// 鍵の並びを整える（知らない鍵を捨て、重なりを除いて並べる）
fn sorted_keys(value: &str) -> String {
    let mut kinds: Vec<AgentKind> = value
        .split(',')
        .map(str::trim)
        .filter_map(AgentKind::from_key)
        .collect();
    kinds.sort();
    kinds.dedup();
    kinds.iter().map(|k| k.key()).collect::<Vec<_>>().join(",")
}

/// 会話の一覧の置き場（設定フォルダの中）
fn history_path() -> Option<PathBuf> {
    crate::io::settings::settings_path()?
        .parent()
        .map(|dir| dir.join("ai-sessions.json"))
}

fn load_history() -> Vec<HistoryItem> {
    if cfg!(test) {
        return Vec::new();
    }
    history_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| parse_history(&text))
        .unwrap_or_default()
}

/// 一覧を読む（v4.0.0 の形も読める）
pub fn parse_history(text: &str) -> Option<Vec<HistoryItem>> {
    serde_json::from_str(text).ok()
}

/// 一覧の先頭に入れて書く（会話の番号が同じなら 1 件にまとめ、質問先のセッションを足す）
fn remember(
    history: &mut Vec<HistoryItem>,
    conversation: &str,
    kind: AgentKind,
    session_id: &str,
    title: &str,
) {
    let mut item = match history.iter().position(|item| item.id == conversation) {
        Some(index) => history.remove(index),
        None => HistoryItem {
            id: conversation.to_owned(),
            agent: kind.key().to_owned(),
            title: title.to_owned(),
            at: String::new(),
            sessions: BTreeMap::new(),
        },
    };
    if item.sessions.is_empty() && item.agent != kind.key() {
        // v4.0.0 の形に、別の質問先を足すとき
        item.sessions = item.session_map();
    }
    // 質問先が 1 つだけなら v4.0.0 の形のまま書く（`id` がそのセッション）
    if !(item.sessions.is_empty() && item.agent == kind.key() && item.id == session_id) {
        item.sessions
            .insert(kind.key().to_owned(), session_id.to_owned());
    }
    item.at = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    history.insert(0, item);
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

    fn answering(kind: AgentKind) -> AiPanel {
        AiPanel {
            busy: true,
            answering: Some(kind),
            answer_label: kind.label().to_owned(),
            speaker_pending: true,
            asking: Some("問".into()),
            ..AiPanel::default()
        }
    }

    #[test]
    fn deltas_join_and_full_text_replaces() {
        let kind = AgentKind::ClaudeCode;
        let mut panel = answering(kind);
        panel.apply(kind, AgentEvent::TextDelta("こん".into()));
        panel.apply(kind, AgentEvent::TextDelta("にちは".into()));
        assert_eq!(
            panel.entries,
            [
                Entry::Speaker("Claude Code".into()),
                Entry::Assistant {
                    text: "こんにちは".into(),
                    streaming: true
                }
            ]
        );
        panel.apply(kind, AgentEvent::Text("こんにちは。".into()));
        panel.apply(
            kind,
            AgentEvent::ToolUse {
                id: "t".into(),
                name: "Read".into(),
                summary: "a.md".into(),
            },
        );
        panel.apply(
            kind,
            AgentEvent::ToolResult {
                id: "t".into(),
                is_error: false,
            },
        );
        panel.apply(kind, AgentEvent::TextDelta("次".into()));
        assert_eq!(panel.entries.len(), 4, "見出しは 1 回だけ");
        assert!(matches!(
            panel.entries[2],
            Entry::Tool {
                state: ToolState::Done,
                ..
            }
        ));
        panel.apply(
            kind,
            AgentEvent::TurnEnd {
                is_error: false,
                detail: None,
                cost_usd: None,
            },
        );
        assert!(!panel.busy);
        assert!(matches!(
            panel.entries[3],
            Entry::Assistant {
                streaming: false,
                ..
            }
        ));
        // 往復を覚える
        assert_eq!(panel.turns.len(), 1);
        assert_eq!(panel.turns[0].answer, "こんにちは。\n\n次");
        assert_eq!(panel.seen.get(&kind), Some(&1));
    }

    /// 答えが無いまま終わった往復（会話を始められなかったなど）は覚えない
    #[test]
    fn failed_turn_without_answer_is_not_shared() {
        let kind = AgentKind::Copilot;
        let mut panel = answering(kind);
        panel.apply(
            kind,
            AgentEvent::TurnEnd {
                is_error: true,
                detail: Some("Model \"x\" is not available.".into()),
                cost_usd: None,
            },
        );
        assert!(!panel.busy);
        assert!(panel.turns.is_empty());
    }

    /// 見出しには質問先とモデル（v4.1.0 R-14・R-15）
    #[test]
    fn speaker_shows_the_model() {
        let kind = AgentKind::Copilot;
        let mut panel = answering(kind);
        panel.models.insert(
            kind,
            ModelChoices {
                config_id: Some("model".into()),
                current: "gpt-5".into(),
                options: vec![("gpt-5".into(), "GPT-5".into())],
            },
        );
        panel.apply(kind, AgentEvent::TextDelta("はい".into()));
        assert_eq!(
            panel.entries[0],
            Entry::Speaker("GitHub Copilot CLI · GPT-5".into())
        );
    }

    /// まだ見ていない往復だけを添え、添えたら見たことにする（v4.1.0 R-14）
    #[test]
    fn unseen_exchanges_are_shared_once() {
        let mut panel = AiPanel::default();
        let claude = AgentKind::ClaudeCode;
        let copilot = AgentKind::Copilot;
        for user in ["一", "二"] {
            panel.turns.push(Turn {
                by: claude.label().into(),
                user: user.into(),
                answer: "答".into(),
            });
            panel.seen.insert(claude, panel.turns.len());
        }
        // Claude Code は全部見ている
        assert_eq!(panel.unseen_exchanges(claude, true), None);
        // Copilot は 2 往復を見ていない
        let (text, count) = panel.unseen_exchanges(copilot, true).unwrap();
        assert_eq!(count, 2);
        assert!(text.contains("一") && text.contains("二"));
        // 2 回目は添えない
        assert_eq!(panel.unseen_exchanges(copilot, true), None);
        // 切っているときは添えないが、見たことにはする
        panel.turns.push(Turn {
            by: "Claude Code".into(),
            user: "三".into(),
            answer: "答".into(),
        });
        assert_eq!(panel.unseen_exchanges(copilot, false), None);
        assert_eq!(panel.unseen_exchanges(copilot, true), None);
    }

    /// 答えている質問先でない会話の終わりは無視する
    #[test]
    fn turn_end_of_another_agent_is_ignored() {
        let mut panel = answering(AgentKind::ClaudeCode);
        panel.apply(
            AgentKind::Copilot,
            AgentEvent::TurnEnd {
                is_error: false,
                detail: None,
                cost_usd: None,
            },
        );
        assert!(panel.busy);
    }

    #[test]
    fn history_merges_sessions_of_one_conversation() {
        let mut history = Vec::new();
        remember(&mut history, "a", AgentKind::ClaudeCode, "a", "一");
        remember(&mut history, "b", AgentKind::ClaudeCode, "b", "二");
        assert!(history[0].sessions.is_empty(), "1 つだけなら v4.0.0 の形");
        remember(&mut history, "a", AgentKind::Copilot, "c", "一");
        assert_eq!(
            history.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        let sessions = history[0].session_map();
        assert_eq!(sessions.get("claude-code").map(String::as_str), Some("a"));
        assert_eq!(sessions.get("copilot").map(String::as_str), Some("c"));
    }

    /// v4.0.0 の `ai-sessions.json` も読める（v4.1.0 R-14）
    #[test]
    fn v400_history_is_read() {
        let items = parse_history(
            r#"[{"id":"s1","agent":"claude-code","title":"題","at":"2026-12-15 10:00"}]"#,
        )
        .unwrap();
        assert_eq!(
            items[0]
                .session_map()
                .get("claude-code")
                .map(String::as_str),
            Some("s1")
        );
        // 書くときは、セッションが無ければ `sessions` を書かない（v4.0.0 でも読める）
        let text = serde_json::to_string(&items).unwrap();
        assert!(!text.contains("sessions"));
    }

    /// 止めた答えは誤りとして出さない（Claude Code は `error_during_execution` で終える）
    #[test]
    fn stopped_turn_is_not_an_error() {
        let kind = AgentKind::ClaudeCode;
        let mut panel = AiPanel {
            stopping: true,
            ..answering(kind)
        };
        panel.apply(
            kind,
            AgentEvent::TurnEnd {
                is_error: true,
                detail: Some("error_during_execution".into()),
                cost_usd: None,
            },
        );
        assert!(!panel.entries.iter().any(|e| matches!(e, Entry::Error(_))));
        assert!(!panel.stopping);
    }

    #[test]
    fn auth_error_marks_logged_out() {
        let mut panel = AiPanel::default();
        panel.apply(
            AgentKind::ClaudeCode,
            AgentEvent::AuthRequired("Not logged in".into()),
        );
        assert_eq!(panel.state(AgentKind::ClaudeCode).auth, Auth::Out);
    }

    #[test]
    fn keys_are_sorted_and_checked() {
        assert_eq!(
            sorted_keys("gemini, nothing,claude-code,gemini,custom-2"),
            "claude-code,gemini,custom-2"
        );
    }

    fn app() -> App {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.settings.ai_panel_enabled = true;
        app.settings.ai_agents = "claude-code,copilot,gemini,custom-1".into();
        app.settings.ai_consents = "claude-code=2026-12-17 10:00".into();
        app
    }

    /// 質問先を切り替え、同意は質問先ごと（v4.1.0 R-13・R-14）
    #[test]
    fn targets_switch_and_consent_per_agent() {
        let mut app = app();
        // 登録していない CLI は出ない
        assert_eq!(
            app.ai_enabled_agents(),
            [AgentKind::ClaudeCode, AgentKind::Copilot, AgentKind::Gemini]
        );
        assert_eq!(app.ai_target(), AgentKind::ClaudeCode);
        let _ = app.ai_message(AiMessage::Target(AgentKind::Copilot));
        assert_eq!(app.ai_target(), AgentKind::Copilot);
        assert!(!app.ai_consented(AgentKind::Copilot));
        let _ = app.ai_message(AiMessage::Consent);
        assert!(app.ai_consented(AgentKind::Copilot));
        assert!(app.ai_consented(AgentKind::ClaudeCode));
        // 答えの途中は切り替えない
        app.ai.busy = true;
        let _ = app.ai_message(AiMessage::Target(AgentKind::Gemini));
        assert_eq!(app.ai_target(), AgentKind::Copilot);
        app.ai.busy = false;
        // 使わない質問先は選べない
        let _ = app.ai_message(AiMessage::Target(AgentKind::OpenCode));
        assert_eq!(app.ai_target(), AgentKind::Copilot);
        // 確かめていない CLI には印を付ける
        assert_eq!(
            app.ai_choice_label(AgentKind::Gemini),
            "Gemini CLI（動作未確認）"
        );
        // 1 つ取り消しても、ほかの同意は残る。全部取り消すと使うのも切れる
        app.apply_ai_setting(AiSetting::RevokeConsent(AgentKind::Copilot));
        assert!(!app.ai_consented(AgentKind::Copilot));
        assert!(app.settings.ai_panel_enabled);
        app.apply_ai_setting(AiSetting::RevokeConsent(AgentKind::ClaudeCode));
        assert!(!app.settings.ai_panel_enabled);
    }

    /// Claude Code のモデルは既定・別名・設定の正式名から選ぶ（v4.1.0 R-15）
    #[test]
    fn claude_models_are_aliases_and_the_set_name() {
        let mut app = app();
        let kind = AgentKind::ClaudeCode;
        let values: Vec<_> = app
            .ai_model_choices(kind)
            .into_iter()
            .map(|c| c.value)
            .collect();
        assert_eq!(values, ["", "fable", "opus", "sonnet", "haiku"]);
        assert_eq!(
            app.ai_model_selected(kind).map(|c| c.value),
            Some(String::new())
        );
        let _ = app.ai_message(AiMessage::Model("sonnet".into()));
        assert_eq!(app.settings.ai_models, "claude-code=sonnet");
        app.apply_ai_setting(AiSetting::Model(kind, "claude-sonnet-5-5".into()));
        let selected = app.ai_model_selected(kind).unwrap();
        assert_eq!(selected.value, "claude-sonnet-5-5");
        // ACP は会話が始まるまで選択肢が無い
        assert!(app.ai_model_choices(AgentKind::Gemini).is_empty());
    }

    /// Copilot CLI は ACP でモデルの一覧を返さないので、起動の引数 `--model` で渡す（v4.1.0 R-15）。
    /// ACP で一覧が届いたら、そちらを使う
    #[test]
    fn copilot_models_go_by_launch_until_acp_lists_them() {
        let mut app = app();
        let kind = AgentKind::Copilot;
        assert!(app.ai_model_by_launch(kind));
        let values = |app: &App| -> Vec<String> {
            app.ai_model_choices(kind)
                .into_iter()
                .map(|c| c.value)
                .collect()
        };
        assert_eq!(values(&app), ["", "auto"]);
        app.apply_ai_setting(AiSetting::Model(kind, "claude-haiku-4.5".into()));
        assert_eq!(values(&app), ["", "auto", "claude-haiku-4.5"]);
        assert_eq!(
            app.ai_model_selected(kind).map(|c| c.value).as_deref(),
            Some("claude-haiku-4.5")
        );
        // 起動の引数を持たない ACP の CLI は、起動では渡さない
        assert!(!app.ai_model_by_launch(AgentKind::Gemini));
        app.ai.models.insert(
            kind,
            crate::ai::ModelChoices {
                config_id: Some("model".into()),
                current: "gpt-5.6-luna".into(),
                options: vec![("gpt-5.6-luna".into(), "GPT".into())],
            },
        );
        assert!(!app.ai_model_by_launch(kind));
        assert_eq!(values(&app), ["gpt-5.6-luna"]);
    }

    /// 既定の質問先は外せない・登録した CLI は 10 件まで（v4.1.0 R-11・R-13）
    #[test]
    fn default_agent_stays_and_custom_agents_are_bounded() {
        let mut app = app();
        app.apply_ai_setting(AiSetting::Use(AgentKind::ClaudeCode, false));
        assert!(app.ai_enabled_agents().contains(&AgentKind::ClaudeCode));
        app.apply_ai_setting(AiSetting::Use(AgentKind::Gemini, false));
        assert!(!app.ai_enabled_agents().contains(&AgentKind::Gemini));
        app.apply_ai_setting(AiSetting::Use(AgentKind::OpenCode, true));
        assert!(app.ai_enabled_agents().contains(&AgentKind::OpenCode));
        for _ in 0..12 {
            app.apply_ai_setting(AiSetting::CustomAdd);
        }
        assert_eq!(app.ai.custom.len(), custom::MAX);
        app.apply_ai_setting(AiSetting::CustomName(1, "Kiro CLI".into()));
        app.apply_ai_setting(AiSetting::CustomArgs(1, "acp".into()));
        // custom-1 は設定で使うことにしてある
        assert!(app.ai_enabled_agents().contains(&AgentKind::Custom(1)));
        assert_eq!(app.ai_label(AgentKind::Custom(1)), "Kiro CLI");
        app.apply_ai_setting(AiSetting::CustomRemove(1));
        assert!(!app.ai_enabled_agents().contains(&AgentKind::Custom(1)));
        assert!(!app.settings.ai_agents.contains("custom-1"));
    }
}
