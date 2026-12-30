//! 外で変わったファイルの読み直し（v5.0.0 R-03）。今の本文との差分を、編集の並びにする。
//!
//! **本文を丸ごと差し替えない。** 変わった所だけの編集にすると、元に戻す履歴・ブックマーク・
//! 折りたたみ・キャレットを、ふだんの編集と同じ仕組みで保てる。

use std::time::Duration;

use super::{changed_span, lines, Diff, Options};
use crate::document::history::Edit;

/// 編集の数の上限。**超えたら 1 つの置き換えにまとめる**（当てる処理と位置のずらしが編集の数だけ掛かる）
const MAX_EDITS: usize = 2000;

/// `old` を `new` にする編集。**後ろから当てる並び**で返す（位置はどれも `old` のバイト位置）。
///
/// 行の数が同じかたまりは 1 行ずつの編集にする（行に付けた印が残る）。計算が `limit` を超えたら、
/// 変わった範囲を 1 つの置き換えにする（印は消えるが、元に戻す履歴は残る）
pub fn reload_edits(old: &str, new: &str, limit: Duration) -> Vec<Edit> {
    if old == new {
        return Vec::new();
    }
    let (start, old_end, new_end) = changed_span(old, new);
    let whole = || vec![Edit::new(start, &old[start..old_end], &new[start..new_end])];
    // 前後の同じ所は比べない。行の境目まで広げる（同じ所なので、広げる量は両方で等しい）
    let head = old[..start].rfind('\n').map_or(0, |at| at + 1);
    let tail = old[old_end..]
        .find('\n')
        .map_or(old.len() - old_end, |at| at + 1);
    let (old_part, new_part) = (&old[head..old_end + tail], &new[head..new_end + tail]);

    let diff = Diff::compute_within(old_part, new_part, Options::default(), limit);
    if diff.approximate {
        return whole();
    }
    let (old_lines, new_lines) = (lines(old_part), lines(new_part));
    let mut at = head;
    let mut old_line = 0;
    let mut edits = Vec::new();
    for block in diff.changes() {
        let (left, right) = (block.left().clone(), block.right().clone());
        at += old_lines[old_line..left.start]
            .iter()
            .map(|line| line.len())
            .sum::<usize>();
        old_line = left.end;
        if left.len() == right.len() {
            for (before, after) in old_lines[left].iter().zip(&new_lines[right]) {
                push(&mut edits, at, before, after);
                at += before.len();
            }
        } else {
            let (before, after) = (old_lines[left].concat(), new_lines[right].concat());
            push(&mut edits, at, &before, &after);
            at += before.len();
        }
        if edits.len() > MAX_EDITS {
            return whole();
        }
    }
    edits.reverse();
    edits
}

/// 同じ頭と尻を除いて積む
fn push(edits: &mut Vec<Edit>, at: usize, before: &str, after: &str) {
    if before == after {
        return;
    }
    let (start, before_end, after_end) = changed_span(before, after);
    edits.push(Edit::new(
        at + start,
        &before[start..before_end],
        &after[start..after_end],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(5);

    fn apply(old: &str, edits: &[Edit]) -> String {
        let mut text = old.to_owned();
        for edit in edits {
            let range = edit.at..edit.at + edit.removed.len();
            assert_eq!(&text[range.clone()], edit.removed, "消す文字が合わない");
            text.replace_range(range, &edit.inserted);
        }
        text
    }

    #[test]
    fn the_edits_turn_the_old_text_into_the_new() {
        let cases = [
            ("", "a\n"),
            ("a\n", ""),
            ("a", "a\nb"),
            ("a\nb\nc\n", "a\nc\n"),
            ("a\nb\nc\n", "x\na\nb\nc\ny\n"),
            ("一\n二\n三\n四\n", "一\n二の二\n三\n五\n四\n"),
            ("あ\n", "い\n"),
            ("a\na\na\n", "a\na\n"),
            ("a\nb", "a\nb\n"),
            ("1\n2\n3\n4\n5\n6\n", "0\n2\n3x\n5\n6\n7\n8"),
        ];
        for (old, new) in cases {
            let edits = reload_edits(old, new, LIMIT);
            assert_eq!(apply(old, &edits), new, "{old:?} → {new:?}: {edits:?}");
            assert!(
                edits
                    .windows(2)
                    .all(|pair| pair[1].at + pair[1].removed.len() <= pair[0].at),
                "後ろから並んでいない: {edits:?}"
            );
        }
        assert!(reload_edits("a\n", "a\n", LIMIT).is_empty());
    }

    /// 離れた 2 か所の変更は、間の行に触れない
    #[test]
    fn unchanged_lines_between_changes_are_not_touched() {
        let edits = reload_edits("a\nb\nc\nd\ne\n", "A\nb\nc\nd\nE\n", LIMIT);
        assert_eq!(edits, [Edit::new(8, "e", "E"), Edit::new(0, "a", "A")]);
    }

    /// 末尾への追記は、挿入 1 つになる
    #[test]
    fn appending_is_one_insertion() {
        assert_eq!(
            reload_edits("a\nb\n", "a\nb\nc\nd\n", LIMIT),
            [Edit::new(4, "", "c\nd\n")]
        );
    }

    /// 時間切れなら、1 つの置き換えにまとめる（結果は同じ）
    #[test]
    fn running_out_of_time_falls_back_to_one_edit() {
        let old: String = (0..400).map(|n| format!("{n}\n")).collect();
        let new: String = (0..400).map(|n| format!("{}\n", n * 7 % 401)).collect();
        let edits = reload_edits(&old, &new, Duration::ZERO);
        assert_eq!(edits.len(), 1);
        assert_eq!(apply(&old, &edits), new);
    }
}
