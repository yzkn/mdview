//! 利用者が登録する ACP の CLI（v4.1.0 R-11）。
//!
//! 設定フォルダの `ai-agents.json` に、番号（1〜[`MAX`]）・表示名・実行ファイルの場所・引数を置く。
//! 設定ファイルに入れないのは、会話の一覧（`ai-sessions.json`）と同じ理由（v4.0.0 要件定義書 §7）。
//! **許可の確認を省くオプションを引数に入れることを、mdview は止めない**（設定画面の説明で使わないよう伝える）

use std::path::PathBuf;

/// 登録できる数
pub const MAX: usize = mdview_core::io::settings::AI_CUSTOM_MAX;

/// 登録した CLI の 1 件
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct CustomAgent {
    /// 番号（1〜[`MAX`]。質問先の鍵 `custom-<番号>`）
    pub slot: u8,
    /// 表示名
    pub name: String,
    /// 実行ファイルの場所（名前だけなら `PATH` から探す）
    pub program: String,
    /// 引数（空白で区切る。空白を含む引数は `"` で囲む）
    pub args: String,
}

impl CustomAgent {
    /// 画面に出す名前（空なら番号）
    pub fn label(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() {
            format!("登録した CLI {}", self.slot)
        } else {
            name.to_owned()
        }
    }

    /// 引数を分ける
    pub fn arg_list(&self) -> Vec<String> {
        split_args(&self.args)
    }
}

/// 空白で区切る。`"` で囲んだ所は 1 つの引数にする（`"` 自体は外す）
pub fn split_args(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for ch in text.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(current);
    }
    out
}

/// 空いている最小の番号
pub fn free_slot(agents: &[CustomAgent]) -> Option<u8> {
    (1..=MAX as u8).find(|slot| !agents.iter().any(|a| a.slot == *slot))
}

/// 読み込んだ一覧を整える（番号が範囲外・重複するものを捨て、番号順に並べる）
pub fn normalize(mut agents: Vec<CustomAgent>) -> Vec<CustomAgent> {
    agents.retain(|a| (1..=MAX as u8).contains(&a.slot));
    agents.sort_by_key(|a| a.slot);
    agents.dedup_by_key(|a| a.slot);
    agents
}

/// 置き場（設定フォルダの中）
fn path() -> Option<PathBuf> {
    mdview_core::io::settings::settings_path()?
        .parent()
        .map(|dir| dir.join("ai-agents.json"))
}

pub fn load() -> Vec<CustomAgent> {
    if cfg!(test) {
        return Vec::new();
    }
    path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .map(normalize)
        .unwrap_or_default()
}

pub fn save(agents: &[CustomAgent]) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let path = path().ok_or("設定フォルダーが見つかりません")?;
    let text = serde_json::to_string_pretty(agents).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_split_on_spaces_and_quotes() {
        assert_eq!(split_args("acp --model x"), ["acp", "--model", "x"]);
        assert_eq!(split_args(r#" a "b c"  d"#), ["a", "b c", "d"]);
        assert_eq!(split_args(r#""""#), [""]);
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn slots_are_kept_in_range() {
        let agent = |slot| CustomAgent {
            slot,
            ..CustomAgent::default()
        };
        let agents = normalize(vec![agent(3), agent(0), agent(11), agent(1), agent(3)]);
        assert_eq!(agents.iter().map(|a| a.slot).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(free_slot(&agents), Some(2));
        let full: Vec<_> = (1..=MAX as u8).map(agent).collect();
        assert_eq!(free_slot(&full), None);
        assert_eq!(agent(2).label(), "登録した CLI 2");
    }
}
