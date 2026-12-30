//! 保存したキーボードマクロ（v3.5.1）。
//!
//! 記録した手は、アプリ側で 1 手ずつ文字にしたもの（`steps`）で持つ。ここでは設定ファイルへの読み書きだけを扱う。
//! 1 つを 1 行（`macro_<番号> = "タイトル|説明|記録日時|手|手|…"`）に書く。区切りと引用符はスニペットと同じ方法で逃がす。

use super::snippet::{escape, unescape};

/// 保存したマクロ 1 つ
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SavedMacro {
    pub title: String,
    pub description: String,
    /// 記録した日時（`2026-12-07 14:05` の形。表示に使うだけ）
    pub recorded: String,
    /// 手（アプリ側の形。1 手 1 つ）
    pub steps: Vec<String>,
}

/// 覚えておくマクロの数の上限（古いものから落とす）
pub const MACRO_MAX: usize = 50;

/// 設定ファイルに書く行（無ければ何も書かない）
pub fn to_lines(macros: &[SavedMacro]) -> String {
    let mut out = String::new();
    for (index, saved) in macros.iter().enumerate() {
        let mut fields = vec![
            escape(&saved.title),
            escape(&saved.description),
            escape(&saved.recorded),
        ];
        fields.extend(saved.steps.iter().map(|step| escape(step)));
        out.push_str(&format!("macro_{index} = \"{}\"\n", fields.join("|")));
    }
    out
}

/// 設定ファイルの 1 行を取り込む。**`macro_<番号>` でなければ `false`**
pub fn read_line(macros: &mut Vec<(usize, SavedMacro)>, key: &str, value: &str) -> bool {
    let Some(index) = key
        .strip_prefix("macro_")
        .and_then(|rest| rest.parse::<usize>().ok())
    else {
        return false;
    };
    let mut parts = value.split('|').map(unescape);
    if let (Some(title), Some(description), Some(recorded)) =
        (parts.next(), parts.next(), parts.next())
    {
        let steps: Vec<String> = parts.collect();
        if !steps.is_empty() {
            macros.push((
                index,
                SavedMacro {
                    title,
                    description,
                    recorded,
                    steps,
                },
            ));
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 区切り・引用符・改行を含んでも、書いて読めば元に戻る
    #[test]
    fn macros_round_trip() {
        let saved = vec![
            SavedMacro {
                title: "表の|整形".to_owned(),
                description: "\"引用\"\n2 行目".to_owned(),
                recorded: "2026-12-07 14:05".to_owned(),
                steps: vec!["insert:a|b".to_owned(), "key:backspace".to_owned()],
            },
            SavedMacro {
                title: String::new(),
                description: String::new(),
                recorded: "2026-12-07 14:06".to_owned(),
                steps: vec!["command:duplicate_line".to_owned()],
            },
        ];
        let text = to_lines(&saved);
        let mut read = Vec::new();
        for line in text.lines() {
            let (key, value) = line.split_once('=').unwrap();
            assert!(read_line(
                &mut read,
                key.trim(),
                value.trim().trim_matches('"')
            ));
        }
        read.sort_by_key(|(index, _)| *index);
        let read: Vec<SavedMacro> = read.into_iter().map(|(_, m)| m).collect();
        assert_eq!(read, saved);
        assert!(!read_line(&mut Vec::new(), "macro_max", "1"));
    }
}
