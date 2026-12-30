//! 編集に合わせて位置をずらす（v3.4.0）。**1 つの編集ぶん**を受ける。`apply_edits` の並びのまま順に当てる
//!
//! 位置はバイトで持つ。行で持つと、行の途中への改行の挿入で、どちらの行に付くかが決められない

use crate::document::history::Edit;

/// 1 点をずらす。**消した範囲の中にあったら `None`**（消えた）。
///
/// 編集の始まりちょうどの点は動かさない（前に入れた文字の後ろへは付いていかない）
pub(in crate::app) fn byte(at: usize, edit: &Edit) -> Option<usize> {
    let removed_end = edit.at + edit.removed.len();
    if at <= edit.at {
        return Some(at);
    }
    if at < removed_end {
        return None;
    }
    Some(at - edit.removed.len() + edit.inserted.len())
}

/// 行の頭に付けた印（R-12 のブックマーク）をずらす。**改行ごと消した行の印は消す**。
///
/// 行の頭へ改行を含む文字を入れたら、行の中身と一緒に下がる（Enter で行を押し下げたとき）
pub(in crate::app) fn line_mark(at: usize, edit: &Edit) -> Option<usize> {
    let removed_end = edit.at + edit.removed.len();
    if at < edit.at {
        return Some(at);
    }
    if at == edit.at && edit.removed.is_empty() {
        return Some(if edit.inserted.contains('\n') {
            at + edit.inserted.len()
        } else {
            at
        });
    }
    if at < removed_end {
        return (!edit.removed.contains('\n')).then_some(edit.at);
    }
    Some(at - edit.removed.len() + edit.inserted.len())
}

/// 範囲をずらす（R-03 の検索の範囲）。**端が消えても縮めて残す**。中身がすべて消えたら `None`
pub(super) fn range(range: std::ops::Range<usize>, edit: &Edit) -> Option<std::ops::Range<usize>> {
    let removed_end = edit.at + edit.removed.len();
    let grow = edit.inserted.len() as isize - edit.removed.len() as isize;
    let point = |at: usize, end: bool| -> usize {
        if at < edit.at || (at == edit.at && !end) {
            at
        } else if at >= removed_end {
            (at as isize + grow) as usize
        } else if end {
            // 範囲の終わりが消した所の中: 入れた文字の終わりへ
            edit.at + edit.inserted.len()
        } else {
            edit.at
        }
    };
    let start = point(range.start, false);
    let end = point(range.end, true).max(start);
    (end > start).then_some(start..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_before_the_edit_stays() {
        assert_eq!(byte(3, &Edit::new(5, "", "xx")), Some(3));
        assert_eq!(byte(5, &Edit::new(5, "", "xx")), Some(5));
    }

    #[test]
    fn a_point_after_the_edit_moves() {
        assert_eq!(byte(8, &Edit::new(5, "ab", "xyz")), Some(9));
    }

    #[test]
    fn a_point_inside_the_removed_text_is_gone() {
        assert_eq!(byte(6, &Edit::new(5, "abc", "")), None);
    }

    /// 行の頭で Enter を押すと、印は行の中身と一緒に下がる。行を消せば印も消える
    #[test]
    fn a_line_mark_follows_its_line() {
        assert_eq!(line_mark(4, &Edit::new(4, "", "\n")), Some(5));
        assert_eq!(line_mark(4, &Edit::new(4, "", "x")), Some(4));
        assert_eq!(line_mark(4, &Edit::new(4, "abc\n", "")), None);
        assert_eq!(line_mark(4, &Edit::new(4, "ab", "")), Some(4));
        assert_eq!(line_mark(8, &Edit::new(0, "", "zz")), Some(10));
    }

    #[test]
    fn a_range_grows_when_typing_inside() {
        assert_eq!(range(2..6, &Edit::new(4, "", "zz")), Some(2..8));
    }

    /// 終わりちょうどに打った文字は範囲に入れる（範囲の末尾に書き足せる）
    #[test]
    fn typing_at_the_end_extends_the_range() {
        assert_eq!(range(2..6, &Edit::new(6, "", "z")), Some(2..7));
    }

    #[test]
    fn a_range_that_loses_everything_is_gone() {
        assert_eq!(range(2..6, &Edit::new(1, "abcdefg", "")), None);
    }

    #[test]
    fn a_range_shrinks_when_its_end_is_removed() {
        assert_eq!(range(2..6, &Edit::new(4, "abcd", "")), Some(2..4));
    }
}
