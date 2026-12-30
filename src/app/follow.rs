//! 末尾への追従（v5.2.0 R-08）。外で追記されるたびに、文書の末尾を見せる。
//!
//! - **末尾へ送るのは描画の部品**（[`FollowEnd`]）。画面の高さと、折り返した段の数を知っているのは部品だけ
//! - 利用者が上へ動かしたら休む。**動かした画面が末尾まで戻ったら**再開する（分割のもう片方は見ない。
//!   もう片方は同期で動いただけで、短ければいつも末尾が見えている）
//! - ウィンドウごとに持ち、設定ファイルには残さない。別の文書を開いたら切る

use super::{notice, App};
use crate::render::FollowEnd;
use iced::Task;

/// どちらの画面か
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Editor,
    Preview,
}

/// 追従の状態
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Follow {
    #[default]
    Off,
    On,
    /// 上へ動かしたので休んでいる（動かした画面）
    Paused(Pane),
}

impl App {
    /// 「末尾に追従」を切り替える
    pub(super) fn toggle_follow(&mut self) -> Task<super::Message> {
        if self.follow != Follow::Off {
            self.follow = Follow::Off;
            return Task::none();
        }
        let refusal = if self.meta.truncated.is_some() {
            Some("先頭だけを開いているため、末尾に追従できません")
        } else if self.meta.path.is_none() {
            Some("保存先のない文書では、末尾に追従できません。先に保存してください")
        } else {
            None
        };
        if let Some(reason) = refusal {
            self.notice = Some(notice::Notice::plain(reason.to_owned()));
            return Task::none();
        }
        self.follow = Follow::On;
        // もう気付いている変更は、答えを待たずに反映する
        if self.watch.changed && !self.meta.dirty {
            return self.reload_external(true);
        }
        Task::none()
    }

    /// 部品に頼むこと
    pub(super) fn follow_of(&self, pane: Pane) -> FollowEnd {
        // 比べる画面の面は、追従の相手ではない
        if self.diff_screen.is_some() || self.merge_screen.is_some() {
            return FollowEnd::Off;
        }
        match self.follow {
            Follow::Off => FollowEnd::Off,
            Follow::On => FollowEnd::Keep,
            Follow::Paused(paused) if paused == pane => FollowEnd::Watch,
            Follow::Paused(_) => FollowEnd::Off,
        }
    }

    /// 利用者が動かした。`up` なら上へ動いた
    pub(super) fn follow_scrolled(&mut self, pane: Pane, up: bool) {
        if self.diff_own {
            return;
        }
        match self.follow {
            Follow::On if up => self.follow = Follow::Paused(pane),
            // 休んでいる間は、最後に動かした画面の末尾を見る
            Follow::Paused(_) => self.follow = Follow::Paused(pane),
            _ => {}
        }
    }

    /// 休んでいる画面が、末尾まで戻った
    pub(super) fn follow_resumed(&mut self, pane: Pane) {
        if self.follow == Follow::Paused(pane) {
            self.follow = Follow::On;
        }
    }

    /// ステータスバーの印
    pub(super) fn follow_flag(&self) -> Option<&'static str> {
        match self.follow {
            Follow::Off => None,
            Follow::On => Some("末尾に追従"),
            Follow::Paused(_) => Some("追従を休止中"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DocumentMeta, Message};
    use super::*;
    use crate::render::{Action, PreviewAction};

    fn app() -> App {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        let text: String = (0..200).map(|n| format!("行 {n}\n\n")).collect();
        app.replace_document(
            text,
            DocumentMeta {
                path: Some("log.md".into()),
                ..DocumentMeta::untitled()
            },
        );
        app
    }

    fn follow_end(app: &mut App, line: usize) {
        let _ = app.update(Message::Editor(Action::FollowEnd { top: (line, 0) }));
    }

    /// 上へ動かすと休み、末尾まで戻ると再開する
    #[test]
    fn scrolling_up_pauses_until_the_end_comes_back() {
        let mut app = app();
        let _ = app.toggle_follow();
        assert_eq!(app.follow_of(Pane::Editor), FollowEnd::Keep);
        follow_end(&mut app, 380);
        assert_eq!(app.editor.top_line, 380);
        // 下へは休まない
        let scroll = |app: &mut App, lines| {
            let _ = app.update(Message::Editor(Action::Scrolled {
                lines,
                max_top_line: 400,
            }));
        };
        scroll(&mut app, -2.0);
        assert_eq!(app.follow, Follow::On);
        scroll(&mut app, 5.0);
        assert_eq!(app.follow, Follow::Paused(Pane::Editor));
        let top = app.editor.top_line;
        follow_end(&mut app, 390);
        assert_eq!(app.editor.top_line, top, "休んでいる間は動かさない");
        assert_eq!(app.follow_of(Pane::Editor), FollowEnd::Watch);
        assert_eq!(app.follow_of(Pane::Preview), FollowEnd::Off);
        // もう片方の画面の末尾では再開しない
        let _ = app.update(Message::Preview(PreviewAction::EndShown));
        assert_eq!(app.follow, Follow::Paused(Pane::Editor));
        let _ = app.update(Message::Editor(Action::EndShown));
        assert_eq!(app.follow, Follow::On);
        // プレビューでも同じ
        let _ = app.update(Message::Preview(PreviewAction::FollowEnd(500.0)));
        let _ = app.update(Message::Preview(PreviewAction::Scrolled(-50.0)));
        assert_eq!(app.follow, Follow::Paused(Pane::Preview));
    }

    /// 編集・別の文書で切れる。外の変更の反映では切れない
    #[test]
    fn editing_turns_it_off() {
        let mut app = app();
        let _ = app.toggle_follow();
        let at = app.document.text().len_bytes();
        assert!(app.apply_outside(vec![crate::document::history::Edit {
            at,
            removed: String::new(),
            inserted: "追記\n".to_owned(),
        }]));
        assert_eq!(app.follow, Follow::On);
        app.insert("x");
        assert_eq!(app.follow, Follow::Off);
        let _ = app.toggle_follow();
        app.replace_document("別\n".to_owned(), DocumentMeta::untitled());
        assert_eq!(app.follow, Follow::Off);
        let _ = app.toggle_follow();
        assert_eq!(app.follow, Follow::Off, "保存先が無い");
        assert!(app.notice.is_some());
    }

    /// 自動の再読み込みがオフでも、追従している間は読み直す
    #[test]
    fn following_reloads_whatever_the_setting_is() {
        let mut app = app();
        app.settings.reload_unmodified = false;
        app.settings.watch_external = false;
        let stamp = |len| crate::io::FileStamp {
            len,
            modified: None,
        };
        app.watch.known = Some(stamp(1));
        let generation = app.watch.generation;
        let _ = app.toggle_follow();
        let _ = app.external_checked(generation, Some(stamp(2)));
        assert!(app.watch.loading && !app.watch.changed);
    }
}
