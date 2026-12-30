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
    /// 検索（v3.5.1。編集から分けた）
    Search,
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
    pub const ALL: [Menu; 7] = [
        Menu::File,
        Menu::Edit,
        Menu::Search,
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
            Menu::Search => 'S',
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
            Menu::Search => "検索",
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
    /// 貼り付け・コピーの形式（v3.5.1。書式なし・履歴から・HTML として）
    PasteAs,
    /// コメント（v3.5.1。行・ブロック）
    Comment,
    /// ファイルの操作（v3.5.1。名前を変える・コピーを保存・パスをコピー・フォルダーを開く）
    FileOps,
    /// 表示モード（v3.5.1。編集・プレビュー・分割・WYSIWYG）
    ViewMode,
    /// 表示倍率（v3.5.1。拡大・縮小・等倍に戻す）
    Zoom,
    /// ウィンドウ（v3.5.1。常に最前面・集中・発表・読み取り専用）
    Window,
    /// 定義と参照（v3.5.1）
    Definitions,
    /// ジャンプ（v3.5.1。指定行・括弧・見出し・戻る / 進む）
    Jump,
    /// ブックマーク（v3.5.1）
    Bookmarks,
    /// 見出しの畳み・開き（v3.5.1）
    Folding,
    /// プラグイン 1 つの操作（v3.5.1。番号は読み込んだプラグインの並び）
    Plugin(usize),
    /// プラグインの有効・無効の切り替え（v3.5.1）
    PluginSwitch,
    /// マクロを再生（v3.5.1。直前のものと保存したもの）
    MacroPlay,
    /// 保存したマクロを削除（v3.5.1）
    MacroDelete,
}

impl Submenu {
    pub fn label(self) -> &'static str {
        match self {
            Submenu::ReopenAs => "文字コードを指定して開き直す",
            Submenu::SaveWithEncoding => "文字コードを指定して保存",
            Submenu::Transform => "選択範囲を変換",
            Submenu::Insert => "日付・時刻を挿入",
            Submenu::Recent => "最近使ったファイル",
            Submenu::TabWidth => "タブ幅",
            Submenu::LineEnding => "改行コードを指定して保存",
            Submenu::Format => "書式",
            Submenu::Table => "表",
            Submenu::Structure => "リスト・見出しの構成",
            Submenu::Open => "開く",
            Submenu::Compare => "比較",
            Submenu::Export => "エクスポート",
            Submenu::Caret => "キャレット・選択",
            Submenu::Lines => "行",
            Submenu::Headings => "目次と見出し",
            Submenu::Tidy => "整形",
            Submenu::PasteAs => "貼り付け・コピーの形式",
            Submenu::Comment => "コメント",
            Submenu::FileOps => "ファイルの操作",
            Submenu::ViewMode => "表示モード",
            Submenu::Zoom => "表示倍率",
            Submenu::Window => "ウィンドウ",
            Submenu::Definitions => "定義と参照",
            Submenu::Jump => "ジャンプ",
            Submenu::Bookmarks => "ブックマーク",
            Submenu::Folding => "見出し",
            // 見出しにはプラグインの名前を出す（`Plugins::menu_items`）
            Submenu::Plugin(_) => "プラグイン",
            Submenu::PluginSwitch => "有効・無効の切り替え",
            Submenu::MacroPlay => "マクロを再生",
            Submenu::MacroDelete => "保存したマクロを削除",
        }
    }
}

/// まとめて下の階層にする項目（v3 R-05）。`(下の階層, 見出しを置く所の項目, 中の項目)`。
///
/// **項目そのものは平らな並び（`flat_items`）に書いたまま**にし、ここで名前で拾ってまとめる。打鍵・押せるか・印は
/// 平らな並びの作りをそのまま使う。見出しは「置く所の項目」の位置に出す（比べるは出力の前に置く）
const GROUPS: [(Menu, Submenu, &str, &[&str]); 17] = [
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
        "ファイルを比較…",
        &[
            "ファイルを比較…",
            "アプリ内で選んで比較…",
            "保存済みの内容と比較",
            "ローカル履歴…",
            "クリップボードと比較",
            "フォルダーを比較…",
            "3 つのファイルをマージ…",
            "パッチを適用…",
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
            "スライドをエクスポート…",
        ],
    ),
    (
        Menu::Edit,
        Submenu::Caret,
        "キャレットを上に追加",
        &[
            "キャレットを上に追加",
            "キャレットを下に追加",
            "次の同じ単語を選択",
            "同じ単語をすべて選択",
            "選択範囲を拡大",
            "選択範囲を縮小",
            "選択範囲の各行にキャレットを配置",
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
            "行を上へ移動",
            "行を下へ移動",
            "行末の空白を削除",
            "段落を再整形",
            "インデント",
            "インデントを解除",
        ],
    ),
    (
        Menu::Edit,
        Submenu::Headings,
        "目次を挿入",
        &[
            "目次を挿入",
            "目次を更新",
            "見出しに番号を付ける",
            "見出しの番号を削除",
        ],
    ),
    (
        Menu::Edit,
        Submenu::Tidy,
        "検査の修正をまとめて適用",
        &["検査の修正をまとめて適用", "Markdown を整形"],
    ),
    // --- v3.5.1: 直下の項目を減らす
    (
        Menu::File,
        Submenu::FileOps,
        "ファイル名を変更…",
        &[
            "ファイル名を変更…",
            "コピーを保存…",
            "ファイルのパスをコピー",
            "保存先のフォルダーを開く",
        ],
    ),
    (
        Menu::Edit,
        Submenu::PasteAs,
        "書式なしで貼り付け",
        &[
            "書式なしで貼り付け",
            "クリップボードの履歴から貼り付け",
            "HTML としてコピー",
        ],
    ),
    (
        Menu::Edit,
        Submenu::Comment,
        "行コメントの切り替え",
        &["行コメントの切り替え", "ブロックコメントの切り替え"],
    ),
    (
        Menu::View,
        Submenu::ViewMode,
        "編集",
        &["編集", "プレビュー", "分割", "WYSIWYG", "次の表示モード"],
    ),
    (
        Menu::View,
        Submenu::Zoom,
        "拡大",
        &["拡大", "縮小", "等倍に戻す"],
    ),
    (
        Menu::View,
        Submenu::Window,
        "常に最前面に表示",
        &[
            "常に最前面に表示",
            "集中モード",
            "スライドショー",
            "読み取り専用",
        ],
    ),
    (
        Menu::Go,
        Submenu::Definitions,
        "定義へ移動",
        &[
            "定義へ移動",
            "型定義へ移動",
            "宣言へ移動",
            "実装へ移動",
            "参照を検索",
        ],
    ),
    (
        Menu::Go,
        Submenu::Jump,
        "指定行へジャンプ…",
        &[
            "指定行へジャンプ…",
            "見出しへ移動…",
            "前の見出しへ",
            "次の見出しへ",
            "対応する括弧へ",
            "閉じ括弧へ移動",
        ],
    ),
    (
        Menu::Go,
        Submenu::Bookmarks,
        "ブックマークの切り替え",
        &[
            "ブックマークの切り替え",
            "次のブックマーク",
            "前のブックマーク",
            "ブックマークをすべて削除",
        ],
    ),
    (
        Menu::Go,
        Submenu::Folding,
        "この見出しを折りたたむ",
        &[
            "この見出しを折りたたむ",
            "この見出しを展開",
            "すべて折りたたむ",
            "すべて展開",
        ],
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
        Submenu::FileOps => Some('F'),
        Submenu::PasteAs => Some('O'),
        Submenu::Comment => Some('M'),
        Submenu::ViewMode => Some('M'),
        Submenu::Zoom => Some('Z'),
        Submenu::Window => Some('N'),
        Submenu::Definitions => Some('D'),
        Submenu::Jump => Some('J'),
        Submenu::Bookmarks => Some('B'),
        Submenu::Folding => Some('H'),
        _ => None,
    }
}

/// 項目の名前。**変わる部分（`等倍に戻す（いま 110%）` の「（いま…）」）は除く**（まとまりに名前で入れるため）
fn label_of(item: &Item) -> Option<&str> {
    match item {
        Item::Action { label, .. } => Some(match label.find("（いま") {
            Some(at) => label[..at].trim_end(),
            None => label.as_str(),
        }),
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
        &[Menu::Edit, Menu::Search, Menu::Go, Menu::View],
        &[
            "元に戻す",
            "やり直し",
            "|",
            "切り取り",
            "コピー",
            "貼り付け",
            "すべて選択",
            "|",
            "検索・置換…",
            "選択した文字列を強調表示（目 grep）",
            "選択範囲を AI パネルで質問",
            "|",
            "書式",
            "表",
            "選択範囲を変換",
            "|",
            "リンクを開く",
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

/// メニューバーの上の階層の並び（v3.5.1。名前で拾う。`|` は区切り線）。
///
/// **よく使うものを上に、似たものを隣に。** 項目を作る所（`flat_items`）の順には頼らない。
/// 表に無い名前（プラグインが足したものなど）は末尾に回す。元に無い名前（設定で隠した表など）は飛ばす
const ARRANGE: [(Menu, &[&str]); 5] = [
    (
        Menu::File,
        &[
            "新規",
            "新しいウィンドウ",
            "開く",
            "最近使ったファイル",
            "|",
            "上書き保存",
            "名前を付けて保存…",
            "BOM を付けて保存",
            "文字コード・改行コード…",
            "ファイルの操作",
            "|",
            "比較",
            "エクスポート",
            "印刷…",
            "|",
            "設定…",
            "|",
            "終了",
        ],
    ),
    (
        Menu::Edit,
        &[
            "元に戻す",
            "やり直し",
            "|",
            "切り取り",
            "コピー",
            "貼り付け",
            "貼り付け・コピーの形式",
            "|",
            "すべて選択",
            "キャレット・選択",
            "|",
            "書式",
            "リスト・見出しの構成",
            "表",
            "目次と見出し",
            "コメント",
            "|",
            "行",
            "選択範囲を変換",
            "整形",
            "|",
            "スニペットを挿入…",
            "単語の補完",
            "日付・時刻を挿入",
            "|",
            "マクロの記録の開始・終了",
            "マクロを再生",
            "保存したマクロを削除",
        ],
    ),
    (
        Menu::Search,
        &[
            "検索・置換…",
            "次を検索",
            "前を検索",
            "|",
            "置換（1 件）",
            "すべて置換",
            "|",
            "選択範囲内を検索（切り替え）",
            "単語単位で検索（切り替え）",
            "|",
            "一致箇所の一覧（検索バー）",
            "選択した文字列を強調表示（目 grep）",
            "|",
            "フォルダー内を検索…",
        ],
    ),
    (
        Menu::View,
        &[
            "コマンドパレット…",
            "|",
            "表示モード",
            "|",
            "目次",
            "スクロール同期",
            "編集画面を上下に分割",
            "空白・タブ・改行を表示",
            "機密値をマスク",
            "末尾に追従",
            "|",
            // AI パネル（v4.0.0）
            "AI パネル",
            "選択範囲を AI パネルで質問",
            "|",
            "表示倍率",
            "ウィンドウ",
            "|",
            "文書の統計",
            "Markdown の検査結果",
        ],
    ),
    (
        Menu::Go,
        &[
            "戻る",
            "進む",
            "|",
            "ジャンプ",
            "ブックマーク",
            "定義と参照",
            "|",
            "見出し",
            "|",
            "リンクを開く",
            "リンク切れを検査",
        ],
    ),
];

/// 上の階層を `ARRANGE` の順に並べ直す（v3.5.1）。続く区切り線・端の区切り線は 1 つにする
fn arrange(menu: Menu, items: Vec<Item>) -> Vec<Item> {
    let Some((_, order)) = ARRANGE.iter().find(|entry| entry.0 == menu) else {
        return items;
    };
    let mut rest: Vec<Option<Item>> = items.into_iter().map(Some).collect();
    let mut out: Vec<Item> = Vec::with_capacity(rest.len());
    for name in order.iter() {
        if *name == "|" {
            out.push(Item::Separator);
            continue;
        }
        if let Some(slot) = rest
            .iter_mut()
            .find(|slot| slot.as_ref().and_then(name_of) == Some(*name))
        {
            out.extend(slot.take());
        }
    }
    // 表に無いもの（区切り線は除く）は末尾に
    let unlisted: Vec<Item> = rest
        .into_iter()
        .flatten()
        .filter(|item| !matches!(item, Item::Separator))
        .collect();
    if !unlisted.is_empty() {
        out.push(Item::Separator);
        out.extend(unlisted);
    }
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

/// 名前（押せる項目と、下の階層の見出し）
fn name_of(item: &Item) -> Option<&str> {
    match item {
        Item::Action { label, .. } => Some(label.as_str()),
        Item::Fold { label, .. } => Some(label.as_str()),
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
    // 伏せ字の上なら、値だけを写せる（v5.1.0 R-06）
    if context.aids.masked_value {
        let at = out
            .iter()
            .position(|item| name_of(item) == Some("コピー"))
            .map_or(0, |at| at + 1);
        out.insert(
            at,
            Item::action(
                "値をコピー",
                "",
                Message::Reading(super::reading::Reading::CopyValue),
            ),
        );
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
                label: which.label().to_owned(),
                open: context.open_submenu == Some(*which),
                // 表示モードは、見出しの行にも切り替えの打鍵を出す（押すたびに次のモードへ移る。v5.3.0）
                accel: if *which == Submenu::ViewMode {
                    context.accel(Command::Aid(AidCommand::CycleView))
                } else {
                    String::new()
                },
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
        /// 乗ったときに出す説明（最近使ったファイルのフルパスなど。v3.5.1）
        tooltip: Option<String>,
    },
    /// 区切り線
    Separator,
    /// 押せない見出し（並びの意味を示す。プラグインの名前も出すので持ち物の文字）
    Heading(String),
    /// 折りたたみの見出し（押すと開閉する）。**名前は持ち物の文字**（プラグインの名前を出す。v3.5.1）
    Fold {
        label: String,
        open: bool,
        /// 併記する打鍵。無ければ空（v5.3.0。見出しそのものに操作があるときだけ）
        accel: String,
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
            tooltip: None,
        }
    }

    /// 乗ったときに出す説明を付ける（v3.5.1）
    fn tooltip(mut self, value: impl Into<String>) -> Self {
        if let Item::Action { tooltip, .. } = &mut self {
            *tooltip = Some(value.into());
        }
        self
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
    /// AI パネルを出しているか（v4.0.0）
    pub ai_panel: bool,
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
    /// 保存したキーボードマクロ（v3.5.1。新しい順）
    pub macros: &'a [crate::edit::macros::SavedMacro],
}

impl Context<'_> {
    /// 操作に割り当たっている打鍵（メニューに併記する）。
    fn accel(&self, command: Command) -> String {
        self.keymap.accel(command)
    }
}

/// 手助けの操作の項目（v3.4.0）。名前・打鍵・押したときのメッセージを `AidCommand` から作る
/// 保存したマクロの並び（v3.5.1。`タイトル（記録日時）`。説明は乗ったときに出す）
fn saved_macro_items(context: Context<'_>, message: impl Fn(usize) -> Message) -> Vec<Item> {
    context
        .macros
        .iter()
        .enumerate()
        .map(|(index, saved)| {
            let item = Item::action(crate::app::aids::macro_name(saved), "", message(index))
                .enabled(!context.aids.recording)
                .indented();
            if saved.description.is_empty() {
                item
            } else {
                item.tooltip(saved.description.clone())
            }
        })
        .collect()
}

fn aid_item(context: &Context<'_>, command: AidCommand) -> Item {
    Item::action(
        command.menu_label(),
        context.accel(Command::Aid(command)),
        command.message(),
    )
}

/// 1 つのメニューの中身（下の階層は見出しだけ。v3 R-05）。
pub fn items(menu: Menu, context: Context<'_>) -> Vec<Item> {
    arrange(menu, nest(menu, flat_items(menu, context), context))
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
                "ファイルを比較…",
                c(Command::CompareFiles),
                Message::Diff(crate::app::diff::DiffMessage::OpenFiles { in_app: false }),
            )
            .enabled(!context.busy)
            .access('C'),
            Item::action(
                "アプリ内で選んで比較…",
                c(Command::CompareFilesInApp),
                Message::Diff(crate::app::diff::DiffMessage::OpenFiles { in_app: true }),
            )
            .enabled(!context.busy),
            Item::action(
                "保存済みの内容と比較",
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
                "フォルダーを比較…",
                c(Command::CompareFolders),
                Message::Folder(crate::app::FolderMessage::Open),
            )
            .enabled(!context.busy),
            Item::action(
                "3 つのファイルをマージ…",
                c(Command::MergeFiles),
                Message::Merge(crate::app::MergeMessage::Open),
            )
            .enabled(!context.busy),
            // **パッチを編集中の文書に当てる**（v2.3.0 R-04）
            Item::action(
                "パッチを適用…",
                c(Command::ApplyPatch),
                Message::Diff(crate::app::diff::DiffMessage::OpenPatch),
            )
            .enabled(!context.busy)
            .access('U'),
            Item::Fold {
                label: Submenu::Recent.label().to_owned(),
                open: context.open_submenu == Some(Submenu::Recent),
                accel: String::new(),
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
                "スライドをエクスポート…",
                c(Command::ExportSlides),
                Message::File(FileCommand::ExportSlides),
            )
            .enabled(!context.busy && context.slides),
            Item::Separator,
            // 印刷（v5.2.0 R-13）
            aid_item(&context, AidCommand::Print).enabled(!context.busy),
            Item::Separator,
            // **頻繁に切り替えないものは設定画面へ移した**（R-03）
            Item::action("設定…", c(Command::Settings), Message::OpenSettings).access('T'),
            Item::Separator,
            Item::action("終了", "Alt + F4", Message::CloseRequested).access('X'),
        ],

        Menu::Edit => {
            let mut items = vec![
                Item::action("元に戻す", c(Command::Undo), Message::Undo)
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
                    "キャレットを上に追加",
                    c(Command::AddCaretAbove),
                    Message::AddCaret(false),
                ),
                Item::action(
                    "キャレットを下に追加",
                    c(Command::AddCaretBelow),
                    Message::AddCaret(true),
                ),
                Item::action(
                    "次の同じ単語を選択",
                    c(Command::SelectNextOccurrence),
                    Message::SelectOccurrence(false),
                ),
                Item::action(
                    "同じ単語をすべて選択",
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
                Item::action("インデント", "Tab", Message::Indent(true))
                    .enabled(context.has_selection)
                    .access('I'),
                Item::action("インデントを解除", "Shift + Tab", Message::Indent(false))
                    .enabled(context.has_selection)
                    .access('O'),
                Item::Separator,
                // コメント（R-06）。**コードの中ならその言語の書き方**
                Item::action(
                    "行コメントの切り替え",
                    c(Command::LineComment),
                    Message::ToggleComment { block: false },
                )
                .access('M'),
                Item::action(
                    "ブロックコメントの切り替え",
                    c(Command::BlockComment),
                    Message::ToggleComment { block: true },
                )
                .access('K'),
                Item::Fold {
                    label: Submenu::Format.label().to_owned(),
                    open: context.open_submenu == Some(Submenu::Format),
                    accel: String::new(),
                    message: Message::ToggleSubmenu(Submenu::Format),
                    enabled: true,
                    access: Some('S'),
                },
                Item::Fold {
                    label: Submenu::Structure.label().to_owned(),
                    open: context.open_submenu == Some(Submenu::Structure),
                    accel: String::new(),
                    message: Message::ToggleSubmenu(Submenu::Structure),
                    enabled: true,
                    access: Some('G'),
                },
            ];
            // **表の整形を切っていたら出さない**（R-16）
            if context.table_format {
                items.push(Item::Fold {
                    label: Submenu::Table.label().to_owned(),
                    open: context.open_submenu == Some(Submenu::Table),
                    accel: String::new(),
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
                    label: Submenu::Transform.label().to_owned(),
                    open: context.open_submenu == Some(Submenu::Transform),
                    accel: String::new(),
                    message: Message::ToggleSubmenu(Submenu::Transform),
                    enabled: context.has_selection,
                    access: Some('V'),
                },
                Item::Fold {
                    label: Submenu::Insert.label().to_owned(),
                    open: context.open_submenu == Some(Submenu::Insert),
                    accel: String::new(),
                    message: Message::ToggleSubmenu(Submenu::Insert),
                    enabled: true,
                    access: Some('N'),
                },
                Item::Separator,
                // **スニペットを一覧から入れる**（v2.3.0 R-08）
                Item::action(
                    "スニペットを挿入…",
                    c(Command::InsertSnippet),
                    Message::OpenSnippetPicker,
                ),
                // 単語の補完（v3.4.0 R-05）
                aid_item(&context, AidCommand::WordComplete),
                // **目次と見出しの番号**（v2.3.0 R-10）
                Item::Separator,
                Item::action(
                    "目次を挿入",
                    c(Command::InsertToc),
                    Message::Toc(crate::app::TocCommand::Insert),
                ),
                Item::action(
                    "目次を更新",
                    c(Command::UpdateToc),
                    Message::Toc(crate::app::TocCommand::Update),
                ),
                Item::action(
                    "見出しに番号を付ける",
                    c(Command::NumberHeadings),
                    Message::Toc(crate::app::TocCommand::Number),
                ),
                Item::action(
                    "見出しの番号を削除",
                    c(Command::UnnumberHeadings),
                    Message::Toc(crate::app::TocCommand::Unnumber),
                ),
                Item::Separator,
                // 検査の直しとフォーマッター（v2.5.0 R-03）。**メニューから当てない設定なら押せない**
                Item::action(
                    "検査の修正をまとめて適用",
                    c(Command::LintFixAll),
                    Message::Tidy(
                        crate::render::TidyTool::Lint,
                        crate::render::TidyTrigger::Menu,
                    ),
                )
                .enabled(context.tidy_menu.0),
                Item::action(
                    "Markdown を整形",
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
                // 再生は下の階層に（v3.5.1。直前のものと、名前を付けて保存したもの）
                Item::Fold {
                    label: Submenu::MacroPlay.label().to_owned(),
                    open: context.open_submenu == Some(Submenu::MacroPlay),
                    accel: String::new(),
                    message: Message::ToggleSubmenu(Submenu::MacroPlay),
                    enabled: context.aids.has_macro && !context.aids.recording,
                    access: None,
                },
                Item::Fold {
                    label: Submenu::MacroDelete.label().to_owned(),
                    open: context.open_submenu == Some(Submenu::MacroDelete),
                    accel: String::new(),
                    message: Message::ToggleSubmenu(Submenu::MacroDelete),
                    enabled: !context.macros.is_empty() && !context.aids.recording,
                    access: None,
                },
            ]);
            items
        }

        // 検索（v3.5.1。編集メニューから分けた）
        Menu::Search => vec![
            Item::action("検索・置換…", c(Command::Find), Message::OpenSearch).access('F'),
            // 次・前の一致へ（v3.5.1。検索の欄の Enter は改行）
            Item::action(
                Command::FindNext.label(),
                c(Command::FindNext),
                Command::FindNext.message(),
            )
            .access('N'),
            Item::action(
                Command::FindPrevious.label(),
                c(Command::FindPrevious),
                Command::FindPrevious.message(),
            )
            .access('P'),
            // 置換・すべて置換（v3.5.1。置換の欄が閉じていれば開く）
            Item::action(
                Command::ReplaceOne.label(),
                c(Command::ReplaceOne),
                Command::ReplaceOne.message(),
            )
            .access('R'),
            Item::action(
                Command::ReplaceAll.label(),
                c(Command::ReplaceAll),
                Command::ReplaceAll.message(),
            )
            .access('A'),
            // 選んだ範囲の中で探す・一致の一覧（v3.4.0 R-03・R-16）
            aid_item(&context, AidCommand::SearchInSelection).access('S'),
            aid_item(&context, AidCommand::MatchList).access('L'),
            // フォルダー内を検索（v5.3.0 R-14）
            aid_item(&context, AidCommand::FolderSearch).access('D'),
            Item::action(
                Command::FindWholeWord.label(),
                c(Command::FindWholeWord),
                Command::FindWholeWord.message(),
            )
            .access('W'),
            Item::Separator,
            // **選んだ文字を目 grep に足す**（v2.3.0 R-05 C-3）
            Item::action(
                "選択した文字列を強調表示（目 grep）",
                c(Command::EyeMarkSelection),
                Message::EyeMarkSelection,
            )
            .access('M'),
        ],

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
                "Markdown の検査結果",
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
            // 押すたびに次のモードへ（v5.3.0）
            aid_item(&context, AidCommand::CycleView).access('N'),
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
            // 機密値を伏せ字にする（v5.1.0 R-06）
            aid_item(&context, AidCommand::ToggleMask).checked(context.aids.mask),
            // 末尾に追従（v5.2.0 R-08）
            aid_item(&context, AidCommand::FollowEnd).checked(context.aids.follow),
            // 編集画面を上下に分ける（v3.4.0 R-15）
            aid_item(&context, AidCommand::SplitEditor).checked(context.aids.split),
            // 文書の統計（v3.5.0 R-05）
            aid_item(&context, AidCommand::DocumentStats),
            Item::Separator,
            // AI パネル（v4.0.0）
            Item::action(
                "AI パネル",
                c(Command::ToggleAiPanel),
                Message::Ai(super::ai::AiMessage::Toggle),
            )
            .checked(context.ai_panel)
            .access('A'),
            Item::action(
                "選択範囲を AI パネルで質問",
                c(Command::AskAi),
                Message::Ai(super::ai::AiMessage::AskSelection),
            )
            .enabled(context.has_selection),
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
                "スライドショー",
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
                "参照を検索",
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
            Item::action("この見出しを折りたたむ", c(Command::Fold), Message::Fold).access('F'),
            Item::action("この見出しを展開", c(Command::Unfold), Message::Unfold)
                .enabled(context.has_folds)
                .access('O'),
            Item::action("すべて折りたたむ", c(Command::FoldAll), Message::FoldAll).access('A'),
            Item::action("すべて展開", c(Command::UnfoldAll), Message::UnfoldAll)
                .enabled(context.has_folds)
                .access('U'),
        ],

        Menu::Plugins => context.plugins.menu_items(
            context.keymap,
            !context.busy && !context.read_only,
            context.open_submenu,
        ),

        // 右クリックのメニュー。区切り線の重なりは `nest` が 1 つにする
        Menu::EditorContext | Menu::PreviewContext => context_items(menu, context),

        Menu::Help => vec![
            // 打鍵の一覧（v3 R-16）
            Item::action(
                "ショートカットキーの一覧",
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
        | Submenu::Tidy
        | Submenu::PasteAs
        | Submenu::Comment
        | Submenu::FileOps
        | Submenu::ViewMode
        | Submenu::Zoom
        | Submenu::Window
        | Submenu::Definitions
        | Submenu::Jump
        | Submenu::Bookmarks
        | Submenu::Folding => Vec::new(),
        // プラグイン 1 つの操作・有効と無効の切り替え（v3.5.1）
        Submenu::Plugin(index) => {
            context
                .plugins
                .plugin_items(index, context.keymap, !context.busy && !context.read_only)
        }
        Submenu::PluginSwitch => context.plugins.switch_items(),
        Submenu::MacroPlay => {
            // 直前のマクロ（Ctrl + Shift + E。記録・再生したもの。無ければ保存したうちの最も新しいもの）
            let mut items = vec![Item::action(
                AidCommand::MacroPlay.label(),
                context.accel(Command::Aid(AidCommand::MacroPlay)),
                AidCommand::MacroPlay.message(),
            )
            .indented()];
            if !context.macros.is_empty() {
                items.push(Item::Separator);
            }
            items.extend(saved_macro_items(context, |index| {
                Message::Aid(crate::app::aids::Aid::MacroPlaySaved(index))
            }));
            items
        }
        Submenu::MacroDelete => saved_macro_items(context, |index| {
            Message::Aid(crate::app::aids::Aid::MacroDelete(index))
        }),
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
            let labels = recent_labels(context.recent);
            let mut items: Vec<Item> = context
                .recent
                .iter()
                .zip(labels)
                .map(|(path, label)| {
                    // **フルパスは乗ったときに出す**（v3.5.1）。同じ名前のファイルを見分けられる
                    Item::action(label, "", Message::OpenRecent(path.clone()))
                        .enabled(!context.busy)
                        .indented()
                        .tooltip(path.display().to_string())
                })
                .collect();
            // **消す口を末尾に置く**（R-12）
            items.push(Item::action("一覧をクリア", "", Message::ClearRecent).indented());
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
                "表に行を追加",
                context.accel(Command::TableAddRow),
                Message::TableAddRow,
            )
            .indented(),
            Item::action(
                "表に列を追加",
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

/// 最近使ったファイルの名前（`recent` と同じ順）。
///
/// **見えるのは名前だけにする。** 長い共有フォルダのパスはメニューの幅を超えて読めない。
/// ただし**同じ名前が 2 つ以上あれば、親のフォルダーの名前を添える**（v3.5.1。フルパスは乗ったときに出す）
fn recent_labels(recent: &[std::path::PathBuf]) -> Vec<String> {
    let name = |path: &std::path::PathBuf| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned())
    };
    let names: Vec<String> = recent.iter().map(name).collect();
    recent
        .iter()
        .zip(&names)
        .map(|(path, label)| {
            let same = names.iter().filter(|other| *other == label).count();
            let parent = path
                .parent()
                .and_then(|parent| parent.file_name())
                .map(|parent| parent.to_string_lossy().into_owned());
            match parent {
                Some(parent) if same > 1 => format!("{label} — {parent}"),
                _ => label.clone(),
            }
        })
        .collect()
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
            ai_panel: false,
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
            macros: &[],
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
                // v3.5.1 で足した下の階層
                Some(Submenu::PasteAs),
                Some(Submenu::Comment),
                Some(Submenu::FileOps),
                Some(Submenu::ViewMode),
                Some(Submenu::Zoom),
                Some(Submenu::Window),
                Some(Submenu::Definitions),
                Some(Submenu::Jump),
                Some(Submenu::Bookmarks),
                Some(Submenu::Folding),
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

    /// **上の階層の項目は、どれも並びの表（`ARRANGE`）に載っている**（v3.5.1。載せ忘れると末尾へ回る）
    #[test]
    fn every_top_item_is_arranged() {
        for (menu, order) in ARRANGE.iter() {
            let flat = nest(*menu, flat_items(*menu, context()), context());
            for item in &flat {
                if let Some(name) = name_of(item) {
                    assert!(
                        order.contains(&name),
                        "{menu:?} の「{name}」が並びの表に無い"
                    );
                }
            }
        }
    }

    /// 割り当ての無い文字では何も起きない。
    #[test]
    fn an_unassigned_key_finds_nothing() {
        assert!(find_access(Menu::File, context(), '9').is_none());
    }

    /// 見出しが並ぶ（§7.2）。
    #[test]
    fn the_menu_bar_lists_every_menu() {
        assert_eq!(Menu::ALL.len(), 7);
        assert_eq!(Menu::File.label(), "ファイル");
        // 右クリックのメニューはメニューバーに並べない
        assert!(!Menu::ALL.iter().any(|menu| menu.is_context()));
    }

    /// 直下の名前（下の階層の見出しを含む。区切り線は除く）
    fn top_names(menu: Menu, context: Context<'_>) -> Vec<String> {
        items(menu, context)
            .iter()
            .filter_map(|item| name_of(item).map(str::to_owned))
            .collect()
    }

    /// v3.5.1: 直下の項目を減らした。移動は 4 つの下の階層とリンクの操作、表示はモード・倍率・ウィンドウを下の階層に
    #[test]
    fn the_menus_are_layered() {
        assert_eq!(
            top_names(Menu::Go, context()),
            [
                "戻る",
                "進む",
                "ジャンプ",
                "ブックマーク",
                "定義と参照",
                "見出し",
                "リンクを開く",
                "リンク切れを検査",
            ]
        );
        let view = top_names(Menu::View, context());
        for fold in ["表示モード", "表示倍率", "ウィンドウ"] {
            assert!(
                view.iter().any(|name| name == fold),
                "{fold} が無い: {view:?}"
            );
        }
        for moved in ["編集", "拡大", "集中モード", "常に最前面に表示"] {
            assert!(
                !view.iter().any(|name| name == moved),
                "{moved} が直下に残る"
            );
        }
        // 等倍に戻すは名前が変わっても（いま 110%）表示倍率に入る
        let zoomed = Context {
            zoom: 1.1,
            ..context()
        };
        assert!(submenu_items(Submenu::Zoom, zoomed).iter().any(
            |item| matches!(item, Item::Action { label, .. } if label.starts_with("等倍に戻す"))
        ));
        // 「集中モード」の「モード」は削った
        assert!(labels(Menu::View, context())
            .iter()
            .any(|l| l == "集中モード"));
        // 検索は編集から分けた
        let edit = labels(Menu::Edit, context());
        assert!(!edit.iter().any(|l| l == "検索・置換…"));
        let search = labels(Menu::Search, context());
        for wanted in [
            "検索・置換…",
            "選択範囲内を検索（切り替え）",
            "一致箇所の一覧（検索バー）",
            "選択した文字列を強調表示（目 grep）",
        ] {
            assert!(search.iter().any(|l| l == wanted), "検索に {wanted} が無い");
        }
        // 出力はエクスポート
        assert!(top_names(Menu::File, context())
            .iter()
            .any(|name| name == "エクスポート"));
    }

    /// 保存したマクロは「マクロを再生」と「保存したマクロを削除」の下に、タイトル（記録日時）で並ぶ（v3.5.1）
    #[test]
    fn saved_macros_are_listed() {
        let macros = [crate::edit::macros::SavedMacro {
            title: "表を整える".to_owned(),
            description: "説明".to_owned(),
            recorded: "2026-12-07 14:05".to_owned(),
            steps: vec!["key:tab".to_owned()],
        }];
        let context = Context {
            macros: &macros,
            aids: crate::app::aids::MenuState {
                has_macro: true,
                ..Default::default()
            },
            ..context()
        };
        let play = submenu_items(Submenu::MacroPlay, context);
        assert!(play.iter().any(|item| matches!(
            item,
            Item::Action { label, tooltip: Some(tip), message: Message::Aid(crate::app::aids::Aid::MacroPlaySaved(0)), .. }
                if label == "表を整える（2026-12-07 14:05）" && tip == "説明"
        )));
        assert!(submenu_items(Submenu::MacroDelete, context)
            .iter()
            .any(|item| matches!(
                item,
                Item::Action {
                    message: Message::Aid(crate::app::aids::Aid::MacroDelete(0)),
                    ..
                }
            )));
        // 保存したものが無ければ、削除の下の階層は押せない
        let fold = items(Menu::Edit, self::context()).into_iter().find(
            |item| matches!(item, Item::Fold { label, .. } if label == "保存したマクロを削除"),
        );
        assert!(matches!(fold, Some(Item::Fold { enabled: false, .. })));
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
        let shown = items(Menu::File, context());
        let folds: Vec<&str> = shown
            .iter()
            .filter_map(|item| match item {
                Item::Fold { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        // 文字コードの折りたたみは無い（下の階層は、開く・比べる・最近使ったファイル・ファイルの操作・エクスポート。v3.5.1）
        assert_eq!(
            folds,
            [
                Submenu::Open.label(),
                Submenu::Recent.label(),
                Submenu::FileOps.label(),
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
            "参照を検索",
            "閉じ括弧へ移動",
            "前の見出しへ",
            "リンク切れを検査",
            "すべて折りたたむ",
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

    /// 最近使ったファイル: 同じ名前は親のフォルダーを添え、フルパスは乗ったときに出す（v3.5.1）
    #[test]
    fn recent_files_with_the_same_name_can_be_told_apart() {
        let recent = [
            std::path::PathBuf::from("/work/a/README.md"),
            std::path::PathBuf::from("/work/b/README.md"),
            std::path::PathBuf::from("/work/b/notes.md"),
        ];
        assert_eq!(
            recent_labels(&recent),
            ["README.md — a", "README.md — b", "notes.md"]
        );
        let open = Context {
            recent: &recent,
            ..context()
        };
        let shown = submenu_items(Submenu::Recent, open);
        let tips: Vec<Option<String>> = shown
            .iter()
            .filter_map(|item| match item {
                Item::Action {
                    message: Message::OpenRecent(_),
                    tooltip,
                    ..
                } => Some(tooltip.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(tips.len(), 3);
        assert_eq!(
            tips[1].as_deref(),
            Some(recent[1].display().to_string().as_str())
        );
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
        assert!(!is_enabled(&find(Menu::Edit, empty, "元に戻す")));
        assert!(!is_enabled(&find(Menu::Edit, empty, "やり直し")));
        // 検索はいつでも押せる
        assert!(is_enabled(&find(Menu::Search, empty, "検索・置換…")));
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
        assert!(is_enabled(&find(Menu::Edit, context(), "元に戻す")));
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
