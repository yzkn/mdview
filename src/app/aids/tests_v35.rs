//! v3.5.0 の手助けを App ごと動かす試験。打鍵はエディタの知らせ（`Message::Editor`）で流す

use super::super::App;
use super::{Aid, AidCommand};
use crate::document::Document;
use crate::io::aid_settings::Occurrences;
use crate::render::{Action, CursorMove, Message};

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

fn selected_text(app: &App) -> String {
    let range = app.selected().unwrap_or(app.caret_byte()..app.caret_byte());
    text(app)[range].to_owned()
}

/// `Enter` で字下げを引き継ぎ、開き括弧の後ろでは 1 段深くする。1 回の取り消しで戻る（R-01）
#[test]
fn enter_keeps_the_indent() {
    let mut app = app_with("    a {}");
    app.editor.place_caret(0, 7);
    typed(&mut app, "\n");
    assert_eq!(text(&app), "    a {\n    \t\n    }");
    assert_eq!(app.editor.cursor_line, 1);
    assert_eq!(app.editor.cursor_column, 5);
    let _ = app.update(Message::Undo);
    assert_eq!(text(&app), "    a {}");

    // 設定で切れば改行だけ
    let mut app = app_with("    a");
    app.settings.aid.auto_indent = false;
    app.editor.place_caret(0, 5);
    typed(&mut app, "\n");
    assert_eq!(text(&app), "    a\n");
}

/// リストの続きは今までどおり（字下げの引き継ぎより先）
#[test]
fn lists_still_continue() {
    let mut app = app_with("  - item");
    app.editor.place_caret(0, 8);
    typed(&mut app, "\n");
    assert_eq!(text(&app), "  - item\n  - ");
}

/// `Home` は字下げの後ろと行頭を行き来する（R-02）
#[test]
fn home_toggles_between_the_text_and_the_line_start() {
    let mut app = app_with("    abc");
    app.editor.place_caret(0, 6);
    let home = Message::Editor(Action::Move {
        movement: CursorMove::LineStart,
        select: false,
    });
    let _ = app.update(home.clone());
    assert_eq!(app.editor.cursor_column, 4);
    let _ = app.update(home.clone());
    assert_eq!(app.editor.cursor_column, 0);
    app.settings.aid.smart_home = false;
    app.editor.place_caret(0, 6);
    let _ = app.update(home);
    assert_eq!(app.editor.cursor_column, 0);
}

/// 選んだ文字と同じ所を探す。選択が無ければ塗らない（既定）。語の設定ならキャレットの語（R-03）
#[test]
fn occurrences_follow_the_selection() {
    let mut app = app_with("cat dog cat category");
    app.editor.anchor = Some(0);
    app.editor.extend_caret(0, 3);
    let _ = app.update(Message::Noop);
    let found: Vec<_> = app.aids.occurrences.iter().map(|m| m.start).collect();
    assert_eq!(found, vec![8, 12]);

    app.editor.anchor = None;
    app.editor.place_caret(0, 1);
    let _ = app.update(Message::Noop);
    assert!(app.aids.occurrences.is_empty());

    app.settings.aid.highlight_occurrences = Occurrences::Word;
    let _ = app.update(Message::Noop);
    let found: Vec<_> = app.aids.occurrences.iter().map(|m| m.start).collect();
    assert_eq!(found, vec![8], "語の切れ目に無い category まで塗った");
}

/// 広げて狭めると元へ戻る。キャレットを動かせば戻す先を捨てる（R-04）
#[test]
fn the_selection_grows_and_shrinks_back() {
    let mut app = app_with("# 見出し\n\nfoo(bar baz)\nnext\n");
    let line = 2;
    app.editor.place_caret(line, 5);
    run(&mut app, AidCommand::ExpandSelection);
    assert_eq!(selected_text(&app), "bar");
    run(&mut app, AidCommand::ExpandSelection);
    assert_eq!(selected_text(&app), "bar baz");
    run(&mut app, AidCommand::ExpandSelection);
    assert_eq!(selected_text(&app), "(bar baz)");
    run(&mut app, AidCommand::ExpandSelection);
    assert_eq!(selected_text(&app), "foo(bar baz)");
    run(&mut app, AidCommand::ExpandSelection);
    assert_eq!(selected_text(&app), "foo(bar baz)\n");
    // 段落（空行で区切る）
    run(&mut app, AidCommand::ExpandSelection);
    assert_eq!(selected_text(&app), "foo(bar baz)\nnext\n");
    run(&mut app, AidCommand::ShrinkSelection);
    assert_eq!(selected_text(&app), "foo(bar baz)\n");
    run(&mut app, AidCommand::ShrinkSelection);
    run(&mut app, AidCommand::ShrinkSelection);
    assert_eq!(selected_text(&app), "(bar baz)");
    // 動かしたら狭めない
    app.editor.anchor = None;
    app.editor.place_caret(line, 1);
    run(&mut app, AidCommand::ShrinkSelection);
    assert_eq!(app.selected(), None);
}

/// 字数は裏で数えてステータスバーに出す。文書の統計は知らせに出す（R-05）
#[test]
fn the_document_is_counted() {
    let mut app = app_with("あい う\n");
    assert_eq!(app.status_count(), "");
    let _ = app.update(Message::Aid(Aid::Counts {
        version: app.document.version(),
        counts: super::counts::count("あい う\n"),
    }));
    assert_eq!(app.status_count(), " ・ 3 字");
    run(&mut app, AidCommand::DocumentStats);
    let notice = app.notice.as_ref().map(|notice| notice.text.clone());
    assert!(notice.is_some_and(|text| text.starts_with("文字数 5")));
}

/// `Tab` は判定した字下げの字を入れる（R-20）
#[test]
fn tab_uses_the_detected_indent() {
    let mut app = app_with("a\n  b\n    c\n");
    app.detect_indent();
    app.editor.place_caret(0, 0);
    let _ = app.update(Message::Editor(Action::Tab { shift: false }));
    assert_eq!(text(&app), "  a\n  b\n    c\n");
}

/// 選んだ範囲の行ごとにキャレットを置く。設定で選んだまま（R-06）
#[test]
fn a_selection_splits_into_line_carets() {
    let mut app = app_with("ab\ncd\nef\n");
    app.editor.anchor = Some(1);
    app.editor.extend_caret(2, 1);
    run(&mut app, AidCommand::SplitIntoLines);
    let heads: Vec<_> = app.selections().iter().map(|sel| sel.head).collect();
    assert_eq!(heads, vec![2, 5, 7]);
    typed(&mut app, "!");
    assert_eq!(text(&app), "ab!\ncd!\ne!f\n");

    let mut app = app_with("ab\ncd\n");
    app.settings.aid.split_lines_keep = true;
    app.editor.anchor = Some(1);
    app.editor.extend_caret(1, 1);
    run(&mut app, AidCommand::SplitIntoLines);
    let ranges: Vec<_> = app.selections().iter().map(|sel| sel.range()).collect();
    assert_eq!(ranges, vec![1..2, 3..4]);
}

/// 直した Markdown を貼る。書式なしは URL もリンクにしない（R-07）
#[test]
fn html_and_plain_pastes_insert_text() {
    let mut app = app_with("");
    let _ = app.update(Message::Aid(Aid::PastedHtml(Some("**太**".to_owned()))));
    assert_eq!(text(&app), "**太**");

    let mut app = app_with("名前");
    app.editor.anchor = Some(0);
    app.editor.extend_caret(0, 2);
    let _ = app.update(Message::Aid(Aid::PlainText(Some(
        "https://example.com".to_owned(),
    ))));
    assert_eq!(text(&app), "https://example.com");
}

/// 文書の置き場のフォルダーとファイルを候補に出し、フォルダーを選べば中の候補へ進む（R-09）
#[test]
fn link_paths_are_completed() {
    let dir = std::env::temp_dir().join(format!("mdview-v35-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("images")).unwrap();
    std::fs::write(dir.join("images").join("pic.png"), b"").unwrap();
    std::fs::write(dir.join("note.md"), b"").unwrap();
    let mut app = app_with("");
    app.meta = crate::app::file::DocumentMeta::opened(
        dir.join("doc.md"),
        crate::io::FileFormat::for_new_document(),
    );
    typed(&mut app, "[a](i");
    let labels: Vec<_> = app
        .completion
        .as_ref()
        .map(|c| c.suggestion.items.iter().map(|i| i.label.clone()).collect())
        .unwrap_or_default();
    assert_eq!(labels, vec!["images/"]);
    let _ = app.update(Message::Editor(Action::Tab { shift: false }));
    assert_eq!(text(&app), "[a](images/");
    let labels: Vec<_> = app
        .completion
        .as_ref()
        .map(|c| c.suggestion.items.iter().map(|i| i.label.clone()).collect())
        .unwrap_or_default();
    assert_eq!(labels, vec!["pic.png"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `:` と 2 字で絵文字の候補を出し、選べば絵文字を入れる（R-19）
#[test]
fn emoji_names_are_completed() {
    let mut app = app_with("");
    typed(&mut app, "ok :tad");
    assert!(app.completion.is_some());
    let _ = app.update(Message::Editor(Action::Tab { shift: false }));
    assert_eq!(text(&app), "ok 🎉");
}

/// 保存するとバックアップと版を残し、ローカル履歴の版を比べる画面で開く（R-10）
#[test]
fn saves_leave_backups_and_versions() {
    use crate::io::aid_settings::Backup;
    let dir = std::env::temp_dir().join(format!("mdview-v35-history-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("doc.md");
    std::fs::write(&file, "old").unwrap();
    let mut app = app_with("new");
    app.meta = crate::app::file::DocumentMeta::opened(
        file.clone(),
        crate::io::FileFormat::for_new_document(),
    );
    app.aids.data_root = Some(dir.join("data"));
    app.settings.aid.backup = Backup::Beside;
    let _ = app.write_to(file.clone(), crate::render::SaveAs::Keep, false);
    assert_eq!(
        std::fs::read_to_string(dir.join("doc.md.bak")).unwrap(),
        "old"
    );
    let versions = crate::io::history::versions(&dir.join("data"), &file);
    assert_eq!(versions.len(), 1);

    run(&mut app, AidCommand::LocalHistory);
    assert_eq!(app.aids.list.as_ref().map(|list| list.items.len()), Some(1));
    let _ = app.update(Message::Aid(Aid::ListPick(0)));
    assert!(app.aids.list.is_none());
    assert!(app.diff_screen.is_some(), "比べる画面を開かなかった");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 段落を薄くするのは設定のときだけで、キャレットの段落を残す（R-11）
#[test]
fn only_the_caret_paragraph_stays_bright() {
    use crate::io::aid_settings::DimParagraphs;
    let mut app = app_with("a\nb\n\nc\nd\n");
    app.editor.place_caret(3, 0);
    assert_eq!(app.dim_lines(), None);
    app.settings.aid.dim_paragraphs = DimParagraphs::Always;
    assert_eq!(app.dim_lines(), Some(3..5));
    app.settings.aid.dim_paragraphs = DimParagraphs::Focus;
    assert_eq!(app.dim_lines(), None, "集中モードでないのに薄くした");
}

/// キャレットの段落を設定の桁で詰め直し、1 回の取り消しで戻る（R-13）
#[test]
fn the_paragraph_is_reflowed() {
    let mut app = app_with("aa bb cc dd ee\nff\n\nnext\n");
    app.settings.aid.reflow_column = 20;
    app.editor.place_caret(0, 0);
    run(&mut app, AidCommand::Reflow);
    assert_eq!(text(&app), "aa bb cc dd ee ff\n\nnext\n");
    let _ = app.update(Message::Undo);
    assert_eq!(text(&app), "aa bb cc dd ee\nff\n\nnext\n");
}

/// 写したものを新しい順に覚え、選べば貼る。設定の数を超えたら古いものを捨てる（R-14）
#[test]
fn copies_are_remembered_and_pasted_back() {
    let mut app = app_with("one two");
    app.settings.aid.clipboard_history_limit = 2;
    for (from, to) in [(0, 3), (4, 7), (0, 7)] {
        app.editor.anchor = Some(from);
        app.editor.extend_caret(0, to);
        let _ = app.update(Message::Copy);
    }
    app.editor.anchor = None;
    app.editor.place_caret(0, 7);
    run(&mut app, AidCommand::ClipboardHistory);
    let labels: Vec<_> = app
        .completion
        .as_ref()
        .map(|c| c.suggestion.items.iter().map(|i| i.label.clone()).collect())
        .unwrap_or_default();
    assert_eq!(labels, vec!["one two", "two"]);
    let _ = app.update(Message::Editor(Action::Move {
        movement: CursorMove::Down,
        select: false,
    }));
    let _ = app.update(Message::Editor(Action::Insert("\n".to_owned())));
    assert_eq!(text(&app), "one twotwo");
}

/// 名前を変えても未保存の内容は残り、コピーの保存は保存先を変えない（R-16）
#[test]
fn rename_and_save_copy() {
    let dir = std::env::temp_dir().join(format!("mdview-v35-rename-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.md");
    std::fs::write(&file, "saved").unwrap();
    let mut app = app_with("edited");
    app.meta = crate::app::file::DocumentMeta::opened(
        file.clone(),
        crate::io::FileFormat::for_new_document(),
    );
    app.meta.format.has_bom = false;
    app.meta.dirty = true;
    app.renamed(Some(dir.join("b.md")));
    assert!(!file.exists());
    assert_eq!(std::fs::read_to_string(dir.join("b.md")).unwrap(), "saved");
    assert_eq!(app.meta.path.as_deref(), Some(dir.join("b.md").as_path()));
    assert!(app.meta.dirty, "未保存の印が消えた");

    app.copy_saved(Some(dir.join("c.md")));
    assert_eq!(std::fs::read_to_string(dir.join("c.md")).unwrap(), "edited");
    assert_eq!(app.meta.path.as_deref(), Some(dir.join("b.md").as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// クリップボードの文字を左（設定で右）に出して比べる（R-17）
#[test]
fn the_clipboard_is_compared() {
    let mut app = app_with("mine");
    let _ = app.update(Message::Aid(Aid::ClipboardCompare(Some(
        "theirs".to_owned(),
    ))));
    let screen = app.diff_screen.as_ref().expect("比べる画面を開かなかった");
    assert!(screen.left.doc.is_some() && screen.right.doc.is_none());
}

/// 設定でロックを掛け、ステータスバーに出す。保存のあいだは外す（R-18）・空白の字下げを出す（R-20）
#[test]
fn the_file_is_locked_while_open() {
    use crate::io::aid_settings::{FileLock, IndentStyle};
    let dir = std::env::temp_dir().join(format!("mdview-v35-lock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.md");
    std::fs::write(&file, "x").unwrap();
    let mut app = app_with("x");
    app.meta = crate::app::file::DocumentMeta::opened(
        file.clone(),
        crate::io::FileFormat::for_new_document(),
    );
    app.meta.format.has_bom = false;
    app.settings.aid.file_lock = FileLock::Write;
    let _ = app.update(Message::Noop);
    assert!(app.status_flags().contains(&"ロック"));
    // 自分の保存は通る
    typed(&mut app, "y");
    let _ = app.write_to(file.clone(), crate::render::SaveAs::Keep, false);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "yx");
    let _ = app.update(Message::Noop);
    assert!(app.is_locked(), "保存のあとに掛け直さなかった");
    app.settings.aid.file_lock = FileLock::Off;
    let _ = app.update(Message::Noop);
    assert!(!app.is_locked());

    app.settings.aid.indent_style = IndentStyle::Spaces;
    app.settings.aid.indent_size = 2;
    assert!(app.status_flags().contains(&"空白 2"));
    let _ = std::fs::remove_dir_all(&dir);
}
