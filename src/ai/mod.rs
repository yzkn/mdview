//! AI パネルの土台（v4.0.0）。利用者が入れた AI エージェントの CLI を子プロセスで起こし、そのやりとりを解釈する。
//!
//! - Claude Code は `stream-json`（`claude.rs`）、それ以外（GitHub Copilot CLI・Gemini CLI など）は ACP（`acp.rs`）で話す。
//!   どちらの行も、ここの [`AgentEvent`] にそろえてから画面へ渡す（画面は CLI の違いを知らない）
//! - 子プロセスの起こし方・片付けは `process.rs`
//! - **mdview は認証の資格情報（トークン・API キー）を受け取らない・保存しない・表示しない。**
//!   ログインは CLI 自身の流れ（ブラウザで OAuth）に任せる（要件定義書 §0.7）

pub mod acp;
pub mod claude;
pub mod custom;
pub mod process;

use serde_json::Value;

/// 質問先（v4.1.0 で ACP の CLI と、利用者が登録した CLI を追加した）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub enum AgentKind {
    #[default]
    ClaudeCode,
    Copilot,
    Gemini,
    OpenCode,
    Codex,
    /// 利用者が登録した ACP の CLI（1〜[`custom::MAX`]）。名前と起動のしかたは [`custom::CustomAgent`]
    Custom(u8),
}

/// 話し方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wire {
    /// Claude Code の `stream-json`
    Claude,
    /// ACP（Agent Client Protocol）
    Acp,
}

/// 登録した CLI の鍵（設定ファイルに書く名前）
const CUSTOM_KEYS: [&str; custom::MAX] = [
    "custom-1",
    "custom-2",
    "custom-3",
    "custom-4",
    "custom-5",
    "custom-6",
    "custom-7",
    "custom-8",
    "custom-9",
    "custom-10",
];

impl AgentKind {
    /// 決まった質問先（登録した CLI を除く）
    pub const BUILTIN: [AgentKind; 5] = [
        AgentKind::ClaudeCode,
        AgentKind::Copilot,
        AgentKind::Gemini,
        AgentKind::OpenCode,
        AgentKind::Codex,
    ];

    /// 設定ファイルに書く名前
    pub fn key(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude-code",
            AgentKind::Copilot => "copilot",
            AgentKind::Gemini => "gemini",
            AgentKind::OpenCode => "opencode",
            AgentKind::Codex => "codex",
            AgentKind::Custom(n) => CUSTOM_KEYS[usize::from(n.clamp(1, custom::MAX as u8)) - 1],
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        if let Some(kind) = Self::BUILTIN.into_iter().find(|kind| kind.key() == key) {
            return Some(kind);
        }
        CUSTOM_KEYS
            .iter()
            .position(|k| *k == key)
            .map(|i| AgentKind::Custom(i as u8 + 1))
    }

    /// 画面に出す名前（平文。機能名には使わない）。登録した CLI は、登録した名前を使う（`App` 側）
    pub fn label(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Copilot => "GitHub Copilot CLI",
            AgentKind::Gemini => "Gemini CLI",
            AgentKind::OpenCode => "OpenCode",
            AgentKind::Codex => "Codex",
            AgentKind::Custom(_) => "登録した CLI",
        }
    }

    /// `PATH` で探す実行ファイルの名前（拡張子なし）。登録した CLI は登録した場所を使う
    pub fn program(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude",
            AgentKind::Copilot => "copilot",
            AgentKind::Gemini => "gemini",
            AgentKind::OpenCode => "opencode",
            // Codex は ACP のアダプター（`@agentclientprotocol/codex-acp`）を通す
            AgentKind::Codex => "codex-acp",
            AgentKind::Custom(_) => "",
        }
    }

    pub fn wire(self) -> Wire {
        match self {
            AgentKind::ClaudeCode => Wire::Claude,
            _ => Wire::Acp,
        }
    }

    /// ACP で話すときの引数（v4.1.0 要件定義書 §0.7）。登録した CLI は登録した引数を使う
    pub fn acp_args(self) -> Vec<String> {
        let args: &[&str] = match self {
            AgentKind::Copilot => &["--acp", "--stdio"],
            AgentKind::Gemini => &["--acp"],
            AgentKind::OpenCode => &["acp"],
            AgentKind::ClaudeCode | AgentKind::Codex | AgentKind::Custom(_) => &[],
        };
        args.iter().map(|a| (*a).to_owned()).collect()
    }

    /// 起動の引数でモデルを渡すオプション（v4.1.0 R-15）。ACP でモデルを選べない CLI の代わりに使う。
    /// Copilot CLI 1.0.128 は、ACP でモデルの一覧を返さない（2026-12-17 に本物の CLI で確認）
    pub fn model_flag(self) -> Option<&'static str> {
        match self {
            AgentKind::Copilot => Some("--model"),
            _ => None,
        }
    }

    /// 導入の手順のページ（既定のブラウザで開くだけ。mdview は導入しない）。登録した CLI には無い
    pub fn install_url(self) -> Option<&'static str> {
        Some(match self {
            AgentKind::ClaudeCode => "https://code.claude.com/docs/en/setup",
            AgentKind::Copilot => {
                "https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli"
            }
            AgentKind::Gemini => "https://github.com/google-gemini/gemini-cli",
            AgentKind::OpenCode => "https://opencode.ai/",
            AgentKind::Codex => "https://agentclientprotocol.com/get-started/agents",
            AgentKind::Custom(_) => return None,
        })
    }

    /// 本物の CLI でつないで確かめたか（v4.1.0 R-11。確かめていなければ「（動作未確認）」と出す）
    pub fn verified(self) -> bool {
        matches!(self, AgentKind::ClaudeCode | AgentKind::Copilot)
    }

    /// ログインを、CLI のログインのコマンドで行うか（Claude Code・Copilot）。
    /// それ以外は ACP の `authenticate` で行う（v4.1.0 R-13）
    pub fn has_login_command(self) -> bool {
        matches!(self, AgentKind::ClaudeCode | AgentKind::Copilot)
    }
}

/// 選べるモデル（v4.1.0 R-15）
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelChoices {
    /// ACP の `configOptions` の項目の `id`（無ければ旧方式の `session/set_model`）
    pub config_id: Option<String>,
    /// いまのモデル（値）
    pub current: String,
    /// 選択肢（値と表示名）
    pub options: Vec<(String, String)>,
}

impl ModelChoices {
    /// いまのモデルの表示名
    pub fn current_name(&self) -> &str {
        self.options
            .iter()
            .find(|(value, _)| *value == self.current)
            .map_or(self.current.as_str(), |(_, name)| name.as_str())
    }
}

/// ACP の認証の方法（`initialize` の応答の `authMethods`）
#[derive(Debug, Clone, PartialEq)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
}

/// 会話の 1 往復（v4.1.0 R-14。直近のやりとりを添えるのに使う）
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    /// 答えた質問先の表示名
    pub by: String,
    pub user: String,
    pub answer: String,
}

/// 直近のやりとりを添える上限（v4.1.0 R-14・OPEN-414 の推奨値）
pub const SHARE_TURNS: usize = 3;
pub const SHARE_CHARS: usize = 4000;

/// まだ見ていないやりとり（`turns`）のうち、直近の `max_turns` 往復を、`max_chars` 字までの前書きにする。
/// 字数を超えるなら古い往復から落とし、1 往復でも超えるなら答えの頭から切る。添えた往復の数も返す
pub fn recent_exchanges(
    turns: &[Turn],
    max_turns: usize,
    max_chars: usize,
) -> Option<(String, usize)> {
    let render = |turn: &Turn, answer: &str| {
        format!(
            "--- 質問 ---\n{}\n--- {} の回答 ---\n{}\n",
            turn.user, turn.by, answer
        )
    };
    let mut picked: Vec<String> = Vec::new();
    let mut used = 0;
    for turn in turns.iter().rev().take(max_turns) {
        let block = render(turn, &turn.answer);
        let count = block.chars().count();
        if used + count <= max_chars {
            used += count;
            picked.push(block);
            continue;
        }
        // 1 つ目（いちばん新しい往復）だけは、答えを切ってでも入れる
        if picked.is_empty() {
            let head = render(turn, "").chars().count();
            let room = max_chars.saturating_sub(head + 1);
            let cut: String = turn.answer.chars().take(room).collect();
            picked.push(render(turn, &format!("{cut}…")));
        }
        break;
    }
    if picked.is_empty() {
        return None;
    }
    let count = picked.len();
    picked.reverse();
    Some((
        format!(
            "[参考] ほかの AI との直近のやりとり（{count} 往復）です。必要に応じて踏まえてください。\n{}",
            picked.concat()
        ),
        count,
    ))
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
            PermissionMode::AcceptEdits => "ファイルの編集だけ確認なしで許可",
            PermissionMode::Plan => "計画のみ（書き換えない）",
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
    /// 選べるモデルが分かった・変わった（v4.1.0 R-15。ACP）
    Models(ModelChoices),
    /// ログインが要り、ACP の `authenticate` で選べる方法がある（v4.1.0 R-13）
    AuthMethods(Vec<AuthMethod>),
    /// ACP の `authenticate` が通った
    Authenticated,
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

/// `--version` の 1 行目から版数（`2.1.348` など）だけを取り出す（v4.0.1）。
///
/// CLI によっては名前も入る（`2.1.348 (Claude Code)`・`GitHub Copilot CLI 1.0.126.`）。
/// 見出しには名前を別に出すので、数字で始まり `.` を含む最初の語だけを使う。見つからなければ行のまま
pub fn version_number(line: &str) -> String {
    line.split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()) && word.contains('.'))
        .unwrap_or(line.trim())
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_round_trip() {
        for kind in AgentKind::BUILTIN {
            assert_eq!(AgentKind::from_key(kind.key()), Some(kind));
            assert!(mdview_core::io::settings::is_ai_agent_key(kind.key()));
        }
        for n in 1..=custom::MAX as u8 {
            let kind = AgentKind::Custom(n);
            assert_eq!(AgentKind::from_key(kind.key()), Some(kind));
            assert!(mdview_core::io::settings::is_ai_agent_key(kind.key()));
        }
        assert_eq!(AgentKind::from_key("custom-11"), None);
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
    fn version_number_drops_the_name() {
        assert_eq!(version_number("2.1.348 (Claude Code)"), "2.1.348");
        assert_eq!(version_number("GitHub Copilot CLI 1.0.126."), "1.0.126");
        assert_eq!(version_number("v1.2.3"), "v1.2.3");
        assert_eq!(version_number(" 不明 "), "不明");
    }

    /// 決まった質問先の起動のしかた（v4.1.0 要件定義書 §0.7）
    #[test]
    fn builtin_agents_start_as_documented() {
        assert_eq!(AgentKind::Copilot.acp_args(), ["--acp", "--stdio"]);
        assert_eq!(AgentKind::Gemini.acp_args(), ["--acp"]);
        assert_eq!(AgentKind::OpenCode.acp_args(), ["acp"]);
        assert_eq!(AgentKind::Codex.program(), "codex-acp");
        assert_eq!(AgentKind::ClaudeCode.wire(), Wire::Claude);
        assert_eq!(AgentKind::Gemini.wire(), Wire::Acp);
        assert!(!AgentKind::Gemini.verified());
        assert!(AgentKind::Custom(1).install_url().is_none());
    }

    fn turn(by: &str, user: &str, answer: &str) -> Turn {
        Turn {
            by: by.into(),
            user: user.into(),
            answer: answer.into(),
        }
    }

    /// 直近のやりとりは 3 往復・4,000 字まで（v4.1.0 R-14）
    #[test]
    fn recent_exchanges_are_bounded() {
        assert_eq!(recent_exchanges(&[], SHARE_TURNS, SHARE_CHARS), None);
        let turns: Vec<Turn> = (1..=5)
            .map(|i| turn("Claude Code", &format!("問{i}"), &format!("答{i}")))
            .collect();
        let (text, count) = recent_exchanges(&turns, SHARE_TURNS, SHARE_CHARS).unwrap();
        assert_eq!(count, 3);
        assert!(!text.contains("問2") && text.contains("問3") && text.contains("答5"));
        // 古い順に並ぶ
        assert!(text.find("問3").unwrap() < text.find("問5").unwrap());
        // 字数を超えるなら古い往復から落とす
        let long = "あ".repeat(3000);
        let turns = vec![turn("A", "古い", &long), turn("B", "新しい", &long)];
        let (text, count) = recent_exchanges(&turns, SHARE_TURNS, SHARE_CHARS).unwrap();
        assert_eq!(count, 1);
        assert!(text.contains("新しい") && !text.contains("古い"));
        // 1 往復で超えるなら答えを切る
        let turns = vec![turn("A", "問", &"い".repeat(9000))];
        let (text, count) = recent_exchanges(&turns, SHARE_TURNS, SHARE_CHARS).unwrap();
        assert_eq!(count, 1);
        assert!(text.chars().count() <= SHARE_CHARS + 100, "長すぎる");
        assert!(text.contains('…'));
    }

    #[test]
    fn one_line_cuts_long_text() {
        assert_eq!(one_line("あいうえお", 3), "あいう…");
        assert_eq!(one_line(" ab ", 3), "ab");
    }
}
