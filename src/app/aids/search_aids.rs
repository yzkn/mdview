//! 検索の手助け（v3.4.0）: 選んだ範囲の中で探す（R-03）・検索と置換の履歴（R-04）・一致の一覧（R-16）。
//!
//! 範囲は `SearchState::scope` が持つ（一致を受け取るときに絞る・すべて置換を範囲の中だけにする）。
//! 履歴は設定ファイルに残す（`search_history` / `replace_history`）

use iced::Task;

use super::super::App;
use super::Aid;
use crate::io::settings::HISTORY_LIMIT;
use crate::render::Message;

/// 置換欄の id（R-04。↑ / ↓ をどちらの欄で押したか聞くため）
pub(in crate::app) fn replace_input_id() -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::new("replace-input")
}

/// 履歴の頭へ足す（同じものは前から外す。古いものから捨てる）
pub(super) fn remember(history: &mut Vec<String>, entry: &str) -> bool {
    if entry.is_empty() || history.first().is_some_and(|first| first == entry) {
        return false;
    }
    history.retain(|item| item != entry);
    history.insert(0, entry.to_owned());
    history.truncate(HISTORY_LIMIT);
    true
}

/// 一致の一覧に出す数（R-16）
const MATCH_LIST_LIMIT: usize = 1000;
/// 一覧に出す行の中身の長さ（字）
const MATCH_LINE_CHARS: usize = 160;

impl App {
    /// 一致の一覧の何番目かを押した（R-16）。その一致へ飛ぶ
    pub(super) fn pick_match(&mut self, index: usize) {
        if index < self.search.matches.len() {
            self.search.current = index;
            self.jump_to_match();
        }
    }

    /// 一致の一覧（R-16）。**出していないか、一致が無ければ `None`**
    pub(in crate::app) fn match_list_view(&self) -> Option<iced::Element<'_, Message>> {
        use iced::widget::{button, column, scrollable, text};
        if !self.aids.match_list || self.search.matches.is_empty() {
            return None;
        }
        let rope = self.document.text();
        let len = rope.len_bytes();
        let mut rows = column![].spacing(0);
        for (index, found) in self
            .search
            .matches
            .iter()
            .take(MATCH_LIST_LIMIT)
            .enumerate()
        {
            let line = rope.byte_to_line(found.start.min(len));
            let content: String = rope
                .line(line)
                .chars()
                .filter(|ch| *ch != '\n' && *ch != '\r')
                .take(MATCH_LINE_CHARS)
                .collect();
            let label = format!("{:>6}  {}", line + 1, content.trim_start());
            let current = index == self.search.current;
            rows = rows.push(
                button(text(label).size(12).font(self.editor_font()))
                    .padding([1, 6])
                    .width(iced::Length::Fill)
                    .style(if current {
                        button::secondary
                    } else {
                        button::text
                    })
                    .on_press(Message::Aid(Aid::MatchPick(index))),
            );
        }
        let more = self.search.matches.len().saturating_sub(MATCH_LIST_LIMIT);
        let mut list = column![scrollable(rows).height(iced::Length::Fixed(180.0))].spacing(2);
        if more > 0 || self.search.truncated {
            list = list.push(
                text(format!(
                    "ほか {more} 件以上（先頭の {MATCH_LIST_LIMIT} 件まで表示します）"
                ))
                .size(11),
            );
        }
        Some(list.into())
    }

    /// 選んだ範囲の中で探すかを切り替える（R-03）。**選んでいなければ入れられない**
    pub(super) fn toggle_search_scope(&mut self) -> Task<Message> {
        if self.search.scope.take().is_none() {
            let Some(range) = self.selected() else {
                self.notice = Some(super::super::notice::Notice::plain(
                    "選択範囲内を検索するには、先に範囲を選択してください".to_owned(),
                ));
                return Task::none();
            };
            self.search.scope = Some(range);
        }
        if self.search.open {
            self.run_search_with(false)
        } else {
            Task::none()
        }
    }

    /// 探した語を履歴に残す（R-04。次へ・前へ・Enter で決めたとき）
    pub(in crate::app) fn remember_search(&mut self) {
        let query = self.search.query.clone();
        if remember(&mut self.settings.search_history, &query) {
            self.touch_settings();
        }
        self.aids.history_at = None;
    }

    /// 置換後の文字を履歴に残す（R-04）
    pub(in crate::app) fn remember_replacement(&mut self) {
        let replacement = self.search.replacement.clone();
        if remember(&mut self.settings.replace_history, &replacement) {
            self.touch_settings();
        }
        self.aids.history_at = None;
    }

    /// 打ち直したら、履歴をたどるのは頭からやり直す
    pub(in crate::app) fn reset_history_cursor(&mut self) {
        self.aids.history_at = None;
    }

    /// ↑ / ↓ を押した。**焦点のある欄を聞いてから**たどる
    pub(super) fn history_key(&mut self, older: bool) -> Task<Message> {
        if !self.search.open || !self.search_focused {
            return Task::none();
        }
        if self.automation {
            // 試験の口には焦点の欄が無い。検索欄として扱う
            return self.update(Message::Aid(Aid::History {
                replace: false,
                older,
            }));
        }
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::is_focused(
            replace_input_id(),
        ))
        .map(move |replace| Message::Aid(Aid::History { replace, older }))
    }

    /// 履歴をたどる（`older` なら古いほうへ）。**いちばん新しいものより先へ戻ると、空の欄に戻る**。
    /// 欄が複数行なら ↑ / ↓ は欄の中を動くので、たどらない（v3.5.1）。たどったら `true`
    pub(super) fn step_history(&mut self, replace: bool, older: bool) -> bool {
        let current = if replace {
            &self.search.replacement
        } else {
            &self.search.query
        };
        if current.contains('\n') {
            return false;
        }
        let history = if replace {
            &self.settings.replace_history
        } else {
            &self.settings.search_history
        };
        if history.is_empty() {
            return false;
        }
        let at = match (self.aids.history_at, older) {
            (Some((field, index)), true) if field == replace => {
                Some((index + 1).min(history.len() - 1))
            }
            (Some((field, index)), false) if field == replace => index.checked_sub(1),
            (_, true) => Some(0),
            (_, false) => return false,
        };
        let value = at.map_or_else(String::new, |index| history[index].clone());
        self.aids.history_at = at.map(|index| (replace, index));
        if replace {
            self.search.replacement = value;
        } else {
            self.search.query = value;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_entry_goes_to_the_top() {
        let mut history = vec!["b".to_owned(), "a".to_owned()];
        assert!(remember(&mut history, "a"));
        assert_eq!(history, ["a", "b"]);
        assert!(!remember(&mut history, "a"), "同じものを続けて積んだ");
        assert!(!remember(&mut history, ""), "空を積んだ");
    }

    #[test]
    fn old_entries_are_dropped() {
        let mut history: Vec<String> = (0..HISTORY_LIMIT).map(|i| i.to_string()).collect();
        remember(&mut history, "new");
        assert_eq!(history.len(), HISTORY_LIMIT);
        assert_eq!(history[0], "new");
    }
}
