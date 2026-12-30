//! v3.5.0 で足した編集の手助けの設定（要件定義書 §2）。
//!
//! **鍵・型・既定・読み書きを、この表 1 つに書く**（[`aid_settings!`]）。項目を 1 つ足すたびに、構造体・既定値・
//! 書き出し・読み込み・設定画面の変更・試験の口と 7 か所を書き足す作りを繰り返さないためである。
//! 設定画面は [`AidSettings::KEYS`] と [`AidSettings::kind`] から部品を作り、値の変更は [`AidSettings::set`] 1 つで当てる

use std::ops::RangeInclusive;

/// 設定ファイルに書く値（文字との行き来）
pub trait AidValue: Sized {
    fn show(&self) -> String;
    fn read(value: &str) -> Option<Self>;
}

impl AidValue for bool {
    fn show(&self) -> String {
        self.to_string()
    }
    fn read(value: &str) -> Option<Self> {
        match value {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }
}

impl AidValue for u32 {
    fn show(&self) -> String {
        self.to_string()
    }
    fn read(value: &str) -> Option<Self> {
        value.parse().ok()
    }
}

/// 色（`#rrggbb`）。**空は「配色に合わせる」**。読めた色は小文字の `#rrggbb` にそろえる
impl AidValue for String {
    fn show(&self) -> String {
        self.clone()
    }
    fn read(value: &str) -> Option<Self> {
        if value.is_empty() {
            return Some(String::new());
        }
        super::palette::parse_hex(value).map(super::palette::to_hex)
    }
}

/// 1 行の文字（v5.1.0 R-06 の項目名）。**引用符と改行は取り除く**（設定ファイルの 1 行に収める）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Line(pub String);

impl AidValue for Line {
    fn show(&self) -> String {
        self.0.clone()
    }
    fn read(value: &str) -> Option<Self> {
        Some(Self(
            value
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '"' | '\\'))
                .collect(),
        ))
    }
}

/// 選ぶ値の型を作る。`値 = ("設定ファイルの字", "画面に出す名前")`
/// フォルダーの場所。**`\\` は `/` に直して持つ**（設定ファイルの字の中でそのまま書ける。Windows はどちらも読む）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Folder(String);

impl Folder {
    pub fn new(path: &std::path::Path) -> Self {
        Self(path.display().to_string().replace('\\', "/"))
    }

    /// 決めていなければ `None`
    pub fn path(&self) -> Option<std::path::PathBuf> {
        (!self.0.is_empty()).then(|| std::path::PathBuf::from(&self.0))
    }
}

impl AidValue for Folder {
    fn show(&self) -> String {
        self.0.clone()
    }
    fn read(value: &str) -> Option<Self> {
        let kept: String = value
            .chars()
            .filter(|c| !c.is_control() && *c != '"')
            .collect();
        Some(Self::new(std::path::Path::new(kept.trim())))
    }
}

macro_rules! choice {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = ($id:literal, $label:literal)),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vmeta])* $variant),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// 設定ファイルに書く字
            pub fn id(self) -> &'static str {
                match self {
                    $($name::$variant => $id),+
                }
            }

            /// 画面に出す名前
            pub fn label(self) -> &'static str {
                match self {
                    $($name::$variant => $label),+
                }
            }

            /// 選べる値（設定ファイルの字・名前）
            pub const CHOICES: &'static [(&'static str, &'static str)] = &[$(($id, $label)),+];
        }

        impl AidValue for $name {
            fn show(&self) -> String {
                self.id().to_owned()
            }
            fn read(value: &str) -> Option<Self> {
                $name::ALL.iter().copied().find(|choice| choice.id() == value)
            }
        }
    };
}

choice! {
    /// 選んだ文字と同じ所を塗る（R-03）
    Occurrences {
        Off = ("off", "強調表示しない"),
        Selection = ("selection", "選択したとき"),
        Word = ("word", "選択したときとキャレットのある単語"),
    }
}

choice! {
    /// ステータスバーの字数（R-05）
    StatusCount {
        Off = ("off", "表示しない"),
        Chars = ("chars", "文字数"),
        Words = ("words", "文字数と単語数"),
        Manuscript = ("manuscript", "文字数と原稿用紙の枚数"),
    }
}

choice! {
    /// キャレットを画面のどこに保つか（R-11）
    CaretScroll {
        Edge = ("edge", "端でスクロール"),
        Margin = ("margin", "上下に 3 行の余白を保つ"),
        Center = ("center", "常に中央（タイプライター）"),
    }
}

choice! {
    /// キャレットのある段落以外を薄くする（R-11）
    DimParagraphs {
        Off = ("off", "薄くしない"),
        Focus = ("focus", "集中モードのときだけ"),
        Always = ("always", "常に"),
    }
}

choice! {
    /// リンクのパスを補う（R-09）
    PathComplete {
        Off = ("off", "補完しない"),
        Key = ("key", "Ctrl + Space のときだけ"),
        Auto = ("auto", "入力したら表示"),
    }
}

choice! {
    /// 絵文字の名前を補う（R-19）
    EmojiComplete {
        Off = ("off", "補完しない"),
        Char = ("char", "絵文字を挿入"),
        Shortcode = ("shortcode", "名前（:smile:）のまま挿入"),
    }
}

choice! {
    /// 字下げの字（R-20）
    IndentStyle {
        Auto = ("auto", "開いた文書から判定する"),
        Tab = ("tab", "常にタブ"),
        Spaces = ("spaces", "常に空白"),
    }
}

choice! {
    /// 保存するときに前の中身を残す（R-10）
    Backup {
        Off = ("off", "残さない"),
        Beside = ("beside", "同じフォルダーに .bak"),
        Folder = ("folder", "設定のフォルダーの backup に"),
    }
}

choice! {
    /// 編集中のファイルをほかのアプリから守る（R-18）
    FileLock {
        Off = ("off", "保護しない"),
        Edit = ("edit", "編集したら上書きを禁止"),
        Write = ("write", "開いている間は上書きを禁止"),
        All = ("all", "開いている間は読み書きとも禁止"),
    }
}

/// 項目の種類（設定画面が部品を選ぶ）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AidKind {
    /// 入り切り
    Flag,
    /// 選ぶ（設定ファイルの字・名前）
    Choice(&'static [(&'static str, &'static str)]),
    /// 数（範囲）
    Number(RangeInclusive<u32>),
    /// 色（`#rrggbb`。空なら配色に合わせる）
    Color,
    /// 1 行の文字
    Text,
    /// フォルダー（v5.2.0）
    Folder,
}

/// 表から構造体・既定・鍵の一覧・読み書きを作る。
///
/// `鍵: 型 = 既定, 種類, "画面に出す名前"`。種類は `flag`・`choice`・`number(下限..=上限)`・`color`（型は `String`）
macro_rules! aid_settings {
    ($( $(#[$meta:meta])* $key:ident : $ty:ty = $default:expr, $kind:ident $( ( $range:expr ) )?, $label:literal; )+) => {
        /// v3.5.0 の手助けの設定（要件定義書 §2）
        #[derive(Debug, Clone, PartialEq)]
        pub struct AidSettings {
            $( $(#[$meta])* pub $key: $ty, )+
        }

        impl Default for AidSettings {
            fn default() -> Self {
                Self { $( $key: $default, )+ }
            }
        }

        impl AidSettings {
            /// 鍵（設定ファイルの鍵と同じ。表の順）
            pub const KEYS: &'static [&'static str] = &[$( stringify!($key) ),+];

            /// 画面に出す名前
            pub fn label(key: &str) -> Option<&'static str> {
                match key {
                    $( stringify!($key) => Some($label), )+
                    _ => None,
                }
            }

            /// 項目の種類
            pub fn kind(key: &str) -> Option<AidKind> {
                match key {
                    $( stringify!($key) => Some(aid_settings!(@kind $ty, $kind $( ( $range ) )?)), )+
                    _ => None,
                }
            }

            /// 設定ファイルに書く値
            pub fn get(&self, key: &str) -> Option<String> {
                match key {
                    $( stringify!($key) => Some(AidValue::show(&self.$key)), )+
                    _ => None,
                }
            }

            /// 値を入れる。**鍵が違う・読めない・範囲の外なら変えずに `false`**
            pub fn set(&mut self, key: &str, value: &str) -> bool {
                let value = value.trim().trim_matches('"');
                match key {
                    $( stringify!($key) => {
                        let Some(read) = <$ty as AidValue>::read(value) else {
                            return false;
                        };
                        if let Some(AidKind::Number(range)) = Self::kind(key) {
                            let number: u32 = AidValue::read(value).unwrap_or(0);
                            if !range.contains(&number) {
                                return false;
                            }
                        }
                        self.$key = read;
                        true
                    } )+
                    _ => false,
                }
            }
        }
    };
    (@kind $ty:ty, flag) => { AidKind::Flag };
    (@kind $ty:ty, choice) => { AidKind::Choice(<$ty>::CHOICES) };
    (@kind $ty:ty, number ( $range:expr )) => { AidKind::Number($range) };
    (@kind $ty:ty, color) => { AidKind::Color };
    (@kind $ty:ty, text) => { AidKind::Text };
    (@kind $ty:ty, folder) => { AidKind::Folder };
}

aid_settings! {
    // --- エディタ（表示） ---
    /// 選んだ文字と同じ所を塗る（R-03）
    highlight_occurrences: Occurrences = Occurrences::Selection, choice, "選択した文字列と同じ箇所を強調表示する";
    /// ステータスバーの字数（R-05）
    status_count: StatusCount = StatusCount::Chars, choice, "ステータスバーに表示する文字数";
    /// 空白と改行を字数に入れない（R-05）
    count_skip_spaces: bool = true, flag, "空白と改行を文字数に含めない";
    /// キャレットを画面のどこに保つか（R-11）
    caret_scroll: CaretScroll = CaretScroll::Edge, choice, "キャレットを保つ画面上の位置";
    /// キャレットのある段落以外を薄くする（R-11）
    dim_paragraphs: DimParagraphs = DimParagraphs::Off, choice, "キャレットのある段落以外を薄くする";
    /// 画面の外の見出しを上端に出す（R-12）
    sticky_headings: bool = true, flag, "画面外の見出しを上端に表示する";
    /// 上端に出す見出しの段の数（R-12）
    sticky_headings_max: u32 = 3, number(1..=6), "上端に表示する見出しの数";
    /// 見出しの帯の色（空なら配色の強調色＝ボタンの色）
    sticky_headings_color: String = String::new(), color, "見出しの帯の色（空なら配色の強調色）";
    /// 見出しの帯の色の濃さ（%）。地の色に混ぜる割合
    sticky_headings_opacity: u32 = 15, number(0..=100), "見出しの帯の色の濃さ（%）";
    /// 通知を自動で消すまでの秒数（v3.5.1。0 なら消さない。マウスを乗せている間は数えない）
    notice_timeout: u32 = 10, number(0..=3600), "通知を自動で消すまでの秒数（0 なら消さない）";

    // --- 編集補助（打鍵・貼り付け） ---
    /// Enter で前の行の字下げを引き継ぐ（R-01）
    auto_indent: bool = true, flag, "Enter で前の行のインデントを引き継ぐ";
    /// 開き括弧の後ろでは 1 段深くする（R-01）
    auto_indent_brackets: bool = true, flag, "開き括弧の後ろではインデントを 1 段深くする";
    /// Home で字下げの後ろと行頭を行き来する（R-02）
    smart_home: bool = true, flag, "Home でインデントの後ろと行頭を行き来する";
    /// 選択範囲を段落と見出しの節まで広げる（R-04）
    expand_selection_blocks: bool = true, flag, "選択範囲を拡大するときに段落と見出しのセクションまで広げる";
    /// 行ごとのキャレットに分けたとき、各行の選んだ部分を選んだままにする（R-06）
    split_lines_keep: bool = false, flag, "各行にキャレットを配置したとき、選択を保つ";
    /// HTML を Markdown に直して貼る（R-07）
    paste_html: bool = true, flag, "HTML を Markdown に変換して貼り付ける";
    /// HTML として写すときに見た目の指定（CSS）を付ける（R-08）
    rich_copy_style: bool = true, flag, "HTML としてコピーするときに見た目の指定（CSS）を付ける";
    /// リンクのパスを補う（R-09）
    path_complete: PathComplete = PathComplete::Auto, choice, "リンク・画像のパスを補完する";
    /// 段落を詰め直す桁（R-13）
    reflow_column: u32 = 80, number(20..=400), "段落を再整形する桁数";
    /// クリップボードの履歴を覚える（R-14）
    clipboard_history: bool = true, flag, "切り取り・コピーしたものを履歴に記録する";
    /// クリップボードの履歴の数（R-14）
    clipboard_history_limit: u32 = 20, number(1..=100), "クリップボードの履歴の数";
    /// 行の並べ替えで大文字小文字を区別しない（R-15）
    sort_ignore_case: bool = false, flag, "行の並べ替えで大文字小文字を区別しない";
    /// 絵文字の名前を補う（R-19）
    emoji_complete: EmojiComplete = EmojiComplete::Char, choice, "絵文字の名前（:smile:）を補完する";
    /// 行の先頭の `/` で書式を選んで入れる（v5.2.0 R-10）
    slash_insert: bool = true, flag, "行の先頭に / を入力すると、書式の候補を表示する";
    /// 字下げの字（R-20）
    indent_style: IndentStyle = IndentStyle::Auto, choice, "インデントの文字";
    /// 字下げの空白の数（R-20）
    indent_size: u32 = 4, number(1..=8), "インデントの空白の数";

    // --- プレビュー（v5.1.0） ---
    /// コードブロックの変数（R-05）
    code_variables: bool = true, flag, "コードブロックの変数（{{名前}}）に値を入れてコピーする";
    /// 機密値のマスク（R-06）
    mask_secrets: bool = false, flag, "機密値をマスクする";
    /// マスクする項目名（R-06）
    mask_secret_names: Line = Line(crate::mask::DEFAULT_NAMES.to_owned()), text, "マスクする項目名（, で区切る）";
    /// リンク先のプレビュー（R-07）
    link_preview: bool = true, flag, "リンクにポインターを置くと、リンク先の内容を表示する";

    // --- 常駐とクイックメモ（v5.2.0 R-12。Windows だけ） ---
    /// 通知領域に常駐する
    resident: bool = false, flag, "通知領域に常駐する";
    /// サインインしたときに常駐を始める
    resident_at_sign_in: bool = false, flag, "Windows のサインイン時に開始する";
    /// クイックメモを開くホットキー（空なら使わない）
    hotkey_memo: Line = Line(String::new()), text, "クイックメモを開くホットキー（例: Ctrl+Alt+M）";
    /// 最後に使ったウィンドウを前に出すホットキー（空なら使わない）
    hotkey_show: Line = Line(String::new()), text, "最後に使ったウィンドウを前面に表示するホットキー";
    /// クイックメモの保存先（空なら、初めて保存するときに選ぶ）
    memo_folder: Folder = Folder::default(), folder, "クイックメモの保存先のフォルダー";

    // --- ファイル ---
    /// フォルダーの検索の対象外の名前（v5.3.0 R-14）
    folder_search_ignore: Line = Line(".git, node_modules, target".to_owned()), text, "フォルダーの検索で除外する名前（, で区切る）";
    /// フォルダーの検索で、Markdown のほかに探す拡張子（v5.3.0 R-14）
    folder_search_extensions: Line = Line(String::new()), text, "フォルダーの検索に加える拡張子（例: txt, log）";
    /// 保存するときに前の中身を残す（R-10）
    backup: Backup = Backup::Off, choice, "保存するときに前の内容を残す";
    /// 保存するたびに版を残す（R-10）
    local_history: bool = true, flag, "保存するたびに版を残す（ローカル履歴）";
    /// ローカル履歴に残す数（R-10）
    local_history_limit: u32 = 30, number(1..=500), "ローカル履歴に残す数（ファイルごと）";
    /// ローカル履歴に残すファイルの大きさの上限（KB。R-10）
    local_history_max_kb: u32 = 1024, number(16..=102_400), "ローカル履歴に残すファイルの大きさの上限（KB）";
    /// コピーを保存したら新しいウィンドウで開く（R-16）
    save_copy_open: bool = false, flag, "コピーを保存したら新しいウィンドウで開く";
    /// クリップボードと比べるときにクリップボードを左に出す（R-17）
    clipboard_compare_left: bool = true, flag, "クリップボードと比較するときにクリップボードを左に表示する";
    /// 外で変わった行にしばらく印を出す（v5.0.0 R-03）
    external_change_marks: bool = true, flag, "再読み込みで変わった行に印を表示する（3 秒間）";
    /// 編集中のファイルをほかのアプリから守る（R-18）
    file_lock: FileLock = FileLock::Off, choice, "編集中のファイルをほかのアプリから保護する";
}

impl AidSettings {
    /// 設定ファイルの行（表の順）
    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        for key in Self::KEYS {
            let Some(value) = self.get(key) else {
                continue;
            };
            match Self::kind(key) {
                Some(AidKind::Choice(_) | AidKind::Color | AidKind::Text) => {
                    out.push_str(&format!("{key} = \"{value}\"\n"))
                }
                _ => out.push_str(&format!("{key} = {value}\n")),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_round_trips_through_the_file_lines() {
        let mut changed = AidSettings::default();
        assert!(changed.set("caret_scroll", "center"));
        assert!(changed.set("auto_indent", "false"));
        assert!(changed.set("reflow_column", "72"));
        assert!(changed.set("file_lock", "\"all\""));
        assert!(changed.set("sticky_headings_color", "#3366CC"));
        assert!(changed.set("mask_secret_names", "pin, 合言葉 = x"));
        assert!(changed.set("memo_folder", r"C:\Users\a b\メモ"));
        assert_eq!(
            changed.memo_folder.path(),
            Some(std::path::PathBuf::from("C:/Users/a b/メモ"))
        );
        let mut read = AidSettings::default();
        for line in changed.to_toml().lines() {
            let (key, value) = line.split_once('=').unwrap();
            assert!(read.set(key.trim(), value), "{line}");
        }
        assert_eq!(read, changed);
        assert_eq!(read.caret_scroll, CaretScroll::Center);
        assert_eq!(read.file_lock, FileLock::All);
    }

    /// 色は `#rrggbb` か空だけ。読めた色は小文字にそろえる
    #[test]
    fn colors_are_hex_or_empty() {
        let mut settings = AidSettings::default();
        assert!(settings.set("sticky_headings_color", "3366CC"));
        assert_eq!(settings.sticky_headings_color, "#3366cc");
        assert!(!settings.set("sticky_headings_color", "#36c"));
        assert!(!settings.set("sticky_headings_color", "blue"));
        assert_eq!(settings.sticky_headings_color, "#3366cc");
        assert!(settings.set("sticky_headings_color", "\"\""));
        assert_eq!(settings.sticky_headings_color, "");
        assert!(!settings.set("sticky_headings_opacity", "101"));
    }

    #[test]
    fn bad_values_leave_the_default() {
        let mut settings = AidSettings::default();
        assert!(!settings.set("auto_indent", "maybe"));
        assert!(!settings.set("reflow_column", "5"));
        assert!(!settings.set("caret_scroll", "middle"));
        assert!(!settings.set("no_such_key", "true"));
        assert_eq!(settings, AidSettings::default());
    }

    #[test]
    fn every_key_has_a_label_and_a_kind() {
        for key in AidSettings::KEYS {
            assert!(AidSettings::label(key).is_some(), "{key}");
            assert!(AidSettings::kind(key).is_some(), "{key}");
            assert!(AidSettings::default().get(key).is_some(), "{key}");
        }
    }
}
