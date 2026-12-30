//! クイックメモの保存（v5.2.0 R-12）。
//!
//! 1 つのメモを 1 つの新しいファイルにする。**既存のファイルは上書きしない**（同じ名前があれば番号を付ける）

use std::io::Write;
use std::path::{Path, PathBuf};

use super::FileFormat;

/// ファイル名に使う字の数の上限（拡張子を除く）
const NAME_MAX: usize = 60;

/// メモの退避先（異常終了したときに戻す）。編集中の文書の退避とは分ける
pub fn draft_dir() -> PathBuf {
    super::recover::folder().join("memo")
}

/// 最初の行からファイル名（拡張子を除く）を作る。見出しの記号と、使えない字は除く。
/// 残る字が無ければ `fallback`（日時）
pub fn file_stem(text: &str, fallback: &str) -> String {
    let first = text.lines().next().unwrap_or_default().trim();
    let title = match first.trim_start_matches('#') {
        rest if rest.starts_with([' ', '\t']) => rest,
        _ => first,
    };
    let kept: String = title
        .chars()
        .filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c))
        .take(NAME_MAX)
        .collect();
    // Windows は名前の終わりの `.` と空白を落とす。先頭の `.` は隠しファイルになる
    let kept = kept
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    if kept.is_empty() {
        return fallback.to_owned();
    }
    if reserved(kept) {
        return format!("_{kept}");
    }
    kept.to_owned()
}

/// Windows がファイル名として使わせない名前（`CON`・`COM1` など。拡張子が付いても使えない）
fn reserved(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let numbered = |prefix: &str| {
        base.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit())
    };
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

/// 新しいファイルに保存し、その場所を返す
pub fn save_new(dir: &Path, text: &str, now: &str) -> Result<PathBuf, String> {
    let mut body = text.replace("\r\n", "\n");
    if !body.ends_with('\n') {
        body.push('\n');
    }
    let bytes = super::encode_for_save(&body, &FileFormat::for_new_document())
        .map_err(|error| error.to_string())?;
    let stem = file_stem(text, now);
    let fail = |path: &Path, error: std::io::Error| {
        format!("{} に保存できません: {error}", path.display())
    };
    for number in 1..10_000 {
        let name = if number == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem} ({number}).md")
        };
        let path = dir.join(name);
        // **有る無しを見てから書かない**（間に作られると上書きになる）。無いときだけ作れる開き方にする
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                return match file.write_all(&bytes).and_then(|()| file.sync_all()) {
                    Ok(()) => Ok(path),
                    Err(error) => {
                        // 自分で作った書きかけだけを消す
                        drop(file);
                        let _ = std::fs::remove_file(&path);
                        Err(fail(&path, error))
                    }
                };
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            // 同じ名前のフォルダーがあると、Windows は「アクセスが拒否されました」を返す
            Err(_) if path.is_dir() => {}
            Err(error) => return Err(fail(&path, error)),
        }
    }
    Err(format!(
        "{} に同じ名前のファイルが多すぎます",
        dir.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_first_line() {
        let stem = |text| file_stem(text, "2026-12-28 1530");
        assert_eq!(stem("買い物\n牛乳"), "買い物");
        assert_eq!(stem("## 会議: 10/3 <案>\n"), "会議 103 案");
        assert_eq!(stem("#タグ"), "#タグ");
        assert_eq!(stem("\n2 行目"), "2026-12-28 1530");
        assert_eq!(stem("..\\..\\a"), "a");
        assert_eq!(stem("???"), "2026-12-28 1530");
        assert_eq!(stem("con"), "_con");
        assert_eq!(stem("COM1.txt"), "_COM1.txt");
        assert_eq!(stem("終わり. . "), "終わり");
        assert_eq!(stem(&"あ".repeat(200)).chars().count(), NAME_MAX);
    }

    #[test]
    fn existing_files_are_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("mdview-memo-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("件名.md"), "前からある").unwrap();
        std::fs::create_dir(dir.join("件名 (2).md")).unwrap();
        let saved = save_new(&dir, "件名\r\n本文", "x").unwrap();
        assert_eq!(saved, dir.join("件名 (3).md"));
        assert_eq!(
            std::fs::read_to_string(dir.join("件名.md")).unwrap(),
            "前からある"
        );
        let text = std::fs::read_to_string(&saved).unwrap();
        assert_eq!(text.trim_start_matches('\u{feff}'), "件名\n本文\n");
        assert!(save_new(&dir.join("無い"), "a", "x").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
