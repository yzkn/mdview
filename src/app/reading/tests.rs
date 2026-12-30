use super::super::DocumentMeta;
use super::*;

fn app_with(text: &str) -> App {
    let mut app = App::new().0;
    app.settings = crate::io::settings::Settings::default();
    app.replace_document(text.to_owned(), DocumentMeta::untitled());
    app.sync_reading();
    app
}

fn masked_app(text: &str, mode: ViewMode) -> App {
    let mut app = app_with(text);
    app.settings.aid.mask_secrets = true;
    app.mode = mode;
    app.sync_reading();
    app
}

fn code_block(app: &App) -> usize {
    app.document
        .blocks()
        .iter()
        .position(|block| matches!(block.kind, BlockKind::Code { .. }))
        .expect("コード")
}

fn area() -> iced::Rectangle {
    iced::Rectangle::new(iced::Point::new(50.0, 50.0), iced::Size::new(1.0, 20.0))
}

fn peek_text(app: &App) -> Option<String> {
    match &app.reading.peek.as_ref()?.state {
        PeekState::Loading => Some("読み込み中".to_owned()),
        PeekState::Failed(reason) => Some(reason.clone()),
        PeekState::Shown { document, .. } => Some(document.text().to_string()),
    }
}

// --- R-05 ---

/// 変数が無ければ入力欄は出ない。設定を切れば、変数があっても出ない
#[test]
fn only_blocks_with_variables_ask_for_values() {
    let mut app = app_with("```sh\nls {{ x }}\n```\n");
    let block = code_block(&app);
    let _ = app.copy_code(block);
    assert!(app.reading.vars.is_none());

    let mut app = app_with("```sh\nssh {{host}}\n```\n");
    let block = code_block(&app);
    app.settings.aid.code_variables = false;
    let _ = app.copy_code(block);
    assert!(app.reading.vars.is_none());
    app.settings.aid.code_variables = true;
    let _ = app.copy_code(block);
    assert!(app.reading.vars.is_some());
}

/// 値は名前ごとに覚える。機密値の名前と、空にした値は覚えない
#[test]
fn values_are_kept_by_name_except_secrets() {
    let text = "```sh\nssh {{user}}@{{host}} -p {{port=22}} {{env:dev|prd}} {{db_password}}\n```\n";
    let mut app = app_with(text);
    let block = code_block(&app);
    let _ = app.copy_code(block);
    let form = app.reading.vars.as_ref().unwrap();
    assert_eq!(
        form.result(),
        "ssh {{user}}@{{host}} -p 22 {{env:dev|prd}} {{db_password}}",
        "既定値だけが入る"
    );
    assert!(form.fields[4].secret);
    for (index, value) in [(1, "h\n1"), (3, "prd")] {
        let _ = app.update(Message::Reading(Reading::VarInput(index, value.to_owned())));
    }
    assert_eq!(
        app.reading.vars.as_ref().unwrap().result(),
        "ssh {{user}}@h1 -p 22 prd {{db_password}}",
        "改行は入らない"
    );
    let _ = app.update(Message::Reading(Reading::VarCopy));
    assert!(app.reading.vars.is_none());
    assert!(!app.reading.values.contains_key("db_password"));
    let _ = app.copy_code(block);
    let form = app.reading.vars.as_ref().unwrap();
    assert_eq!(form.fields[1].value, "h1");
    assert_eq!(form.fields[3].value, "prd");
    assert_eq!(form.fields[0].value, "");
    assert!(
        app.editing_blocked(),
        "入力欄を出している間は本文を触らない"
    );
    let _ = app.update(Message::Reading(Reading::VarClose));
    assert!(!app.editing_blocked());
}

/// 伏せているときは、結果の見本でも機密値の欄を伏せる
#[test]
fn a_secret_field_is_hidden_in_the_result() {
    let mut app = masked_app("```sh\nx --token={{token}}\n```\n", ViewMode::Preview);
    let block = code_block(&app);
    let _ = app.copy_code(block);
    let _ = app.update(Message::Reading(Reading::VarInput(0, "abc".to_owned())));
    let form = app.reading.vars.as_ref().unwrap();
    assert_eq!(app.vars_shown(form), format!("x --token={MASK}"));
    assert_eq!(form.result(), "x --token=abc");
}

// --- R-06 ---

/// メニューの操作で切り替わり、設定に残る。既定はオフ
#[test]
fn the_mask_is_off_until_it_is_switched_on() {
    let mut app = app_with("password: abc\n");
    assert!(app.mask().is_none());
    app.preview_selection = Some("abc".to_owned());
    let _ = app.update(super::super::aids::AidCommand::ToggleMask.message());
    assert!(app.mask().is_some());
    assert!(app.settings.aid.mask_secrets);
    assert!(app.preview_selection.is_none(), "伏せる前の選択は写せない");
    let _ = app.update(super::super::aids::AidCommand::ToggleMask.message());
    assert!(app.mask().is_none());
}

/// WYSIWYG で写すと伏せ字。編集画面では原文のまま。切り取りは断る
#[test]
fn copying_in_wysiwyg_keeps_the_mask() {
    let text = "# 題\n\npassword: abc と\n\nuser: bob\n";
    let mut app = masked_app(text, ViewMode::Wysiwyg);
    let all = 0..text.len();
    assert_eq!(
        app.shown_slice(all.clone()).0,
        format!("# 題\n\npassword: {MASK}\n\nuser: bob\n")
    );
    // 値の途中から選んでも、残りを出さない
    let inside = text.find("bc").unwrap();
    assert_eq!(
        app.shown_slice(inside..text.len()).0,
        format!("{MASK}\n\nuser: bob\n")
    );
    let _ = app.update(Message::SelectAll);
    assert!(app.masked_copy().is_some());
    let _ = app.update(Message::Cut);
    assert_eq!(app.document.text().to_string(), text, "消さない");
    assert!(app.notice.is_some());
    app.mode = ViewMode::Split;
    assert!(app.masked_copy().is_none());
    assert_eq!(app.shown_slice(all).0, text);
}

/// 出力する文書には、元の値がどこにも残らない（見出し・属性・ノート・表・コード）
#[test]
fn exported_files_do_not_hold_the_values() {
    let secret = "s3cr3tVALUE";
    let text = format!(
        "# token: {secret}\n\npassword: {secret}\n\n[x](https://h/?token={secret}) ![a](n.png \"password: {secret}\")\n\n| k | v |\n|---|---|\n| pwd | {secret} |\n\n```sh\nexport API_KEY={secret}\n```\n\n- a\n  - secret = {secret}\n"
    );
    let document = Document::from_text(text.clone());
    let masked = masked_document(&document, &Masker::default());
    assert_eq!(masked.blocks().len(), document.blocks().len());
    assert!(!masked.text().to_string().contains(secret));
    let html = crate::export::export_html(&masked, "題", None, &crate::export::Silent).unwrap();
    assert!(!html.text.contains(secret), "{}", html.text);

    let slides = format!(
        "---\nmarp: true\nheader: 'password: {secret}'\n---\n\n# a\n\npassword: {secret}\n\n<!-- token: {secret} -->\n\n---\n\n# b\n"
    );
    let document = Document::from_text(slides);
    let masked = masked_document(&document, &Masker::default());
    assert!(!masked.text().to_string().contains(secret));
    let deck = crate::marp::deck_of(masked.blocks(), |block| {
        masked.text().byte_slice(block.bytes.clone()).to_string()
    })
    .expect("スライド");
    assert_eq!(deck.slides.len(), 2);
    let html =
        crate::export::slides::html(&masked, &deck, "題", None, &crate::export::Silent).unwrap();
    assert!(!html.text.contains(secret));
}

/// 右クリックした伏せ字の値は、本文が変わったら写さない
#[test]
fn a_value_is_forgotten_when_the_text_changes() {
    let mut app = masked_app("password: abc\n", ViewMode::Preview);
    let at = iced::Point::new(10.0, 10.0);
    let _ = app.update(Message::Preview(PreviewAction::ContextMenu {
        at,
        value: Some(10..13),
    }));
    assert!(app.aid_menu().masked_value);
    let _ = app.update(Message::OpenContextMenu {
        menu: super::super::menu::Menu::EditorContext,
        at,
    });
    assert!(
        !app.aid_menu().masked_value,
        "編集画面の右クリックでは出さない"
    );
}

// --- R-07 ---

#[test]
fn a_heading_in_the_same_document_is_shown() {
    let mut app = app_with("[見](#b) [無](#none) [外](https://example.com/)\n\n# A\n\na\n\n# B\n\nb\n\n## C\n\nc\n\n# D\n");
    let _ = app.rest_on_link(0, "見", area());
    assert_eq!(peek_text(&app).unwrap().trim(), "# B\n\nb\n\n## C\n\nc");
    let _ = app.rest_on_link(0, "無", area());
    assert!(peek_text(&app).unwrap().contains("見つかりません"));
    let _ = app.rest_on_link(0, "外", area());
    assert!(peek_text(&app).is_none(), "Web には出さない");
}

#[test]
fn footnotes_are_shown() {
    let mut app =
        app_with("本文[^n]と[^x]\n\n[^n]: 注の 1 行目\n    続き\n\n    段落\n\n次の段落\n");
    let _ = app.rest_on_link(0, "[^n]", area());
    assert_eq!(peek_text(&app).unwrap(), "注の 1 行目\n続き\n\n段落");
    let _ = app.rest_on_link(0, "[^x]", area());
    assert!(peek_text(&app).is_none());
}

/// 離れる・スクロール・書き換え・設定のオフで閉じる。枠の中へ移ったなら閉じない
#[test]
fn the_peek_closes_when_the_pointer_leaves() {
    let mut app = app_with("[見](#a)\n\n# A\n\na\n");
    let open = |app: &mut App| {
        let _ = app.rest_on_link(0, "見", area());
        assert!(app.reading.peek.is_some());
    };
    open(&mut app);
    let _ = app.update(Message::Reading(Reading::PeekInside(true)));
    let _ = app.update(Message::Preview(PreviewAction::LinkHover(None)));
    assert!(app.reading.peek.is_some(), "枠の中にいる");
    let _ = app.update(Message::Reading(Reading::PeekInside(false)));
    assert!(app.reading.peek.is_none());
    open(&mut app);
    let _ = app.update(Message::Preview(PreviewAction::LinkHover(None)));
    assert!(app.reading.peek.is_none());
    open(&mut app);
    let _ = app.update(Message::Preview(PreviewAction::Scrolled(10.0)));
    assert!(app.reading.peek.is_none());
    open(&mut app);
    app.insert("x");
    app.sync_reading();
    assert!(app.reading.peek.is_none());
    app.settings.aid.link_preview = false;
    let _ = app.rest_on_link(0, "見", area());
    assert!(app.reading.peek.is_none());
}

/// 同じ行の別のリンクへ移っても、枠の中にいる扱いを引き継ぐ（枠の層が残り、`on_enter` は届かない）
#[test]
fn moving_to_another_link_on_the_line_keeps_the_peek() {
    let mut app = app_with("[見](#a) [別](#b)\n\n# A\n\na\n\n# B\n\nb\n");
    let _ = app.rest_on_link(0, "見", area());
    let _ = app.update(Message::Reading(Reading::PeekInside(true)));
    let _ = app.update(Message::Preview(PreviewAction::LinkHover(None)));
    let _ = app.rest_on_link(0, "別", area());
    assert_eq!(peek_text(&app).unwrap().trim(), "# B\n\nb");
    let _ = app.update(Message::Preview(PreviewAction::LinkHover(None)));
    assert!(app.reading.peek.is_some(), "横へ出ただけで閉じた");
    let _ = app.update(Message::Reading(Reading::PeekInside(false)));
    assert!(app.reading.peek.is_none());
}

/// 頭の 40 行だけ。1 MB を超えるファイルは頭だけを読み、見出しが無ければそう出す
#[test]
fn files_are_read_from_the_head() {
    let dir = std::env::temp_dir().join(format!("mdview-peek-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let small = dir.join("a.md");
    let lines: Vec<String> = (0..60).map(|n| format!("行 {n}")).collect();
    std::fs::write(&small, format!("{}\n\n# 節\n\n中\n", lines.join("\n"))).unwrap();
    let found = read_excerpt(&small, None).unwrap();
    assert_eq!(found.text.lines().count(), PEEK_LINES);
    assert!(found.more);
    let found = read_excerpt(&small, Some("節")).unwrap();
    assert!(found.text.starts_with("# 節"), "{}", found.text);
    assert!(!found.more);
    assert!(read_excerpt(&dir.join("none.md"), None)
        .unwrap_err()
        .contains("見つかりません"));
    assert!(read_excerpt(&dir, None).is_err(), "フォルダー");

    let large = dir.join("b.md");
    let filler = "あいうえお\n".repeat(PEEK_BYTES / 16 + 10);
    std::fs::write(&large, format!("# 頭\n\n{filler}\n# 末尾\n")).unwrap();
    assert!(read_excerpt(&large, Some("頭")).is_ok());
    assert!(read_excerpt(&large, Some("末尾"))
        .unwrap_err()
        .contains("先頭の 1 MB"));
    let _ = std::fs::remove_file(&small);
    let _ = std::fs::remove_file(&large);
    let _ = std::fs::remove_dir(&dir);
}

/// **ポインターを置いただけで、ほかのサーバーへ接続しない**
#[cfg(windows)]
#[test]
fn other_servers_are_never_touched() {
    let doc = |path: &str| Some(PathBuf::from(path));
    let allowed = |target: &str, own: Option<PathBuf>| may_read(Path::new(target), own.as_deref());
    assert!(!allowed(r"\\evil\share\a.md", doc(r"C:\docs\a.md")));
    assert!(!allowed("//evil/share/a.md", doc(r"C:\docs\a.md")));
    assert!(!allowed(r"\\evil\share\a.md", None));
    assert!(!allowed(r"\\?\UNC\evil\share\a.md", doc(r"C:\docs\a.md")));
    assert!(!allowed(r"\\.\pipe\x", doc(r"C:\docs\a.md")));
    assert!(!allowed(r"\\srv\other\a.md", doc(r"\\srv\docs\b.md")));
    assert!(allowed(r"\\SRV\docs\x\a.md", doc(r"\\srv\docs\b.md")));
    assert!(allowed(r"C:\docs\b.md", doc(r"C:\docs\a.md")));

    // 左下の行き先も、あるかどうかを調べずに出す
    let mut app = app_with("[x](//evil.invalid/share/a.md)\n");
    app.meta.path = doc(r"C:\docs\a.md");
    let started = std::time::Instant::now();
    let shown = app.describe_target("//evil.invalid/share/a.md");
    assert!(!shown.contains("見つかりません"), "{shown}");
    let _ = app.rest_on_link(0, "x", area());
    assert!(app.reading.peek.is_none());
    assert!(started.elapsed().as_millis() < 500, "接続を待っていない");
}

/// 文字がちょうど同じリンクを先に選ぶ
#[test]
fn the_exact_link_wins() {
    let app = app_with("[a](a.md) [ab](b.md)\n");
    assert_eq!(app.preview_link_target(0, "ab").as_deref(), Some("b.md"));
    assert_eq!(app.preview_link_target(0, "a").as_deref(), Some("a.md"));
}
