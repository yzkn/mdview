//! AI パネルの土台（v4.0.0）。利用者が入れた AI エージェントの CLI を子プロセスで起こし、そのやりとりを解釈する。
//!
//! - Claude Code は `stream-json`（`claude.rs`）、GitHub Copilot CLI は ACP（`acp.rs`）で話す。
//!   どちらの行も、ここの [`AgentEvent`] にそろえてから画面へ渡す（画面は CLI の違いを知らない）
//! - 子プロセスの起こし方・片付けは `process.rs`
//! - **mdview は認証の資格情報（トークン・API キー）を受け取らない・保存しない・表示しない。**
//!   ログインは CLI 自身の流れ（ブラウザで OAuth）に任せる（要件定義書 §0.7）

pub mod acp;
pub mod claude;
pub mod process;

use serde_json::Value;

/// 使う CLI
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AgentKind {
    #[default]
    ClaudeCode,
    Copilot,
}

impl AgentKind {
    pub const ALL: [AgentKind; 2] = [AgentKind::ClaudeCode, AgentKind::Copilot];

    /// 設定ファイルに書く名前
    pub fn key(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude-code",
            AgentKind::Copilot => "copilot",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }

    /// 画面に出す名前（平文。機能名には使わない）
    pub fn label(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Copilot => "GitHub Copilot CLI",
        }
    }

    /// `PATH` で探す実行ファイルの名前（拡張子なし）
    pub fn program(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude",
            AgentKind::Copilot => "copilot",
        }
    }

    /// 導入の手順のページ（既定のブラウザで開くだけ。mdview は導入しない）
    pub fn install_url(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "https://code.claude.com/docs/en/setup",
            AgentKind::Copilot => {
                "https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli"
            }
        }
    }
}

impl std::fmt::Display for AgentKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

impl std::fmt::Display for PermissionMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// 許可のモード（R-07）。**全部を確認なしで通すモードは持たない**
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PermissionMode {
    /// 毎回確認する
    #[default]
    Ask,
    /// ファイルの編集だけ確認なしで許す
    AcceptEdits,
    /// 計画だけ（書き換えない）
    Plan,
}

impl PermissionMode {
    pub const ALL: [PermissionMode; 3] = [
        PermissionMode::Ask,
        PermissionMode::AcceptEdits,
        PermissionMode::Plan,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PermissionMode::Ask => "ask",
            PermissionMode::AcceptEdits => "accept-edits",
            PermissionMode::Plan => "plan",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            PermissionMode::Ask => "毎回確認する",
            PermissionMode::AcceptEdits => "ファイルの編集だけ確認なしで許す",
            PermissionMode::Plan => "計画だけ（書き換えない）",
        }
    }
}

/// 許可の確認の選択肢
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionOption {
    /// CLI へ返す値（ACP は `optionId`。Claude Code は [`claude::ALLOW`] などの決まった値）
    pub id: String,
    pub label: String,
    /// 許す側の選択肢か（見た目を変えるため）
    pub allow: bool,
}

/// CLI の許可の確認
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionRequest {
    /// 答えるときに返す番号（Claude Code は `request_id`、ACP は JSON-RPC の `id`）
    pub reply_to: Value,
    /// 道具の名前（`Bash`・`Edit` など）
    pub tool: String,
    /// 1 行の要約（ファイル名・コマンド）
    pub summary: String,
    /// 道具に渡す値（Claude Code は許すときにそのまま返す）
    pub input: Value,
    pub options: Vec<PermissionOption>,
}

/// CLI のやりとりを画面向けにそろえたもの
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    /// 会話が始まった（再開のための番号と、使うモデル）
    SessionStarted {
        session_id: String,
        model: Option<String>,
    },
    /// 答えの途中の字（届いた分）
    TextDelta(String),
    /// 答えのひとまとまり（途中の字を出していたら、これで置き換える）
    Text(String),
    /// 考えている途中の字（出すかは画面が決める）
    Thought(String),
    /// 道具を使い始めた
    ToolUse {
        id: String,
        name: String,
        summary: String,
    },
    /// 道具が終わった
    ToolResult { id: String, is_error: bool },
    /// 許可の確認（答えるまで CLI は待つ）
    Permission(PermissionRequest),
    /// 1 回の答えが終わった
    TurnEnd {
        is_error: bool,
        /// 終わった理由・誤りの説明
        detail: Option<String>,
        cost_usd: Option<f64>,
    },
    /// ログインが要る
    AuthRequired(String),
    /// CLI からの誤り
    Error(String),
}

/// 道具に渡す値から、1 行の要約を作る（ファイル名・コマンド・探す語）
pub fn summarize_input(input: &Value) -> String {
    const KEYS: [&str; 8] = [
        "file_path",
        "path",
        "command",
        "pattern",
        "url",
        "query",
        "description",
        "prompt",
    ];
    for key in KEYS {
        if let Some(text) = input.get(key).and_then(Value::as_str) {
            return one_line(text, 120);
        }
    }
    String::new()
}

/// 改行を空白にして、`limit` 字で切る
pub fn one_line(text: &str, limit: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let flat = flat.trim();
    if flat.chars().count() <= limit {
        flat.to_owned()
    } else {
        let mut cut: String = flat.chars().take(limit).collect();
        cut.push('…');
        cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_round_trip() {
        for kind in AgentKind::ALL {
            assert_eq!(AgentKind::from_key(kind.key()), Some(kind));
        }
        for mode in PermissionMode::ALL {
            assert_eq!(PermissionMode::from_key(mode.key()), Some(mode));
        }
        assert_eq!(AgentKind::from_key("nothing"), None);
    }

    #[test]
    fn summary_prefers_path_then_command() {
        assert_eq!(
            summarize_input(&json!({"file_path": "a.md", "command": "ls"})),
            "a.md"
        );
        assert_eq!(summarize_input(&json!({"command": "ls\n-la"})), "ls -la");
        assert_eq!(summarize_input(&json!({})), "");
    }

    #[test]
    fn one_line_cuts_long_text() {
        assert_eq!(one_line("あいうえお", 3), "あいう…");
        assert_eq!(one_line(" ab ", 3), "ab");
    }
}
