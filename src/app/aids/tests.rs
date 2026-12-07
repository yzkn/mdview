//! 編集の手助けを App ごと動かす試験（v3.4.0）。打鍵はエディタの知らせ（`Message::Editor`）で流す

use super::super::App;
use super::{Aid, AidCommand};
use crate::document::Document;
use crate::render::{Action, Message};

fn app_with(text: &str) -> App {
    let mut app = App::new().0;
    app.document = Document::from_text(text.to_owned());
    app
}

fn text(app: &App) -> String {
    app.document.text().to_string()
}

fn typed(app: &mut App, what: &str) {
    let _ = app.update(Message::Editor(Action::Insert(what.to_owned())));
}

fn run(app: &mut App, command: AidCommand) {
    let _ = app.update(Message::Aid(Aid::Run(command)));
}

/// 括弧を打つと閉じが入り、閉じを打つと飛ばす。空の組で後退すると両方が消える（R-06）
#[test]
fn brackets_close_and_skip_and_vanish_together() {
    let mut app = app_with("");
    typed(&mut app, "(");
    assert_eq!(text(&app), "()");
    assert_eq!(app.caret_byte(), 1);
    typed(&mut app, ")");
    assert_eq!(text(&app), "()", "閉じを打ったら飛ばさずに足した");
    assert_eq!(app.caret_byte(), 2);

    let mut app = app_with("");
    typed(&mut app, "「");
    assert_eq!(text(&app), "「」");
    let _ = app.update(Message::Editor(Action::Backspace));
    assert_eq!(text(&app), "", "空の組が残った");
}

/// 選んでいれば囲み、囲んだ中を選んだままにする。1 回の取り消しで戻る（R-06）
#[test]
fn a_selection_is_wrapped() {
    let mut app = app_with("abc");
    app.editor.anchor = Some(0);
    app.editor.extend_caret(0, 3);
    typed(&mut app, "[");
    assert_eq!(text(&app), "[abc]");
    assert_eq!(app.selected(), Some(1..4));
    let _ = app.update(Message::Undo);
    assert_eq!(text(&app), "abc");
}

/// 設定で切れば閉じない
#[test]
fn auto_close_can_be_turned_off() {
    let mut app = app_with("");
    app.settings.auto_close = false;
    typed(&mut app, "(");
    assert_eq!(text(&app), "(");
}

/// 行を上へ動かし、1 回の取り消しで戻る（R-07）
#[test]
fn a_line_moves_up_and_back() {
    let mut app = app_with("a\nb\nc");
    app.editor.place_caret(1, 1);
    run(&mut app, AidCommand::MoveLineUp);
    assert_eq!(text(&app), "b\na\nc");
    assert_eq!((app.editor.cursor_line, app.editor.cursor_column), (0, 1));
    let _ = app.update(Message::Undo);
    assert_eq!(text(&app), "a\nb\nc");
}

/// 選んだ行をまとめて下へ動かし、選択を保つ（R-07）
#[test]
fn selected_lines_move_down_with_the_selection() {
    let mut app = app_with("a\nb\nc\n");
    app.editor.anchor = Some(0);
    app.editor.extend_caret(1, 1);
    run(&mut app, AidCommand::MoveLineDown);
    assert_eq!(text(&app), "c\na\nb\n");
    assert_eq!(app.selected(), Some(2..5));
}

/// 選んだ文字を後ろへ落とすと動く。範囲の中なら何もしない（R-11）
#[test]
fn a_dragged_selection_moves() {
    let mut app = app_with("abc def");
    app.editor.anchor = Some(0);
    app.editor.extend_caret(0, 3);
    let _ = app.update(Message::Editor(Action::DragMove {
        line: 0,
        column: 2,
        copy: false,
    }));
    assert_eq!(text(&app), "abc def", "範囲の中へ落として動いた");
    let _ = app.update(Message::Editor(Action::DragMove {
        line: 0,
        column: 7,
        copy: false,
    }));
    assert_eq!(text(&app), " defabc");
    assert_eq!(app.selected(), Some(4..7));
    let _ = app.update(Message::Undo);
    assert_eq!(text(&app), "abc def", "1 回の取り消しで戻らない");
}

/// `Ctrl` を押していれば写す（R-11）
#[test]
fn a_dragged_selection_is_copied_with_ctrl() {
    let mut app = app_with("ab cd");
    app.editor.anchor = Some(0);
    app.editor.extend_caret(0, 2);
    let _ = app.update(Message::Editor(Action::DragMove {
        line: 0,
        column: 5,
        copy: true,
    }));
    assert_eq!(text(&app), "ab cdab");
}

/// 選んだ字数と行数（R-08）
#[test]
fn the_selection_size_counts_characters_and_lines() {
    let mut app = app_with("あい\nう\n");
    assert_eq!(app.selection_size(), None);
    app.editor.anchor = Some(0);
    app.editor.extend_caret(1, 1);
    assert_eq!(app.selection_size(), Some((4, 2)));
    // 終わりが行頭なら、その行は数えない
    app.editor.extend_caret(1, 0);
    assert_eq!(app.selection_size(), Some((3, 1)));
}

/// 語の続きを候補に出し、Tab で入れる（R-05）
#[test]
fn a_word_is_completed() {
    let mut app = app_with("apple banana ap");
    app.editor.place_caret(0, 15);
    run(&mut app, AidCommand::WordComplete);
    let labels: Vec<String> = app
        .completion
        .as_ref()
        .map(|completion| {
            completion
                .suggestion
                .items
                .iter()
                .map(|item| item.label.clone())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(labels, ["apple"]);
    let _ = app.update(Message::Editor(Action::Tab { shift: false }));
    assert_eq!(text(&app), "apple banana apple");
    assert!(app.completion.is_none());
}

/// 候補を出したまま打ち進めると絞り直し、語の外へ出ると閉じる（R-05）
#[test]
fn word_candidates_follow_typing() {
    let mut app = app_with("apple apricot a");
    app.editor.place_caret(0, 15);
    run(&mut app, AidCommand::WordComplete);
    assert_eq!(
        app.completion.as_ref().map(|c| c.suggestion.items.len()),
        Some(2)
    );
    typed(&mut app, "p");
    typed(&mut app, "r");
    assert_eq!(
        app.completion
            .as_ref()
            .map(|c| c.suggestion.items[0].label.clone()),
        Some("apricot".to_owned())
    );
    typed(&mut app, " ");
    assert!(app.completion.is_none(), "語の外へ出ても閉じない");
}

/// 対応する括弧を出す（R-02）。設定で切れば出さない
#[test]
fn the_matching_bracket_is_found_after_an_update() {
    let mut app = app_with("f(a[1])");
    app.editor.place_caret(0, 1);
    let _ = app.update(Message::Noop);
    assert_eq!(app.aids.brackets, Some((1, 6)));
    app.settings.highlight_brackets = false;
    app.editor.place_caret(0, 3);
    let _ = app.update(Message::Noop);
    assert_eq!(app.aids.brackets, None);
}

/// `Ctrl` + ホイールで拡大・縮小する（R-09）
#[test]
fn ctrl_wheel_zooms() {
    let mut app = app_with("a");
    let before = app.settings.zoom;
    let _ = app.update(Message::Editor(Action::Zoom(true)));
    assert!(app.settings.zoom > before);
    let _ = app.update(Message::Preview(crate::render::PreviewAction::Zoom(false)));
    assert!((app.settings.zoom - before).abs() < 1e-6);
}

/// 無題ではパスが無いと知らせ、保存先があれば（試験の口では）開こうとしたことを残す（R-10）
#[test]
fn the_folder_is_revealed_only_for_saved_files() {
    let mut app = app_with("a");
    app.automation = true;
    run(&mut app, AidCommand::RevealInFolder);
    assert!(app.external_opens.is_empty());
    assert!(app.notice.is_some());
    app.meta.path = Some(std::path::PathBuf::from("C:/doc/a.md"));
    run(&mut app, AidCommand::RevealInFolder);
    assert_eq!(app.external_opens, ["reveal:C:/doc/a.md"]);
}

/// すべて置換は範囲の中だけ（R-03）
#[test]
fn replace_all_stays_inside_the_scope() {
    let mut app = app_with("a a a a");
    app.search.query = "a".to_owned();
    app.search.replacement = "b".to_owned();
    app.editor.anchor = Some(2);
    app.editor.extend_caret(0, 5);
    run(&mut app, AidCommand::SearchInSelection);
    assert_eq!(app.search.scope, Some(2..5));
    let _ = app.update(Message::ReplaceAll);
    assert_eq!(text(&app), "a b b a");
    assert_eq!(app.settings.replace_history, ["b"]);
}

/// 履歴を ↑ で古いほうへ、↓ で新しいほうへたどる（R-04）
#[test]
fn search_history_is_walked() {
    let mut app = app_with("a");
    app.settings.search_history = vec!["new".to_owned(), "old".to_owned()];
    app.search.open = true;
    app.search_focused = true;
    let older = Aid::History {
        replace: false,
        older: true,
    };
    let newer = Aid::History {
        replace: false,
        older: false,
    };
    let _ = app.update(Message::Aid(older.clone()));
    assert_eq!(app.search.query, "new");
    let _ = app.update(Message::Aid(older.clone()));
    assert_eq!(app.search.query, "old");
    let _ = app.update(Message::Aid(older));
    assert_eq!(app.search.query, "old", "端で止まらない");
    let _ = app.update(Message::Aid(newer.clone()));
    assert_eq!(app.search.query, "new");
    let _ = app.update(Message::Aid(newer));
    assert_eq!(app.search.query, "", "いちばん新しいものの先で空に戻らない");
}

/// ブックマークを付け、次・前へ回り、行の増減に合わせて動く（R-12）
#[test]
fn bookmarks_cycle_and_follow_edits() {
    let mut app = app_with("a\nb\nc\nd\n");
    app.editor.place_caret(1, 0);
    run(&mut app, AidCommand::ToggleBookmark);
    app.editor.place_caret(3, 0);
    run(&mut app, AidCommand::ToggleBookmark);
    assert_eq!(app.aids.gutter.bookmarks, [1, 3]);
    run(&mut app, AidCommand::NextBookmark);
    assert_eq!(app.editor.cursor_line, 1, "端で回らない");
    run(&mut app, AidCommand::PreviousBookmark);
    assert_eq!(app.editor.cursor_line, 3);
    // 頭に行を足すと、印も 1 行下がる
    app.editor.place_caret(0, 0);
    typed(&mut app, "\n");
    assert_eq!(app.aids.gutter.bookmarks, [2, 4]);
    // 印の行を消すと印も消える
    app.editor.place_caret(2, 0);
    let _ = app.update(Message::DeleteLine);
    assert_eq!(app.aids.gutter.bookmarks, [3]);
    run(&mut app, AidCommand::ClearBookmarks);
    assert!(app.aids.gutter.bookmarks.is_empty());
}

/// 遠くへ飛んだら戻れ、戻ったら進める。近くの移動は積まない（R-13）
#[test]
fn far_jumps_can_be_walked_back() {
    let text: String = (0..40).map(|n| format!("{n}\n")).collect();
    let mut app = app_with(&text);
    let _ = app.update(Message::Editor(Action::Move {
        movement: crate::render::CursorMove::To {
            line: 30,
            column: 0,
        },
        select: false,
    }));
    let _ = app.update(Message::Editor(Action::Move {
        movement: crate::render::CursorMove::To {
            line: 32,
            column: 0,
        },
        select: false,
    }));
    run(&mut app, AidCommand::NavigateBack);
    assert_eq!(app.editor.cursor_line, 0);
    run(&mut app, AidCommand::NavigateForward);
    assert_eq!(app.editor.cursor_line, 32);
    run(&mut app, AidCommand::NavigateForward);
    assert_eq!(app.editor.cursor_line, 32, "進む先が無いのに動いた");
}

/// 比べた結果は、比べた版のときだけ行番号の欄に出す（R-14）
#[test]
fn change_marks_are_shown_for_their_version_only() {
    let mut app = app_with("a\nb\n");
    let version = app.document.version();
    let _ = app.update(Message::Aid(Aid::ChangeMarks {
        version,
        marks: vec![(1, crate::render::ChangeKind::Changed)],
    }));
    assert_eq!(app.aids.gutter.changes.len(), 1);
    typed(&mut app, "x");
    assert!(app.aids.gutter.changes.is_empty(), "古い印が残った");
    // 古い版の結果は捨てる
    let _ = app.update(Message::Aid(Aid::ChangeMarks {
        version,
        marks: vec![(0, crate::render::ChangeKind::Added)],
    }));
    assert!(app.aids.gutter.changes.is_empty());
}

/// 上下に分けると、押した面が相手になり、もう片方の面のキャレットは編集に合わせてずれる（R-15）
#[test]
fn the_split_editor_switches_panes_and_shifts_the_other_caret() {
    let mut app = app_with("abc\ndef\n");
    app.editor.place_caret(1, 1);
    run(&mut app, AidCommand::SplitEditor);
    assert!(app.aids.split.is_some());
    // 下の面（相手でない面）を押すと、そちらが相手になる
    let _ = app.update(Message::Aid(Aid::OtherPane(Action::Move {
        movement: crate::render::CursorMove::To { line: 0, column: 0 },
        select: false,
    })));
    assert_eq!(app.editor.cursor_line, 0);
    assert!(!app.aids.split.as_ref().unwrap().active_top);
    // 頭に打つと、もう片方の面（1 行目の 1 桁）のキャレットが右へずれる
    typed(&mut app, "x");
    let other = &app.aids.split.as_ref().unwrap().other;
    assert_eq!((other.cursor_line, other.cursor_column), (1, 1));
    typed(&mut app, "\n");
    let other = &app.aids.split.as_ref().unwrap().other;
    assert_eq!((other.cursor_line, other.cursor_column), (2, 1));
    // ホイールは相手を替えない
    let _ = app.update(Message::Aid(Aid::OtherPane(Action::ScrollTo {
        top_line: 1,
    })));
    assert!(!app.aids.split.as_ref().unwrap().active_top);
    run(&mut app, AidCommand::SplitEditor);
    assert!(app.aids.split.is_none());
}

/// 上書きモードは右の字を置き換え、行末では足す（R-17）
#[test]
fn overwrite_mode_replaces_the_next_character() {
    let mut app = app_with("abc\nd");
    run(&mut app, AidCommand::ToggleOverwrite);
    assert_eq!(app.status_flags(), ["上書き"]);
    typed(&mut app, "X");
    assert_eq!(text(&app), "Xbc\nd");
    app.editor.place_caret(0, 3);
    typed(&mut app, "Y");
    assert_eq!(text(&app), "XbcY\nd", "改行を置き換えた");
    run(&mut app, AidCommand::ToggleOverwrite);
    assert!(app.status_flags().is_empty());
}

/// `Insert` は修飾キーが無くても割り当てを引く（R-17）
#[test]
fn the_insert_key_is_looked_up() {
    let chord = crate::app::keymap::Chord::parse("Insert").unwrap();
    assert!(chord.is_shortcut_candidate());
    let keymap = crate::app::keymap::Keymap::new(&std::collections::BTreeMap::new());
    assert_eq!(
        keymap.lookup(&chord),
        Some(crate::app::keymap::Command::Aid(
            AidCommand::ToggleOverwrite
        ))
    );
}

/// 行末の空白を消し、Markdown の改行の印は残す。1 回の取り消しで戻る（R-18）
#[test]
fn trailing_blanks_are_trimmed() {
    let mut app = app_with("a  \nb \t\nc\u{3000}\n");
    run(&mut app, AidCommand::TrimTrailing);
    assert_eq!(text(&app), "a  \nb\nc\n");
    let _ = app.update(Message::Undo);
    assert_eq!(text(&app), "a  \nb \t\nc\u{3000}\n");
}

/// 一致の一覧で押した一致へ飛ぶ（R-16）
#[test]
fn a_picked_match_is_jumped_to() {
    let mut app = app_with("x\ny\nx\n");
    app.search.matches = vec![
        crate::search::Match { start: 0, end: 1 },
        crate::search::Match { start: 4, end: 5 },
    ];
    let _ = app.update(Message::Aid(Aid::MatchPick(1)));
    assert_eq!(app.search.current, 1);
    assert_eq!(app.editor.cursor_line, 2);
}

/// 打鍵と割り当てのある操作を記録し、再生で同じことをする（R-19）
#[test]
fn a_macro_is_recorded_and_played() {
    let mut app = app_with("a\nb\n");
    let record = AidCommand::MacroRecord.message();
    let _ = app.update(record.clone());
    assert_eq!(app.status_flags(), ["● マクロを記録中"]);
    // 割り当ての打鍵（Ctrl + D）は、解いた先の操作だけを 1 つ覚える
    let chord = crate::app::keymap::Chord::parse("Ctrl+D").unwrap();
    let _ = app.update(Message::KeyChord { chord, free: true });
    let _ = app.update(Message::Editor(Action::Move {
        movement: crate::render::CursorMove::LineEnd,
        select: false,
    }));
    typed(&mut app, "!");
    // クリックは覚えない
    let _ = app.update(Message::Editor(Action::Move {
        movement: crate::render::CursorMove::To { line: 2, column: 0 },
        select: false,
    }));
    let _ = app.update(record);
    assert!(app.status_flags().is_empty());
    assert_eq!(text(&app), "a\na!\nb\n");
    assert!(app.aids.macros.has_macro());

    // 記録を終えたら名前を聞く（v3.5.1）。聞いている間は再生しない
    assert!(app.aids.macros.naming.is_some());
    let _ = app.update(Message::Aid(Aid::MacroTitle(
        "行を複製して感嘆符".to_owned(),
    )));
    let _ = app.update(Message::Aid(Aid::MacroDescription("説明".to_owned())));
    let _ = app.update(Message::Aid(Aid::MacroSave));
    assert!(app.aids.macros.naming.is_none());
    let saved = &app.settings.macros[0];
    assert_eq!(saved.title, "行を複製して感嘆符");
    assert_eq!(saved.description, "説明");
    assert_eq!(
        saved.steps,
        ["command:duplicate_line", "move:line_end", "insert:!"]
    );

    // 再生は 1 手ずつ流す（仕事の連なりの代わりに、手で順に流す）
    app.editor.place_caret(2, 0);
    let _ = app.update(AidCommand::MacroPlay.message());
    for step in 1..=3 {
        let _ = app.update(Message::Aid(Aid::MacroStep(step)));
    }
    assert_eq!(text(&app), "a\na!\nb\nb!\n");

    // 起動し直した形（直前のものが無い）でも、保存したものを再生できる
    app.aids.macros = Default::default();
    app.editor.place_caret(0, 0);
    let _ = app.update(Message::Aid(Aid::MacroPlaySaved(0)));
    for step in 1..=3 {
        let _ = app.update(Message::Aid(Aid::MacroStep(step)));
    }
    assert_eq!(text(&app), "a\na!\na!\nb\nb!\n");

    // 削除する
    let _ = app.update(Message::Aid(Aid::MacroDelete(0)));
    assert!(app.settings.macros.is_empty());
}

/// 名前を聞かれて「保存しない」を選べば残さない。何も覚えなければ聞かない（v3.5.1）
#[test]
fn a_macro_can_be_left_unsaved() {
    let mut app = app_with("a\n");
    let record = AidCommand::MacroRecord.message();
    let _ = app.update(record.clone());
    let _ = app.update(record.clone());
    assert!(app.aids.macros.naming.is_none(), "0 手では聞かない");
    let _ = app.update(record.clone());
    typed(&mut app, "x");
    let _ = app.update(record);
    let _ = app.update(Message::Aid(Aid::MacroDiscard));
    assert!(app.aids.macros.naming.is_none());
    assert!(app.settings.macros.is_empty());
    assert!(app.aids.macros.has_macro(), "この起動の間は再生できる");
}
