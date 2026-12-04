//! メニューの中身（§7.2）。
//!
//! **並びと有効・無効だけをここで決める。** 画面の組み立ては持たないので、
//! 窓無しで試験できる。
//!
//! **自前で持つ理由**（§7.2）: Windows / Linux では OS のメニューを使わず
//! 自前で描く。アプリが直接キーを受けるため、v1 で起きた
//! 「Windows でアクセラレータが発火しない」が構造的に起きない。

use super::aids::AidCommand;
use super::keymap::{Command, Keymap};
use crate::app::Format;
use crate::render::{FileCommand, Message, ViewMode};

/// 見出し（メニューバーに並ぶもの）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    View,
    /// 移動（v2.1.0 R-07 / R-18 / R-19 / R-20）
    Go,
    /// プラグイン（プラグインの操作・置き場を開く・読み込み直す）
    Plugins,
    Help,
    /// 編集画面の右クリックのメニュー。**メニューバーには並べない**（`ALL` に入れない）
    EditorContext,
    /// プレビューの右クリックのメニュー。WYSIWYG では編集画面のほうを出す
    PreviewContext,
}

impl Menu {
    pub const ALL: [Menu; 6] = [
        Menu::File,
        Menu::Edit,
        Menu::View,
        Menu::Go,
        Menu::Plugins,
        Menu::Help,
    ];

    /// `Alt` と合わせて押す文字（§7.2）。
    ///
    /// **Windows の作法に合わせる。** 画面には `ファイル(F)` のように出し、
    /// 割り当て文字へ下線を引く
    pub fn access(self) -> char {
        match self {
            Menu::File => 'F',
            Menu::Edit => 'E',
            Menu::View => 'V',
            Menu::Go => 'G',
            Menu::Plugins => 'P',
            Menu::Help => 'H',
            // 右クリックのメニューは `Alt` で開かない（`ALL` に無いので引かれない）
            Menu::EditorContext | Menu::PreviewContext => '\0',
        }
    }

    /// 右クリックのメニューか（押した所に出す。メニューバーの見出しの下には出さない）
    pub fn is_context(self) -> bool {
        matches!(self, Menu::EditorContext | Menu::PreviewContext)
    }

    pub fn label(self) -> &'static str {
        match self {
            Menu::File => "ファイル",
            Menu::Edit => "編集",
            Menu::View => "表示",
            Menu::Go => "移動",
            Menu::Plugins => "プラグイン",
            Menu::Help => "ヘルプ",
            Menu::EditorContext => "編集画面の右クリック",
            Menu::PreviewContext => "プレビューの右クリック",
        }
    }
}

/// ファイルメニューの中で折りたためる並び（§19.6）。
///
/// **押すまで開かない。** 文字コードは 13 項目あり、いつも開いていると
/// メニューが窓の高さを超える
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Submenu {
    /// 指定して開き直す
    ReopenAs,
    /// この文字コードで保存
    SaveWithEncoding,
    /// 選んだ範囲の変換
    Transform,
    /// 日付・時刻の差し込み
    Insert,
    /// 最近開いたファイル
    Recent,
    /// タブ幅
    TabWidth,
    /// 改行コードの指定
    LineEnding,
    /// 強調・コード・リンク（v2.1.0 R-15）
    Format,
    /// 表（v2.1.0 R-16）
    Table,
    /// 文書の組み替え（v2.5.0 R-01 b）
    Structure,
    /// 開く（v3 R-05。開く・新しいウィンドウで開く・URL を開く・アプリ内で開く）
    Open,
    /// 比べる（v3 R-05。6 種）
    Compare,
    /// 出力（v3 R-05。PDF・HTML・PPTX・スライド）
    Export,
    /// キャレット・選択（v3 R-05。マルチカーソル）
    Caret,
    /// 行（v3 R-05。複製・削除・連結・字下げ）
    Lines,
    /// 目次と見出し（v3 R-05）
    Headings,
    /// 整える（v3 R-05。検査の直し・Markdown を整える）
    Tidy,
}

impl Submenu {
    pub fn label(self) -> &'static str {
        match self {
            Submenu::ReopenAs => "文字コードを指定して開き直す",
            Submenu::SaveWithEncoding => "文字コードを指定して保存",
            Submenu::Transform => "選んだ範囲を変換",
            Submenu::Insert => "日付・時刻を挿入",
            Submenu::Recent => "最近使ったファイル",
            Submenu::TabWidth => "タブ幅",
            Submenu::LineEnding => "改行コードを指定して保存",
            Submenu::Format => "書式",
            Submenu::Table => "表",
            Submenu::Structure => "リスト・見出しの組み替え",
            Submenu::Open => "開く",
            Submenu::Compare => "比べる",
            Submenu::Export => "出力",
            Submenu::Caret => "キャレット・選択",
            Submenu::Lines => "行",
            Submenu::Headings => "目次と見出し",
            Submenu::Tidy => "整える",
        }
    }
}

/// まとめて下の階層にする項目（v3 R-05）。`(下の階層, 見出しを置く所の項目, 中の項目)`。
///
/// **項目そのものは平らな並び（`flat_items`）に書いたまま**にし、ここで名前で拾ってまとめる。打鍵・押せるか・印は
/// 平らな並びの作りをそのまま使う。見出しは「置く所の項目」の位置に出す（比べるは出力の前に置く）
const GROUPS: [(Menu, Submenu, &str, &[&str]); 7] = [
    (
        Menu::File,
        Submenu::Open,
        "開く…",
        &[
            "開く…",
            "新しいウィンドウで開く…",
            "URL を開く…",
            "アプリ内で開く…",
        ],
    ),
    (
        Menu::File,
        Submenu::Compare,
        "PDF に出力…",
        &[
            "ファイルを比べる…",
            "アプリ内で選んで比べる…",
            "保存してある元と比べる",
            "ローカル履歴…",
            "クリップボードと比べる",
            "フォルダーを比べる…",
            "3 つのファイルをマージする…",
            "パッチを当てる…",
        ],
    ),
    (
        Menu::File,
        Submenu::Export,
        "PDF に出力…",
        &[
            "PDF に出力…",
            "HTML に出力…",
            "PPTX に出力（スライド）…",
            "スライドを書き出す…",
        ],
    ),
    (
        Menu::Edit,
        Submenu::Caret,
        "キャレットを上に足す",
        &[
            "キャレットを上に足す",
            "キャレットを下に足す",
            "同じ語を選ぶ（次の 1 つ）",
            "同じ語を選ぶ（全部）",
            "選択範囲を広げる",
            "選択範囲を狭める",
            "選んだ範囲を行ごとのキャレットに",
            "上書きモード",
        ],
    ),
    (
        Menu::Edit,
        Submenu::Lines,
        "行の複製",
        &[
            "行の複製",
            "行の削除",
            "行の連結",
            "行を上へ",
            "行を下へ",
            "行末の空白を消す",
            "段落を詰め直す",
            "字下げ",
            "字下げを戻す",
        ],
    ),
    (
        Menu::Edit,
        Submenu::Headings,
        "目次を入れる",
        &[
            "目次を入れる",
            "目次を作り直す",
            "見出しに番号を振る",
            "見出しの番号を外す",
        ],
    ),
    (
        Menu::Edit,
        Submenu::Tidy,
        "検査の直しをまとめて当てる",
        &["検査の直しをまとめて当てる", "Markdown を整える"],
    ),
];

/// まとめた見出しの割り当て文字（同じメニューの中で重ねない）
fn group_access(which: Submenu) -> Option<char> {
    match which {
        Submenu::Open => Some('O'),
        Submenu::Compare => Some('D'),
        Submenu::Export => Some('P'),
        Submenu::Caret => Some('I'),
        Submenu::Lines => Some('L'),
        Submenu::Headings => Some('H'),
        Submenu::Tidy => Some('Y'),
        _ => None,
    }
}

fn label_of(item: &Item) -> Option<&str> {
    match item {
        Item::Action { label, .. } => Some(label.as_str()),
        _ => None,
    }
}

/// 右クリックのメニューに出すもの（拾う元のメニューと、項目の名前。`|` は区切り線）。
///
/// **メニューバーの項目から名前で拾う。** 打鍵の併記・押せるか・選んでいる印が
/// メニューバーと食い違わない。元に無い名前（設定で隠した表など）は飛ばす
const CONTEXT: [(Menu, &[Menu], &[&str]); 2] = [
    (
        Menu::EditorContext,
        &[Menu::Edit, Menu::Go],
        &[
            "取り消し",
            "やり直し",
            "|",
            "切り取り",
            "コピー",
            "貼り付け",
            "すべて選択",
            "|",
            "書式",
            "表",
            "選んだ範囲を変換",
            "|",
            "リンクを開く",
            "選んだ文字に印を付ける（目 grep）",
            "検索・置換…",
        ],
    ),
    (
        Menu::PreviewContext,
        &[Menu::Edit, Menu::View],
        &[
            "コピー",
            "|",
            "編集",
            "プレビュー",
            "分割",
            "WYSIWYG",
            "|",
            "目次",
            "拡大",
            "縮小",
        ],
    ),
];

/// 名前（押せる項目と、下の階層の見出し）
fn name_of(item: &Item) -> Option<&str> {
    match item {
        Item::Action { label, .. } => Some(label.as_str()),
        Item::Fold { label, .. } => Some(label),
        _ => None,
    }
}

/// 右クリックのメニューの中身
fn context_items(menu: Menu, context: Context<'_>) -> Vec<Item> {
    let Some((_, sources, names)) = CONTEXT.iter().find(|entry| entry.0 == menu) else {
        return Vec::new();
    };
    let flat: Vec<Item> = sources
        .iter()
        .flat_map(|source| flat_items(*source, context))
        .collect();
    let mut out: Vec<Item> = Vec::with_capacity(names.len());
    for name in names.iter() {
        if *name == "|" {
            out.push(Item::Separator);
            continue;
        }
        if let Some(item) = flat.iter().find(|item| name_of(item) == Some(*name)) {
            out.push(item.clone());
        }
    }
    // **プラグインが足した項目は、組み込みの項目の後ろ**（区切り線を挟む。重なった区切り線は `nest` が 1 つにする）
    let plugin_menu = if menu == Menu::PreviewContext {
        mdview_core::plugin::ContextMenu::Preview
    } else {
        mdview_core::plugin::ContextMenu::Editor
    };
    let added = context.plugins.context_items(
        context.keymap,
        plugin_menu,
        !context.busy && !context.read_only,
        context.has_selection,
    );
    if !added.is_empty() {
        out.push(Item::Separator);
        out.extend(added);
    }
    // **プレビューのコピーは、プレビューで選んだ文字だけ。** 編集メニューのままだと、分割の表示では
    // 行ごとのコピー（v3 R-17）で押せてしまい、押すと見ていない編集画面の行が写る
    if menu == Menu::PreviewContext {
        for item in &mut out {
            if name_of(item) == Some("コピー") {
                *item = item.clone().enabled(context.preview_selection);
            }
        }
    }
    out
}

/// 平らな並びを、まとまりごとに下の階層へ入れる（v3 R-05）。続く区切り線・端の区切り線は 1 つにする
fn nest(menu: Menu, flat: Vec<Item>, context: Context<'_>) -> Vec<Item> {
    let groups: Vec<_> = GROUPS.iter().filter(|group| group.0 == menu).collect();
    let mut out: Vec<Item> = Vec::with_capacity(flat.len());
    for item in &flat {
        let label = label_of(item);
        // この項目の所に置く見出し
        for (_, which, anchor, members) in &groups {
            if label != Some(*anchor) {
                continue;
            }
            let inside: Vec<&Item> = flat
                .iter()
                .filter(|item| label_of(item).is_some_and(|label| members.contains(&label)))
                .collect();
            if inside.is_empty() {
                continue;
            }
            let enabled = inside
                .iter()
                .any(|item| matches!(item, Item::Action { enabled: true, .. }));
            out.push(Item::Fold {
                label: which.label(),
                open: context.open_submenu == Some(*which),
                message: Message::ToggleSubmenu(*which),
                enabled,
                access: group_access(*which),
            });
        }
        if label.is_some_and(|label| groups.iter().any(|group| group.3.contains(&label))) {
            continue;
        }
        out.push(item.clone());
    }
    // 区切り線を整える
    let mut tidy: Vec<Item> = Vec::with_capacity(out.len());
    for item in out {
        let separator = matches!(item, Item::Separator);
        if separator && (tidy.is_empty() || matches!(tidy.last(), Some(Item::Separator))) {
            continue;
        }
        tidy.push(item);
    }
    while matches!(tidy.last(), Some(Item::Separator)) {
        tidy.pop();
    }
    tidy
}

/// まとめた下の階層の中身（平らな並びから名前で拾う。並びはまとまりに書いた順）
fn grouped_items(which: Submenu, context: Context<'_>) -> Option<Vec<Item>> {
    let (menu, _, _, members) = GROUPS.iter().find(|group| group.1 == which)?;
    let flat = flat_items(*menu, context);
    Some(
        members
            .iter()
            .filter_map(|name| {
                flat.iter()
                    .find(|item| label_of(item) == Some(*name))
                    .cloned()
            })
            .collect(),
    )
}

/// メニューの 1 項目。
#[derive(Debug, Clone)]
pub enum Item {
    /// 押せる項目
    Action {
        label: String,
        /// 併記する打鍵（`Ctrl + S` など）。無ければ空。
        ///
        /// **キー割り当ての表から作る**（v2.1.0 R-10）。利用者が変えたら変わる
        accel: String,
        message: Message,
        enabled: bool,
        /// いま選ばれている状態か（表示モードなど）
        checked: bool,
        /// 折りたたみの中身か（字下げして描く）
        indent: bool,
        /// 開いている間、この文字を押すと選べる（§7.2）
        access: Option<char>,
    },
    /// 区切り線
    Separator,
    /// 押せない見出し（並びの意味を示す。プラグインの名前も出すので持ち物の文字）
    Heading(String),
    /// 折りたたみの見出し（押すと開閉する）
    Fold {
        label: &'static str,
        open: bool,
        message: Message,
        enabled: bool,
        /// 開いている間、この文字を押すと開閉する（§7.2）
        access: Option<char>,
    },
}

impl Item {
    fn action(label: impl Into<String>, accel: impl Into<String>, message: Message) -> Self {
        Item::Action {
            label: label.into(),
            accel: accel.into(),
            message,
            enabled: true,
            checked: false,
            indent: false,
            access: None,
        }
    }

    /// 開いている間に押せる文字を割り当てる（§7.2）。
    ///
    /// **同じメニューの中で重ねない。** 重ねると、先に見つかったほうしか
    /// 選べず、押しても何も起きないように見える（試験で見ている）
    fn access(mut self, key: char) -> Self {
        if let Item::Action { access, .. } = &mut self {
            *access = Some(key);
        }
        self
    }

    fn enabled(mut self, value: bool) -> Self {
        if let Item::Action { enabled, .. } = &mut self {
            *enabled = value;
        }
        self
    }

    fn checked(mut self, value: bool) -> Self {
        if let Item::Action { checked, .. } = &mut self {
            *checked = value;
        }
        self
    }

    /// 折りたたみの中身として字下げする。
    fn indented(mut self) -> Self {
        if let Item::Action { indent, .. } = &mut self {
            *indent = true;
        }
        self
    }
}

/// メニューを組み立てるのに要る、いまの状態。
///
/// **App をそのまま渡さない。** 渡すと試験のために App を作ることになり、
/// 窓が要る。
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub mode: ViewMode,
    pub toc_visible: bool,
    pub scroll_sync: bool,
    /// 出力中・ダイアログを出している最中は、ファイル操作を止める
    pub busy: bool,
    /// 何かを選んでいるか（切り取り・コピーが押せるか）
    pub has_selection: bool,
    /// 選んでいなくても、行ごとに切り取り・コピーできるか（v3 R-17）
    pub line_copy: bool,
    /// プレビューで文字を選んでいるか（v2.2.0。**コピーだけ**押せる。切り取りは本文を変えるので押せない）
    pub preview_selection: bool,
    /// いまの文書に BOM が付いているか
    pub has_bom: bool,
    /// いまの文書の文字コード（§19.4）
    pub encoding: crate::io::Encoding,
    /// いまの文書の改行コード（§19.6）
    pub line_ending: crate::io::LineEnding,
    /// 開いているファイルが在るか（開き直せるか）
    pub has_path: bool,
    /// 開いている折りたたみ。**1 つだけ開く**
    pub open_submenu: Option<Submenu>,
    /// 最近開いたファイル（新しい順。§19.7）
    pub recent: &'a [std::path::PathBuf],
    /// 空白・タブ・改行の印を出しているか（§4.11）
    pub show_invisibles: bool,
    /// 怪しい文字を強調しているか（§4.12）
    pub show_gremlins: bool,
    /// 編集中の内容を定期的に退避するか（§18.3）
    pub autosave_draft: bool,
    /// いまのタブ幅（§4.10）
    pub tab_width: usize,
    /// いまの表示倍率（1.0 = 等倍。§4.13）
    pub zoom: f32,
    pub can_undo: bool,
    pub can_redo: bool,
    /// キー割り当て（R-10）。**併記する打鍵をここから出す**
    pub keymap: &'a Keymap,
    /// 表の整形を使うか（R-16。切っていればメニューに出さない）
    pub table_format: bool,
    /// 常に最前面か（R-02）
    pub on_top: bool,
    /// 集中モードか（v2.3.0 R-13）
    pub focus_mode: bool,
    /// Marp の文書をスライドに分けて見せているか（v2.4.0 R-07 7c。発表できるか）
    pub slides: bool,
    /// WYSIWYG を使うか（v2.5.0 R-01）
    pub wysiwyg: bool,
    /// 検査の直し・フォーマッターをメニューから当てるか（v2.5.0 R-03）
    pub tidy_menu: (bool, bool),
    /// 読み取り専用か（v2.1.3）
    pub read_only: bool,
    /// 畳んでいる見出しがあるか（R-20）
    pub has_folds: bool,
    /// 読み込んだプラグイン（プラグインのメニューに出す）
    pub plugins: &'a super::plugins::Plugins,
    /// 一般的なエディタに揃える手助けの状態（v3.4.0）
    pub aids: super::aids::MenuState,
}

impl Context<'_> {
    /// 操作に割り当たっている打鍵（メニューに併記する）。
    fn accel(&self, command: Command) -> String {
        self.keymap.accel(command)
    }
}

/// 手助けの操作の項目（v3.4.0）。名前・打鍵・押したときのメッセージを `AidCommand` から作る
fn aid_item(context: &Context<'_>, command: AidCommand) -> Item {
    Item::action(
        command.menu_label(),
        context.accel(Command::Aid(command)),
        command.message(),
    )
}

/// 1 つのメニューの中身（下の階層は見出しだけ。v3 R-05）。
pub fn items(menu: Menu, context: Context<'_>) -> Vec<Item> {
    nest(menu, flat_items(menu, context), context)
}

/// 1 つのメニューの、**まとめる前の平らな並び**（まとめた下の階層の中身もここに書く）。
fn flat_items(menu: Menu, context: Context<'_>) -> Vec<Item> {
    let c = |command: Command| context.accel(command);
    match menu {
        Menu::File => vec![
            Item::action("新規", c(Command::New), Message::File(FileCommand::New))
                .enabled(!context.busy)
                .access('N'),
            // **別の窓で開く**（R-09）。窓ごとに別のプロセスになる
            Item::action(
                "新しいウィンドウ",
                c(Command::NewWindow),
                Message::NewWindow,
            )
            .access('W'),
            Item::action("開く…", c(Command::Open), Message::File(FileCommand::Open))
                .enabled(!context.busy)
                .access('O'),
            // URL から開く（v2.4.0 R-09。読み取り専用で開く）
            Item::action("URL を開く…", c(Command::OpenUrl), Message::OpenUrlDialog)
                .enabled(!context.busy)
                .access('K'),
            Item::action(
                "新しいウィンドウで開く…",
                c(Command::OpenInNewWindow),
                Message::OpenInNewWindow,
            )
            .enabled(!context.busy)
            .access('L'),
            // **OS のダイアログが出せない環境がある**（§14.1）。
            // 自前のものをいつでも呼べるようにしておく
            Item::action(
                "アプリ内で開く…",
                c(Command::OpenInApp),
                Message::OpenBrowser,
            )
            .enabled(!context.busy)
            .access('I'),
            // **2 つの文書を比べる**（v2.3.0 R-02）
            Item::action(
                "ファイルを比べる…",
                c(Command::CompareFiles),
                Message::Diff(crate::app::diff::DiffMessage::OpenFiles { in_app: false }),
            )
            .enabled(!context.busy)
            .access('C'),
            Item::action(
                "アプリ内で選んで比べる…",
                c(Command::CompareFilesInApp),
                Message::Diff(crate::app::diff::DiffMessage::OpenFiles { in_app: true }),
            )
            .enabled(!context.busy),
            Item::action(
                "保存してある元と比べる",
                c(Command::CompareSaved),
                Message::Diff(crate::app::diff::DiffMessage::OpenSaved),
            )
            .enabled(!context.busy)
            .access('D'),
            // ローカル履歴の版と比べる（v3.5.0 R-10）
            aid_item(&context, AidCommand::LocalHistory)
                .enabled(!context.busy && context.aids.has_file),
            // クリップボードと比べる（v3.5.0 R-17）
            aid_item(&context, AidCommand::CompareClipboard).enabled(!context.busy),
            // フォルダーの比較・3 つのファイルのマージ（v2.6.0 R-04）
            Item::action(
                "フォルダーを比べる…",
                c(Command::CompareFolders),
                Message::Folder(crate::app::FolderMessage::Open),
            )
            .enabled(!context.busy),
            Item::action(
                "3 つのファイルをマージする…",
                c(Command::MergeFiles),
                Message::Merge(crate::app::MergeMessage::Open),
            )
            .enabled(!context.busy),
            // **パッチを編集中の文書に当てる**（v2.3.0 R-04）
            Item::action(
                "パッチを当てる…",
                c(Command::ApplyPatch),
                Message::Diff(crate::app::diff::DiffMessage::OpenPatch),
            )
            .enabled(!context.busy)
            .access('U'),
            Item::Fold {
                label: Submenu::Recent.label(),
                open: context.open_submenu == Some(Submenu::Recent),
                message: Message::ToggleSubmenu(Submenu::Recent),
                // **1 つも無ければ押せない。** 開いて空では何も伝わらない
                enabled: !context.recent.is_empty() && !context.busy,
                access: Some('R'),
            },
            Item::Separator,
            Item::action(
                "上書き保存",
                c(Command::Save),
                Message::File(FileCommand::Save),
            )
            .enabled(!context.busy)
            .access('S'),
            Item::action(
                "名前を付けて保存…",
                c(Command::SaveAs),
                Message::File(FileCommand::SaveAs),
            )
            .enabled(!context.busy)
            .access('A'),
            // ファイルの名前の変更・コピーを保存（v3.5.0 R-16）
            aid_item(&context, AidCommand::RenameFile)
                .enabled(!context.busy && context.aids.has_file),
            aid_item(&context, AidCommand::SaveCopy).enabled(!context.busy),
            // **BOM の有無は状態表示の隣で切り替えたくなる**ので、
            // ステータスバーに出している表記（§7.4）と同じ言葉にする
            Item::action(
                "BOM を付けて保存",
                c(Command::SaveWithBom),
                Message::File(FileCommand::SaveWithBom),
            )
            .enabled(!context.busy && !context.has_bom)
            .access('B'),
            // **文字コードと改行コードは 1 か所で選ぶ**（R-04）。
            // v2.0 の 3 つの折りたたみをまとめた
            Item::action(
                "文字コード・改行コード…",
                c(Command::Encoding),
                Message::OpenEncodingDialog,
            )
            .enabled(!context.busy)
            .access('E'),
            // パスのコピー・保存先のフォルダーを開く（v3.4.0 R-10）。**無題・URL では押せない**
            aid_item(&context, AidCommand::CopyPath).enabled(context.aids.has_file),
            aid_item(&context, AidCommand::RevealInFolder).enabled(context.aids.has_file),
            Item::Separator,
            Item::action(
                "PDF に出力…",
                c(Command::ExportPdf),
                Message::File(FileCommand::ExportPdf),
            )
            .enabled(!context.busy)
            .access('P'),
            Item::action(
                "HTML に出力…",
                c(Command::ExportHtml),
                Message::File(FileCommand::ExportHtml),
            )
            .enabled(!context.busy)
            .access('H'),
            // スライド（v2.4.0 R-07 7e）。**Marp の文書をスライドに分けて見せているときだけ**
            Item::action(
                "PPTX に出力（スライド）…",
                c(Command::ExportPptx),
                Message::File(FileCommand::ExportPptx),
            )
            .enabled(!context.busy && context.slides),
            Item::action(
                "スライドを書き出す…",
                c(Command::ExportSlides),
                Message::File(FileCommand::ExportSlides),
            )
            .enabled(!context.busy && context.slides),
            Item::Separator,
            // **頻繁に切り替えないものは設定画面へ移した**（R-03）
            Item::action("設定…", c(Command::Settings), Message::OpenSettings).access('T'),
            Item::Separator,
            Item::action("終了", "Alt + F4", Message::CloseRequested).access('X'),
        ],

        Menu::Edit => {
            let mut items = vec![
                Item::action("取り消し", c(Command::Undo), Message::Undo)
                    .enabled(context.can_undo)
                    .access('U'),
                Item::action("やり直し", c(Command::Redo), Message::Redo)
                    .enabled(context.can_redo)
                    .access('R'),
                Item::Separator,
                Item::action("切り取り", c(Command::Cut), Message::Cut)
                    .enabled(context.has_selection || context.line_copy)
                    .access('T'),
                Item::action("コピー", c(Command::Copy), Message::Copy)
                    .enabled(
                        context.has_selection || context.preview_selection || context.line_copy,
                    )
                    .access('C'),
                // **貼り付けはいつでも押せる。** クリップボードの中身は
                // 読みに行くまで分からず、毎回覗くと他のアプリの邪魔になる
                Item::action("貼り付け", c(Command::Paste), Message::Paste).access('P'),
                // 書式なしで貼る・HTML として写す（v3.5.0 R-07・R-08）
                aid_item(&context, AidCommand::PastePlain),
                // クリップボードの履歴から貼り付け（v3.5.0 R-14）
                aid_item(&context, AidCommand::ClipboardHistory),
                aid_item(&context, AidCommand::CopyAsHtml),
                Item::action("すべて選択", c(Command::SelectAll), Message::SelectAll).access('A'),
                // マルチカーソル（v3 R-11）
                Item::action(
                    "キャレットを上に足す",
                    c(Command::AddCaretAbove),
                    Message::AddCaret(false),
                ),
                Item::action(
                    "キャレットを下に足す",
                    c(Command::AddCaretBelow),
                    Message::AddCaret(true),
                ),
                Item::action(
                    "同じ語を選ぶ（次の 1 つ）",
                    c(Command::SelectNextOccurrence),
                    Message::SelectOccurrence(false),
                ),
                Item::action(
                    "同じ語を選ぶ（全部）",
                    c(Command::SelectAllOccurrences),
                    Message::SelectOccurrence(true),
                ),
                // 選択範囲の拡大・縮小（v3.5.0 R-04）
                aid_item(&context, AidCommand::ExpandSelection),
                aid_item(&context, AidCommand::ShrinkSelection),
                // 選んだ範囲を行ごとのキャレットに（v3.5.0 R-06）
                aid_item(&context, AidCommand::SplitIntoLines).enabled(context.has_selection),
                // 上書きモード（v3.4.0 R-17。Insert）
                aid_item(&context, AidCommand::ToggleOverwrite).checked(context.aids.overwrite),
                Item::Separator,
                Item::action(
                    "行の複製",
                    c(Command::DuplicateLine),
                    Message::DuplicateLine,
                )
                .access('D'),
                Item::action("行の削除", c(Command::DeleteLine), Message::DeleteLine).access('L'),
                Item::action("行の連結", c(Command::JoinLines), Message::JoinLines).access('J'),
                // 行の上下移動（v3.4.0 R-07）
                aid_item(&context, AidCommand::MoveLineUp),
                aid_item(&context, AidCommand::MoveLineDown),
                // 行末の空白を消す（v3.4.0 R-18）
                aid_item(&context, AidCommand::TrimTrailing),
                // 段落を詰め直す（v3.5.0 R-13）
                aid_item(&context, AidCommand::Reflow),
                Item::action("字下げ", "Tab", Message::Indent(true))
                    .enabled(context.has_selection)
                    .access('I'),
                Item::action("字下げを戻す", "Shift + Tab", Message::Indent(false))
                    .enabled(context.has_selection)
                    .access('O'),
                Item::Separator,
                // コメント（R-06）。**コードの中ならその言語の書き方**
                Item::action(
                    "行コメントの切替",
                    c(Command::LineComment),
                    Message::ToggleComment { block: false },
                )
                .access('M'),
                Item::action(
                    "ブロックコメントの切替",
                    c(Command::BlockComment),
                    Message::ToggleComment { block: true },
                )
                .access('K'),
                Item::Fold {
                    label: Submenu::Format.label(),
                    open: context.open_submenu == Some(Submenu::Format),
                    message: Message::ToggleSubmenu(Submenu::Format),
                    enabled: true,
                    access: Some('S'),
                },
                Item::Fold {
                    label: Submenu::Structure.label(),
                    open: context.open_submenu == Some(Submenu::Structure),
                    message: Message::ToggleSubmenu(Submenu::Structure),
                    enabled: true,
                    access: Some('G'),
                },
            ];
            // **表の整形を切っていたら出さない**（R-16）
            if context.table_format {
                items.push(Item::Fold {
                    label: Submenu::Table.label(),
                    open: context.open_submenu == Some(Submenu::Table),
                    message: Message::ToggleSubmenu(Submenu::Table),
                    enabled: true,
                    access: Some('E'),
                });
            }
            items.extend([
                Item::Separator,
                // **変換は選んだ範囲だけに効く。** 文書全体へ効くと、
                // 押し間違いを取り消すまで気づけない
                Item::Fold {
                    label: Submenu::Transform.label(),
                    open: context.open_submenu == Some(Submenu::Transform),
                    message: Message::ToggleSubmenu(Submenu::Transform),
                    enabled: context.has_selection,
                    access: Some('V'),
                },
                Item::Fold {
                    label: Submenu::Insert.label(),
                    open: context.open_submenu == Some(Submenu::Insert),
                    message: Message::ToggleSubmenu(Submenu::Insert),
                    enabled: true,
                    access: Some('N'),
                },
                Item::Separator,
                Item::action("検索・置換…", c(Command::Find), Message::OpenSearch).access('F'),
                // **スニペットを一覧から入れる**（v2.3.0 R-08）
                Item::action(
                    "スニペットを入れる…",
                    c(Command::InsertSnippet),
                    Message::OpenSnippetPicker,
                ),
                // 単語の補完（v3.4.0 R-05）
                aid_item(&context, AidCommand::WordComplete),
                // **目次と見出しの番号**（v2.3.0 R-10）
                Item::Separator,
                Item::action(
                    "目次を入れる",
                    c(Command::InsertToc),
                    Message::Toc(crate::app::TocCommand::Insert),
                ),
                Item::action(
                    "目次を作り直す",
                    c(Command::UpdateToc),
                    Message::Toc(crate::app::TocCommand::Update),
                ),
                Item::action(
                    "見出しに番号を振る",
                    c(Command::NumberHeadings),
                    Message::Toc(crate::app::TocCommand::Number),
                ),
                Item::action(
                    "見出しの番号を外す",
                    c(Command::UnnumberHeadings),
                    Message::Toc(crate::app::TocCommand::Unnumber),
                ),
                // **選んだ文字を目 grep に足す**（v2.3.0 R-05 C-3）
                Item::action(
                    "選んだ文字に印を付ける（目 grep）",
                    c(Command::EyeMarkSelection),
                    Message::EyeMarkSelection,
                ),
                // 検査の直しとフォーマッター（v2.5.0 R-03）。**メニューから当てない設定なら押せない**
                Item::action(
                    "検査の直しをまとめて当てる",
                    c(Command::LintFixAll),
                    Message::Tidy(
                        crate::render::TidyTool::Lint,
                        crate::render::TidyTrigger::Menu,
                    ),
                )
                .enabled(context.tidy_menu.0),
                Item::action(
                    "Markdown を整える",
                    c(Command::FormatDocument),
                    Message::Tidy(
                        crate::render::TidyTool::Format,
                        crate::render::TidyTrigger::Menu,
                    ),
                )
                .enabled(context.tidy_menu.1),
                // キーボードマクロ（v3.4.0 R-19）。名前は割り当ての画面・コマンドパレットと揃え、記録中は印を付ける
                Item::Separator,
                aid_item(&context, AidCommand::MacroRecord).checked(context.aids.recording),
                aid_item(&context, AidCommand::MacroPlay)
                    .enabled(context.aids.has_macro && !context.aids.recording),
            ]);
            items
        }

        Menu::View => vec![
            // **メニューにある操作を名前で探して実行する**（v2.4.0 R-02）
            Item::action(
                "コマンドパレット…",
                c(Command::Palette),
                Message::OpenCommandPalette,
            )
            .access('C'),
            // **Markdown の検査の一覧**（v2.3.0 R-11）
            Item::action(
                "Markdown の検査の一覧",
                c(Command::LintPanel),
                Message::Lint(crate::app::LintMessage::TogglePanel),
            ),
            Item::action(
                "編集",
                c(Command::ViewEdit),
                Message::SetMode(ViewMode::Edit),
            )
            .checked(context.mode == ViewMode::Edit)
            .access('E'),
            Item::action(
                "プレビュー",
                c(Command::ViewPreview),
                Message::SetMode(ViewMode::Preview),
            )
            .checked(context.mode == ViewMode::Preview)
            .access('P'),
            Item::action(
                "分割",
                c(Command::ViewSplit),
                Message::SetMode(ViewMode::Split),
            )
            .checked(context.mode == ViewMode::Split)
            .access('S'),
            // 描いた文字の上で直す（v2.5.0 R-01）。**設定で切っていれば出さない**
            Item::action(
                "WYSIWYG",
                c(Command::ViewWysiwyg),
                Message::SetMode(ViewMode::Wysiwyg),
            )
            .checked(context.mode == ViewMode::Wysiwyg)
            .enabled(context.wysiwyg)
            .access('G'),
            Item::Separator,
            Item::action("目次", c(Command::ToggleToc), Message::ToggleToc)
                .checked(context.toc_visible)
                .access('T'),
            // **分割のときだけ効く**（片方しか見えていないなら相手がいない）
            Item::action(
                "スクロール同期",
                c(Command::ToggleSync),
                Message::ToggleSync,
            )
            .enabled(context.mode == ViewMode::Split)
            .checked(context.scroll_sync)
            .access('Y'),
            Item::Separator,
            Item::action(
                "空白・タブ・改行を表示",
                c(Command::ToggleInvisibles),
                Message::ToggleInvisibles,
            )
            .checked(context.show_invisibles)
            .access('W'),
            // 編集画面を上下に分ける（v3.4.0 R-15）
            aid_item(&context, AidCommand::SplitEditor).checked(context.aids.split),
            // 文書の統計（v3.5.0 R-05）
            aid_item(&context, AidCommand::DocumentStats),
            Item::Separator,
            // **倍率は数で出す。** 「拡大」だけでは、いまどこに居るのか分からない
            Item::action("拡大", c(Command::ZoomIn), Message::ZoomIn)
                .enabled(context.zoom < super::ZOOM_MAX)
                .access('I'),
            Item::action("縮小", c(Command::ZoomOut), Message::ZoomOut)
                .enabled(context.zoom > super::ZOOM_MIN)
                .access('O'),
            Item::action(
                format!(
                    "等倍に戻す（いま {}%）",
                    (context.zoom * 100.0).round() as i32
                ),
                c(Command::ZoomReset),
                Message::ZoomReset,
            )
            .enabled((context.zoom - 1.0).abs() > f32::EPSILON)
            .access('R'),
            Item::Separator,
            // その場で切り替える（R-02）。起動時の扱いは設定画面で決める
            Item::action(
                "常に最前面に表示",
                c(Command::AlwaysOnTop),
                Message::ToggleAlwaysOnTop,
            )
            .checked(context.on_top)
            .access('F'),
            // **全画面にして本文だけにする**（v2.3.0 R-13）。Esc でも出られる
            Item::action(
                "集中モード",
                c(Command::FocusMode),
                Message::ToggleFocusMode,
            )
            .checked(context.focus_mode)
            .access('U'),
            // **Marp の文書を 1 枚ずつ全画面で見せる**（v2.4.0 R-07 7c）。Esc で終わる
            Item::action(
                "発表（スライド）",
                c(Command::Present),
                Message::TogglePresentation,
            )
            .enabled(context.slides),
            // **見るだけに使う**（v2.1.3）。起動引数 `-r` / `--readonly` でも入る
            Item::action(
                "読み取り専用",
                c(Command::ReadOnly),
                Message::ToggleReadOnly,
            )
            .checked(context.read_only)
            .access('L'),
        ],

        // 移動（R-07 / R-18 / R-19 / R-20）
        Menu::Go => vec![
            Item::Heading("定義と参照".to_owned()),
            Item::action(
                "定義へ移動",
                c(Command::Definition),
                Message::Seek(crate::app::Seek::Definition),
            )
            .access('D'),
            Item::action(
                "型定義へ移動",
                c(Command::TypeDefinition),
                Message::Seek(crate::app::Seek::TypeDefinition),
            )
            .access('T'),
            Item::action(
                "宣言へ移動",
                c(Command::Declaration),
                Message::Seek(crate::app::Seek::Declaration),
            )
            .access('C'),
            Item::action(
                "実装へ移動",
                c(Command::Implementation),
                Message::Seek(crate::app::Seek::Implementation),
            )
            .access('I'),
            Item::action(
                "参照を探す",
                c(Command::References),
                Message::Seek(crate::app::Seek::References),
            )
            .access('R'),
            Item::Separator,
            Item::action(
                "対応する括弧へ",
                c(Command::MatchBracket),
                Message::MatchBracket,
            )
            .access('B'),
            Item::action(
                "閉じ括弧へ移動",
                c(Command::ClosingBracket),
                Message::ClosingBracket,
            )
            .access('K'),
            Item::action("指定行へジャンプ…", c(Command::GotoLine), Message::OpenGoto).access('G'),
            // 戻る・進む（v3.4.0 R-13）
            aid_item(&context, AidCommand::NavigateBack).enabled(context.aids.can_back),
            aid_item(&context, AidCommand::NavigateForward).enabled(context.aids.can_forward),
            Item::Separator,
            // ブックマーク（v3.4.0 R-12）
            aid_item(&context, AidCommand::ToggleBookmark),
            aid_item(&context, AidCommand::NextBookmark).enabled(context.aids.has_bookmarks),
            aid_item(&context, AidCommand::PreviousBookmark).enabled(context.aids.has_bookmarks),
            aid_item(&context, AidCommand::ClearBookmarks).enabled(context.aids.has_bookmarks),
            Item::Separator,
            Item::action(
                "前の見出しへ",
                c(Command::PreviousHeading),
                Message::HeadingStep(false),
            )
            .access('P'),
            Item::action(
                "次の見出しへ",
                c(Command::NextHeading),
                Message::HeadingStep(true),
            )
            .access('N'),
            Item::action(
                "見出しへ移動…",
                c(Command::GotoHeading),
                Message::OpenHeadingPicker,
            )
            .access('H'),
            Item::Separator,
            Item::action(
                "リンクを開く",
                c(Command::OpenLink),
                Message::OpenLinkAtCaret,
            )
            .access('L'),
            Item::action(
                "リンク切れを検査",
                c(Command::CheckLinks),
                Message::CheckLinks,
            )
            .access('E'),
            Item::Separator,
            Item::action("この見出しを畳む", c(Command::Fold), Message::Fold).access('F'),
            Item::action("この見出しを開く", c(Command::Unfold), Message::Unfold)
                .enabled(context.has_folds)
                .access('O'),
            Item::action("すべて畳む", c(Command::FoldAll), Message::FoldAll).access('A'),
            Item::action("すべて開く", c(Command::UnfoldAll), Message::UnfoldAll)
                .enabled(context.has_folds)
                .access('U'),
        ],

        Menu::Plugins => context
            .plugins
            .menu_items(context.keymap, !context.busy && !context.read_only),

        // 右クリックのメニュー。区切り線の重なりは `nest` が 1 つにする
        Menu::EditorContext | Menu::PreviewContext => context_items(menu, context),

        Menu::Help => vec![
            // 打鍵の一覧（v3 R-16）
            Item::action(
                "打鍵の一覧",
                context.accel(Command::KeyList),
                Message::ToggleKeyList,
            )
            .access('K'),
            Item::action(
                "このアプリについて…",
                context.accel(Command::About),
                Message::OpenAbout,
            )
            .access('A'),
        ],
    }
}

/// 保存するときに選べる組み合わせ（§19.4）。
///
/// **BOM の有無まで含めて並べる。** 「UTF-8」と「UTF-8N」を別の項目に
/// するのは TeraPad と同じで、選んだものがそのまま結果になる
fn save_choices() -> Vec<(&'static str, crate::io::Encoding, bool)> {
    use crate::io::Encoding;
    vec![
        ("UTF-8（BOM あり）", Encoding::Utf8, true),
        ("UTF-8（BOM なし）", Encoding::Utf8, false),
        ("Shift_JIS", Encoding::ShiftJis, false),
        ("EUC-JP", Encoding::EucJp, false),
        ("JIS", Encoding::Iso2022Jp, false),
        ("UTF-16LE（BOM あり）", Encoding::Utf16Le, true),
        ("UTF-16BE（BOM あり）", Encoding::Utf16Be, true),
    ]
}

/// 折りたたみの中身（§19.6）。
pub(super) fn submenu_items(which: Submenu, context: Context<'_>) -> Vec<Item> {
    // まとめた下の階層（v3 R-05）
    if let Some(items) = grouped_items(which, context) {
        return items;
    }
    match which {
        Submenu::Open
        | Submenu::Compare
        | Submenu::Export
        | Submenu::Caret
        | Submenu::Lines
        | Submenu::Headings
        | Submenu::Tidy => Vec::new(),
        Submenu::ReopenAs => crate::io::Encoding::ALL
            .iter()
            .map(|encoding| {
                Item::action(encoding.label(), "", Message::ReopenAs(*encoding))
                    .enabled(context.has_path && !context.busy)
                    .checked(context.encoding == *encoding)
                    .indented()
            })
            .collect(),
        // まとまり（文字の種類・空白・行・符号化）の間に区切り線を挟む
        Submenu::Transform => {
            let mut out = Vec::new();
            let mut group = None;
            for which in crate::edit::transform::Transform::ALL {
                if group.is_some_and(|g| g != which.group()) {
                    out.push(Item::Separator);
                }
                group = Some(which.group());
                out.push(
                    Item::action(
                        which.label(),
                        context.accel(Command::Transform(which)),
                        Message::Transform(which),
                    )
                    .enabled(context.has_selection)
                    .indented(),
                );
            }
            out
        }
        Submenu::LineEnding => crate::io::LineEnding::ALL
            .iter()
            .map(|ending| {
                Item::action(ending.label(), "", Message::SaveWithLineEnding(*ending))
                    .enabled(!context.busy)
                    .checked(context.line_ending == *ending)
                    .indented()
            })
            .collect(),
        Submenu::TabWidth => TAB_WIDTHS
            .iter()
            .map(|width| {
                Item::action(format!("{width} 桁"), "", Message::SetTabWidth(*width))
                    .checked(context.tab_width == *width)
                    .indented()
            })
            .collect(),
        Submenu::Recent => {
            let mut items: Vec<Item> = context
                .recent
                .iter()
                .map(|path| {
                    // **見えるのは名前だけにする。** 長い共有フォルダのパスは
                    // メニューの幅を超えて読めない
                    let label = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    Item::action(label, "", Message::OpenRecent(path.clone()))
                        .enabled(!context.busy)
                        .indented()
                })
                .collect();
            // **消す口を末尾に置く**（R-12）
            items.push(Item::action("一覧を消す", "", Message::ClearRecent).indented());
            items
        }
        Submenu::Format => {
            let c = |command: Command| context.accel(command);
            vec![
                Item::action(
                    "太字",
                    c(Command::Bold),
                    Message::Format(crate::app::FormatKind::Bold),
                )
                .indented(),
                Item::action(
                    "斜体",
                    c(Command::Italic),
                    Message::Format(crate::app::FormatKind::Italic),
                )
                .indented(),
                Item::action(
                    "インラインコード",
                    c(Command::InlineCode),
                    Message::Format(crate::app::FormatKind::Code),
                )
                .indented(),
                Item::action(
                    "リンク",
                    c(Command::Link),
                    Message::Format(crate::app::FormatKind::Link),
                )
                .indented(),
            ]
        }
        Submenu::Structure => {
            use crate::render::Restructure as R;
            let item = |command: Command, message: R| {
                Item::action(
                    command.label(),
                    context.accel(command),
                    Message::Restructure(message),
                )
                .indented()
            };
            vec![
                item(Command::ItemIndent, R::Indent { outdent: false }),
                item(Command::ItemOutdent, R::Indent { outdent: true }),
                item(Command::RenumberList, R::Renumber),
                item(Command::ToggleTask, R::ToggleTask),
                item(Command::PromoteHeading, R::Heading { promote: true }),
                item(Command::DemoteHeading, R::Heading { promote: false }),
                item(Command::SectionUp, R::MoveSection { up: true }),
                item(Command::SectionDown, R::MoveSection { up: false }),
            ]
        }
        Submenu::Table => vec![
            Item::action(
                "表を整形",
                context.accel(Command::FormatTable),
                Message::FormatTable,
            )
            .indented(),
            Item::action(
                "表に行を足す",
                context.accel(Command::TableAddRow),
                Message::TableAddRow,
            )
            .indented(),
            Item::action(
                "表に列を足す",
                context.accel(Command::TableAddColumn),
                Message::TableAddColumn,
            )
            .indented(),
        ]
        .into_iter()
        // キャレットのあるセルに当てる組み替え（v2.5.1 R-01）
        .chain(crate::render::TableEdit::ALL.iter().map(|edit| {
            Item::action(
                edit.label(),
                context.accel(Command::Table(*edit)),
                Message::TableEdit(*edit),
            )
            .indented()
        }))
        .collect(),
        Submenu::Insert => crate::edit::datetime::Stamp::ALL
            .iter()
            .map(|stamp| {
                Item::action(
                    stamp.label(),
                    context.accel(Command::Insert(*stamp)),
                    Message::InsertStamp(*stamp),
                )
                .indented()
            })
            .collect(),
        Submenu::SaveWithEncoding => save_choices()
            .into_iter()
            .map(|(label, encoding, has_bom)| {
                Item::action(label, "", Message::SaveWithEncoding(encoding, has_bom))
                    .enabled(!context.busy)
                    // いまの形と同じものに印を付ける
                    .checked(
                        context.encoding == encoding
                            && (!encoding.supports_bom() || context.has_bom == has_bom),
                    )
                    .indented()
            })
            .collect(),
    }
}

/// 割り当て文字から、押せる項目のメッセージを探す（§7.2）。
///
/// **押せない項目は選ばない。** 押せるように見えて何も起きないほうが
/// 分かりにくい。大文字小文字は区別しない。
pub fn find_access(menu: Menu, context: Context<'_>, key: char) -> Option<Message> {
    let key = key.to_ascii_uppercase();
    // **下の階層を開いていれば、その中から**（v3 R-05。下の階層の中にも割り当て文字を置ける）
    let shown = match context.open_submenu {
        Some(which) if items(menu, context).iter().any(|item| matches!(item, Item::Fold { message: Message::ToggleSubmenu(open), .. } if *open == which)) => {
            submenu_items(which, context)
        }
        _ => items(menu, context),
    };
    shown.into_iter().find_map(|item| match item {
        Item::Action {
            message,
            enabled: true,
            access: Some(found),
            ..
        }
        | Item::Fold {
            message,
            enabled: true,
            access: Some(found),
            ..
        } if found.to_ascii_uppercase() == key => Some(message),
        _ => None,
    })
}

/// 折りたたみを開いた状態を反映した並びにする。
///
/// **開いているものの直後へ差し込む。** 別の場所へ出すと、
/// どの見出しの中身なのか分からない
///
/// **v3 R-05 から差し込まない**（下の階層は横へ開く別の欄に出す）。呼ぶ所を残すために、並びをそのまま返す
pub fn expand(items: Vec<Item>, _context: Context<'_>) -> Vec<Item> {
    items
}

/// 選べるタブ幅（§4.10）。**TeraPad と同じ並び**
const TAB_WIDTHS: [usize; 4] = [1, 2, 4, 8];

/// 出力の形式（メニューから渡す用）。
pub fn format_of(command: FileCommand) -> Option<Format> {
    match command {
        FileCommand::ExportPdf => Some(Format::Pdf),
        FileCommand::ExportHtml => Some(Format::Html),
        FileCommand::ExportPptx => Some(Format::Pptx),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keymap() -> &'static Keymap {
        static KEYMAP: std::sync::OnceLock<Keymap> = std::sync::OnceLock::new();
        KEYMAP.get_or_init(|| Keymap::new(&std::collections::BTreeMap::new()))
    }

    fn context() -> Context<'static> {
        Context {
            mode: ViewMode::Split,
            toc_visible: true,
            scroll_sync: true,
            busy: false,
            has_selection: true,
            line_copy: true,
            preview_selection: false,
            has_bom: false,
            encoding: crate::io::Encoding::Utf8,
            line_ending: crate::io::LineEnding::Lf,
            has_path: true,
            open_submenu: None,
            recent: &[],
            show_invisibles: false,
            show_gremlins: true,
            autosave_draft: true,
            tab_width: 4,
            zoom: 1.0,
            can_undo: true,
            can_redo: true,
            keymap: keymap(),
            table_format: true,
            on_top: false,
            focus_mode: false,
            slides: false,
            wysiwyg: true,
            tidy_menu: (true, true),
            read_only: false,
            has_folds: true,
            plugins: plugins(),
            aids: crate::app::aids::MenuState {
                has_file: true,
                ..Default::default()
            },
        }
    }

    fn plugins() -> &'static crate::app::plugins::Plugins {
        static PLUGINS: std::sync::OnceLock<crate::app::plugins::Plugins> =
            std::sync::OnceLock::new();
        PLUGINS.get_or_init(crate::app::plugins::Plugins::default)
    }

    /// 上の階層と、下の階層の中身を並べたもの（v3 R-05。試験は名前で探すので、どこにあっても見つかる）
    fn every(menu: Menu, context: Context<'_>) -> Vec<Item> {
        let mut out = Vec::new();
        for item in items(menu, context) {
            if let Item::Fold {
                message: Message::ToggleSubmenu(which),
                ..
            } = &item
            {
                let inside = submenu_items(*which, context);
                out.push(item);
                out.extend(inside);
            } else {
                out.push(item);
            }
        }
        out
    }

    fn labels(menu: Menu, context: Context<'_>) -> Vec<String> {
        every(menu, context)
            .into_iter()
            .filter_map(|item| match item {
                Item::Action { label, .. } => Some(label),
                Item::Separator | Item::Heading(_) | Item::Fold { .. } => None,
            })
            .collect()
    }

    fn find(menu: Menu, context: Context<'_>, label: &str) -> Item {
        every(menu, context)
            .into_iter()
            .find(|item| matches!(item, Item::Action { label: l, .. } if l == label))
            .unwrap_or_else(|| panic!("{label} が無い"))
    }

    fn is_enabled(item: &Item) -> bool {
        matches!(item, Item::Action { enabled: true, .. })
    }

    fn is_checked(item: &Item) -> bool {
        matches!(item, Item::Action { checked: true, .. })
    }

    /// そのメニューで割り当てられている文字を集める（**欄ごと**。上の階層と、開いている下の階層）。
    fn access_keys(menu: Menu, context: Context<'_>) -> Vec<char> {
        let shown = match context.open_submenu {
            Some(which) => submenu_items(which, context),
            None => items(menu, context),
        };
        shown
            .into_iter()
            .filter_map(|item| match item {
                Item::Action { access, .. } | Item::Fold { access, .. } => access,
                _ => None,
            })
            .collect()
    }

    /// **同じメニューの中で重ねない**（§7.2）。
    ///
    /// 重ねると、先に見つかったほうしか選べず、
    /// 押しても何も起きないように見える
    #[test]
    fn access_keys_are_unique_within_a_menu() {
        // 右クリックのメニューも見る（拾ってきた項目の割り当てが重なり得る）
        for menu in Menu::ALL
            .into_iter()
            .chain([Menu::EditorContext, Menu::PreviewContext])
        {
            // 折りたたみを開いた状態でも重ならないことを見る
            for open in [
                None,
                Some(Submenu::Recent),
                Some(Submenu::ReopenAs),
                Some(Submenu::SaveWithEncoding),
                Some(Submenu::Transform),
                Some(Submenu::Insert),
                Some(Submenu::TabWidth),
                Some(Submenu::Format),
                Some(Submenu::Table),
                Some(Submenu::Structure),
            ] {
                let context = Context {
                    open_submenu: open,
                    ..context()
                };
                let keys = access_keys(menu, context);
                let mut seen = keys.clone();
                seen.sort_unstable();
                seen.dedup();
                assert_eq!(seen.len(), keys.len(), "{} で重複: {keys:?}", menu.label());
            }
        }
    }

    /// **見出しの割り当ても重ねない。**
    #[test]
    fn the_menu_bar_access_keys_are_unique() {
        let mut keys: Vec<char> = Menu::ALL.iter().map(|m| m.access()).collect();
        let count = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), count, "見出しの割り当てが重なっている");
    }

    /// 割り当て文字から項目を引ける（大文字小文字は区別しない）。
    #[test]
    fn an_access_key_finds_its_item() {
        for key in ['n', 'N'] {
            assert!(
                matches!(
                    find_access(Menu::File, context(), key),
                    Some(Message::File(FileCommand::New))
                ),
                "{key} で新規が引けない"
            );
        }
    }

    /// **押せない項目は選ばない。** 押せるように見えて何も起きないほうが分かりにくい
    #[test]
    fn a_disabled_item_is_not_found() {
        let busy = Context {
            busy: true,
            ..context()
        };
        assert!(find_access(Menu::File, busy, 'n').is_none());
    }

    /// 割り当ての無い文字では何も起きない。
    #[test]
    fn an_unassigned_key_finds_nothing() {
        assert!(find_access(Menu::File, context(), '9').is_none());
    }

    /// 見出しが並ぶ（§7.2）。
    #[test]
    fn the_menu_bar_lists_every_menu() {
        assert_eq!(Menu::ALL.len(), 6);
        assert_eq!(Menu::File.label(), "ファイル");
        // 右クリックのメニューはメニューバーに並べない
        assert!(!Menu::ALL.iter().any(|menu| menu.is_context()));
    }

    /// 右クリックのメニューに書いた名前は、元のメニューにある（名前を変えたら気づく）
    #[test]
    fn the_context_menus_find_every_name() {
        let full = Context {
            table_format: true,
            wysiwyg: true,
            ..context()
        };
        for (menu, _, names) in CONTEXT {
            let shown = items(menu, full);
            for name in names.iter().filter(|name| **name != "|") {
                assert!(
                    shown.iter().any(|item| name_of(item) == Some(*name)),
                    "{} に {name} が無い",
                    menu.label()
                );
            }
            // 区切り線は端に置かず、続けない
            assert!(!matches!(shown.first(), Some(Item::Separator)));
            assert!(!matches!(shown.last(), Some(Item::Separator)));
        }
        // 表の整形を切っていれば表は出さない（区切り線も重ねない）
        let shown = items(
            Menu::EditorContext,
            Context {
                table_format: false,
                ..context()
            },
        );
        assert!(!shown.iter().any(|item| name_of(item) == Some("表")));
        assert!(!shown
            .windows(2)
            .any(|pair| matches!(pair, [Item::Separator, Item::Separator])));
    }

    /// 編集画面の右クリック: 選んでいなければ切り取り・コピーは押せない（行ごとに写す設定を切ったとき）
    #[test]
    fn the_editor_context_menu_follows_the_selection() {
        let none = Context {
            has_selection: false,
            line_copy: false,
            ..context()
        };
        assert!(!is_enabled(&find(Menu::EditorContext, none, "切り取り")));
        assert!(is_enabled(&find(Menu::EditorContext, none, "貼り付け")));
        let some = Context {
            has_selection: true,
            ..none
        };
        assert!(is_enabled(&find(Menu::EditorContext, some, "切り取り")));
        // プレビューで選んでいればコピーだけ押せる
        let preview = Context {
            preview_selection: true,
            ..none
        };
        assert!(is_enabled(&find(Menu::PreviewContext, preview, "コピー")));
        // 編集画面で選んでいても・行ごとに写せても、プレビューで選んでいなければ押せない
        let editor_only = Context {
            has_selection: true,
            line_copy: true,
            ..none
        };
        assert!(!is_enabled(&find(
            Menu::PreviewContext,
            editor_only,
            "コピー"
        )));
        assert!(is_checked(&find(
            Menu::PreviewContext,
            Context {
                mode: ViewMode::Split,
                ..none
            },
            "分割"
        )));
    }

    /// **文字コードと改行コードは 1 つのダイアログにまとめた**（R-04）。
    #[test]
    fn the_encodings_are_one_dialog() {
        let folds: Vec<&'static str> = items(Menu::File, context())
            .iter()
            .filter_map(|item| match item {
                Item::Fold { label, .. } => Some(*label),
                _ => None,
            })
            .collect();
        // 文字コードの折りたたみは無い（下の階層は、開く・最近使ったファイル・比べる・出力。v3 R-05）
        assert_eq!(
            folds,
            [
                Submenu::Open.label(),
                Submenu::Recent.label(),
                Submenu::Compare.label(),
                Submenu::Export.label()
            ]
        );
        assert!(labels(Menu::File, context())
            .iter()
            .any(|l| l == "文字コード・改行コード…"));
    }

    /// **併記する打鍵は割り当ての表から出る**（R-10）。
    #[test]
    fn accelerators_come_from_the_keymap() {
        match find(Menu::File, context(), "上書き保存") {
            Item::Action { accel, .. } => assert_eq!(accel, "Ctrl + S"),
            other => panic!("{other:?}"),
        }
        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert("save".to_owned(), "Ctrl+Alt+S".to_owned());
        let changed = Keymap::new(&overrides);
        let context = Context {
            keymap: &changed,
            ..context()
        };
        match find(Menu::File, context, "上書き保存") {
            Item::Action { accel, .. } => assert_eq!(accel, "Ctrl + Alt + S"),
            other => panic!("{other:?}"),
        }
    }

    /// **表の整形を切ったらメニューから消える**（R-16）。
    #[test]
    fn the_table_menu_follows_the_setting() {
        let has_table = |context: Context<'_>| {
            items(Menu::Edit, context).iter().any(
                |item| matches!(item, Item::Fold { label, .. } if *label == Submenu::Table.label()),
            )
        };
        assert!(has_table(context()));
        assert!(!has_table(Context {
            table_format: false,
            ..context()
        }));
    }

    /// 移動のメニューに定義・参照・見出し・折りたたみが並ぶ（R-07 / R-18 / R-20）。
    #[test]
    fn the_go_menu_has_the_navigation() {
        let labels = labels(Menu::Go, context());
        for wanted in [
            "定義へ移動",
            "型定義へ移動",
            "宣言へ移動",
            "実装へ移動",
            "参照を探す",
            "閉じ括弧へ移動",
            "前の見出しへ",
            "リンク切れを検査",
            "すべて畳む",
        ] {
            assert!(labels.iter().any(|l| l == wanted), "{wanted} が無い");
        }
    }

    /// **頻繁に切り替えないものは設定画面へ移した**（R-03）。
    #[test]
    fn rarely_changed_items_moved_to_settings() {
        let view = labels(Menu::View, context());
        assert!(!view.iter().any(|l| l.starts_with("外観")));
        assert!(!view.iter().any(|l| l == "怪しい文字を強調"));
        let file = labels(Menu::File, context());
        assert!(!file.iter().any(|l| l == "異常終了に備えて退避する"));
        assert!(file.iter().any(|l| l == "設定…"));
    }

    /// 最近使ったファイルの末尾に「一覧を消す」がある（R-12）。
    #[test]
    fn the_recent_list_can_be_cleared() {
        let recent = [std::path::PathBuf::from("C:/a.md")];
        let open = Context {
            recent: &recent,
            open_submenu: Some(Submenu::Recent),
            ..context()
        };
        let shown = submenu_items(Submenu::Recent, open);
        assert!(shown.iter().any(|item| matches!(
            item,
            Item::Action {
                message: Message::ClearRecent,
                ..
            }
        )));
    }

    /// ファイルの操作が一通り入る。
    #[test]
    fn the_file_menu_covers_the_file_operations() {
        let labels = labels(Menu::File, context());
        for part in ["新規", "開く…", "上書き保存", "PDF に出力…", "終了"] {
            assert!(
                labels.iter().any(|l| l == part),
                "{part} が無い: {labels:?}"
            );
        }
    }

    /// **出力中はファイル操作を止める。** 同じ先へ二重に書かない
    #[test]
    fn file_actions_are_disabled_while_busy() {
        let busy = Context {
            busy: true,
            ..context()
        };
        assert!(!is_enabled(&find(Menu::File, busy, "開く…")));
        // 終了は止めない（確認は別に出る）
        assert!(is_enabled(&find(Menu::File, busy, "終了")));
    }

    /// いま選んでいるものに印が付く。
    #[test]
    fn the_current_mode_is_checked() {
        let context = Context {
            mode: ViewMode::Preview,
            ..context()
        };
        assert!(is_checked(&find(Menu::View, context, "プレビュー")));
        assert!(!is_checked(&find(Menu::View, context, "編集")));
    }

    /// **スクロール同期は分割のときだけ効く**（§16.14）。
    #[test]
    fn scroll_sync_is_only_available_in_split() {
        let split = context();
        assert!(is_enabled(&find(Menu::View, split, "スクロール同期")));

        let edit = Context {
            mode: ViewMode::Edit,
            ..context()
        };
        assert!(!is_enabled(&find(Menu::View, edit, "スクロール同期")));
    }

    /// **戻せないときは押せない。** 押せるのに何も起きないほうが分かりにくい
    #[test]
    fn undo_is_disabled_when_there_is_nothing_to_undo() {
        let empty = Context {
            can_undo: false,
            can_redo: false,
            ..context()
        };
        assert!(!is_enabled(&find(Menu::Edit, empty, "取り消し")));
        assert!(!is_enabled(&find(Menu::Edit, empty, "やり直し")));
        // 検索はいつでも押せる
        assert!(is_enabled(&find(Menu::Edit, empty, "検索・置換…")));
    }

    /// **選んでいないときは切り取り・コピーが押せない**（行ごとに写す設定を切っているとき）。
    /// 押せるのに何も起きないほうが分かりにくい。行ごとに写す設定（v3 R-17。既定）なら押せる
    #[test]
    fn cut_and_copy_need_a_selection() {
        let nothing = Context {
            has_selection: false,
            line_copy: false,
            ..context()
        };
        assert!(!is_enabled(&find(Menu::Edit, nothing, "切り取り")));
        assert!(!is_enabled(&find(Menu::Edit, nothing, "コピー")));
        let lines = Context {
            line_copy: true,
            ..nothing
        };
        assert!(is_enabled(&find(Menu::Edit, lines, "切り取り")));
        assert!(is_enabled(&find(Menu::Edit, lines, "コピー")));
        // 貼り付けは中身が分からないので止めない
        assert!(is_enabled(&find(Menu::Edit, nothing, "貼り付け")));
    }

    /// 戻せるときは押せる。
    #[test]
    fn undo_is_enabled_when_there_is_something_to_undo() {
        assert!(is_enabled(&find(Menu::Edit, context(), "取り消し")));
    }

    /// **すでに BOM が付いていたら押せない。**
    /// 押しても何も変わらないのに「付けた」と思わせない
    #[test]
    fn adding_a_bom_is_offered_only_when_there_is_none() {
        assert!(is_enabled(&find(Menu::File, context(), "BOM を付けて保存")));

        let with_bom = Context {
            has_bom: true,
            ..context()
        };
        assert!(!is_enabled(&find(Menu::File, with_bom, "BOM を付けて保存")));
    }
}
