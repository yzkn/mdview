//! 一般的なエディタに揃える編集の手助け（v3.4.0。要件定義書 R-01〜R-19）。
//!
//! **新しい操作は `Message::Aid` 1 つで運ぶ。** 既存のメッセージの並び（diff の振り分け・
//! メニューを閉じるかの判定など）を崩さずに足すためである。状態も [`AidState`] 1 つにまとめ、
//! `App` に足す欄を 1 つで済ませる。
//!
//! - `edit`: 行の上下移動（R-07）・括弧の自動で閉じる（R-06）・ドラッグ移動（R-11）・上書き（R-17）・行末の空白（R-18）
//! - `words`: 単語の補完（R-05）
//! - `brackets`: 対応する括弧の強調（R-02）
//! - `files`: パスのコピー・保存先のフォルダーを開く（R-10）
//! - `search_aids`: 範囲の中の検索（R-03）・検索の履歴（R-04）・一致の一覧（R-16）
//! - `marks`: ブックマーク（R-12）・移動の履歴（R-13）・変えた行の印（R-14）
//! - `split`: 編集画面を上下に分ける（R-15）
//! - `macros`: キーボードマクロ（R-19）
//! - `shift`: 編集に合わせて位置をずらす

mod brackets;
mod clips;
mod counts;
mod edit;
mod emoji;
mod expand;
mod file_ops;
mod files;
mod history;
mod indent;
mod lock;
mod macros;
mod marks;
mod occurrences;
mod paths;
mod reflow;
mod rich;
mod screen;
mod search_aids;
pub(super) mod shift;
mod slash;
mod split;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_v35;
mod words;

use iced::Task;

use super::App;
use crate::render::{Action, ChangeKind, Message};

pub(super) use macros::display_name as macro_name;
pub(super) use screen::with_sticky;
pub(super) use search_aids::replace_input_id;

/// 割り当てのある操作（キー割り当て・メニュー・コマンドパレットから呼ぶ）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AidCommand {
    /// 行を上へ・下へ（R-07）
    MoveLineUp,
    MoveLineDown,
    /// 単語の補完（R-05）
    WordComplete,
    /// ファイルのパスをコピー・保存先のフォルダーを開く（R-10）
    CopyPath,
    RevealInFolder,
    /// 選んだ範囲の中で探す（R-03）
    SearchInSelection,
    /// ブックマーク（R-12）
    ToggleBookmark,
    NextBookmark,
    PreviousBookmark,
    ClearBookmarks,
    /// 戻る・進む（R-13）
    NavigateBack,
    NavigateForward,
    /// 編集画面を上下に分ける（R-15）
    SplitEditor,
    /// 一致の一覧（R-16）
    MatchList,
    /// 上書きモード（R-17）
    ToggleOverwrite,
    /// 行末の空白を消す（R-18）
    TrimTrailing,
    /// キーボードマクロの記録を始める・終える / 再生する（R-19）
    MacroRecord,
    MacroPlay,
    /// 選択範囲を広げる・狭める（v3.5.0 R-04）
    ExpandSelection,
    ShrinkSelection,
    /// 文書の統計（v3.5.0 R-05）
    DocumentStats,
    /// ローカル履歴…（v3.5.0 R-10）
    LocalHistory,
    /// 段落を詰め直す（v3.5.0 R-13）
    Reflow,
    /// クリップボードの履歴から貼り付け（v3.5.0 R-14）
    ClipboardHistory,
    /// ファイルの名前を変える・コピーを保存（v3.5.0 R-16）
    RenameFile,
    SaveCopy,
    /// クリップボードと比べる（v3.5.0 R-17）
    CompareClipboard,
    /// 選んだ範囲を行ごとのキャレットに（v3.5.0 R-06）
    SplitIntoLines,
    /// 書式なしで貼り付け（v3.5.0 R-07）
    PastePlain,
    /// HTML として写す（v3.5.0 R-08）
    CopyAsHtml,
    /// 機密値を伏せ字にする（v5.1.0 R-06）
    ToggleMask,
    /// 末尾に追従（v5.2.0 R-08）
    FollowEnd,
    /// 印刷（v5.2.0 R-13）
    Print,
    /// フォルダー内を検索（v5.3.0 R-14）
    FolderSearch,
    /// 次の表示モードへ（v5.3.0）
    CycleView,
}

impl AidCommand {
    pub const ALL: [AidCommand; 35] = [
        Self::MoveLineUp,
        Self::MoveLineDown,
        Self::WordComplete,
        Self::CopyPath,
        Self::RevealInFolder,
        Self::SearchInSelection,
        Self::ToggleBookmark,
        Self::NextBookmark,
        Self::PreviousBookmark,
        Self::ClearBookmarks,
        Self::NavigateBack,
        Self::NavigateForward,
        Self::SplitEditor,
        Self::MatchList,
        Self::ToggleOverwrite,
        Self::TrimTrailing,
        Self::MacroRecord,
        Self::MacroPlay,
        Self::ExpandSelection,
        Self::ShrinkSelection,
        Self::DocumentStats,
        Self::SplitIntoLines,
        Self::PastePlain,
        Self::CopyAsHtml,
        Self::LocalHistory,
        Self::Reflow,
        Self::ClipboardHistory,
        Self::RenameFile,
        Self::SaveCopy,
        Self::CompareClipboard,
        Self::ToggleMask,
        Self::FollowEnd,
        Self::Print,
        Self::FolderSearch,
        Self::CycleView,
    ];

    /// 設定ファイルに書く名前。**変えない**
    pub fn id(self) -> &'static str {
        match self {
            Self::MoveLineUp => "move_line_up",
            Self::MoveLineDown => "move_line_down",
            Self::WordComplete => "word_complete",
            Self::CopyPath => "copy_path",
            Self::RevealInFolder => "reveal_in_folder",
            Self::SearchInSelection => "search_in_selection",
            Self::ToggleBookmark => "toggle_bookmark",
            Self::NextBookmark => "next_bookmark",
            Self::PreviousBookmark => "previous_bookmark",
            Self::ClearBookmarks => "clear_bookmarks",
            Self::NavigateBack => "navigate_back",
            Self::NavigateForward => "navigate_forward",
            Self::SplitEditor => "split_editor",
            Self::MatchList => "match_list",
            Self::ToggleOverwrite => "toggle_overwrite",
            Self::TrimTrailing => "trim_trailing",
            Self::MacroRecord => "macro_record",
            Self::MacroPlay => "macro_play",
            Self::ExpandSelection => "expand_selection",
            Self::ShrinkSelection => "shrink_selection",
            Self::DocumentStats => "document_stats",
            Self::SplitIntoLines => "split_into_lines",
            Self::PastePlain => "paste_plain",
            Self::CopyAsHtml => "copy_as_html",
            Self::LocalHistory => "local_history",
            Self::Reflow => "reflow",
            Self::ClipboardHistory => "clipboard_history",
            Self::RenameFile => "rename_file",
            Self::SaveCopy => "save_copy",
            Self::CompareClipboard => "compare_clipboard",
            Self::ToggleMask => "toggle_mask",
            Self::FollowEnd => "follow_end",
            Self::Print => "print",
            Self::FolderSearch => "folder_search",
            Self::CycleView => "cycle_view",
        }
    }

    /// メニュー・設定画面に出す名前
    pub fn label(self) -> &'static str {
        match self {
            Self::MoveLineUp => "行を上へ移動",
            Self::MoveLineDown => "行を下へ移動",
            Self::WordComplete => "単語の補完",
            Self::CopyPath => "ファイルのパスをコピー",
            Self::RevealInFolder => "保存先のフォルダーを開く",
            Self::SearchInSelection => "選択範囲内を検索（切り替え）",
            Self::ToggleBookmark => "ブックマークの切り替え",
            Self::NextBookmark => "次のブックマーク",
            Self::PreviousBookmark => "前のブックマーク",
            Self::ClearBookmarks => "ブックマークをすべて削除",
            Self::NavigateBack => "戻る",
            Self::NavigateForward => "進む",
            Self::SplitEditor => "編集画面を上下に分割",
            Self::MatchList => "一致箇所の一覧（検索バー）",
            Self::ToggleOverwrite => "上書きモード",
            Self::TrimTrailing => "行末の空白を削除",
            Self::MacroRecord => "マクロの記録の開始・終了",
            Self::MacroPlay => "直前のマクロを再生",
            Self::ExpandSelection => "選択範囲を拡大",
            Self::ShrinkSelection => "選択範囲を縮小",
            Self::DocumentStats => "文書の統計",
            Self::SplitIntoLines => "選択範囲の各行にキャレットを配置",
            Self::PastePlain => "書式なしで貼り付け",
            Self::CopyAsHtml => "HTML としてコピー",
            Self::LocalHistory => "ローカル履歴",
            Self::Reflow => "段落を再整形",
            Self::ClipboardHistory => "クリップボードの履歴から貼り付け",
            Self::RenameFile => "ファイル名を変更",
            Self::SaveCopy => "コピーを保存",
            Self::CompareClipboard => "クリップボードと比較",
            Self::ToggleMask => "機密値をマスク",
            Self::FollowEnd => "末尾に追従",
            Self::Print => "印刷",
            Self::FolderSearch => "フォルダー内を検索",
            Self::CycleView => "次の表示モード",
        }
    }

    /// メニューに出す名前。**画面やダイアログを開くものだけ「…」を付ける**。
    /// 割り当ての画面・打鍵の一覧は `label`（ほかの操作と同じく「…」を付けない）
    pub fn menu_label(self) -> String {
        match self {
            Self::LocalHistory
            | Self::RenameFile
            | Self::SaveCopy
            | Self::Print
            | Self::FolderSearch => {
                format!("{}…", self.label())
            }
            _ => self.label().to_owned(),
        }
    }

    /// 既定の打鍵（要件定義書 §3）
    pub fn default_keys(self) -> &'static [&'static str] {
        match self {
            Self::MoveLineUp => &["Alt+Up"],
            Self::MoveLineDown => &["Alt+Down"],
            Self::WordComplete => &["Ctrl+Space"],
            Self::ToggleBookmark => &["Ctrl+F2"],
            Self::NextBookmark => &["F2"],
            Self::PreviousBookmark => &["Shift+F2"],
            Self::NavigateBack => &["Alt+Left"],
            Self::NavigateForward => &["Alt+Right"],
            Self::ToggleOverwrite => &["Insert"],
            Self::MacroRecord => &["Ctrl+Shift+R"],
            Self::MacroPlay => &["Ctrl+Shift+E"],
            Self::ExpandSelection => &["Ctrl+W"],
            Self::ShrinkSelection => &["Ctrl+Shift+W"],
            Self::SplitIntoLines => &["Shift+Alt+I"],
            Self::PastePlain => &["Ctrl+Shift+V"],
            Self::Reflow => &["Alt+Q"],
            Self::ClipboardHistory => &["Ctrl+Alt+V"],
            Self::Print => &["Ctrl+P"],
            Self::FolderSearch => &["Ctrl+Shift+F"],
            Self::CycleView => &["Ctrl+Shift+M"],
            Self::CopyPath
            | Self::RevealInFolder
            | Self::SearchInSelection
            | Self::ClearBookmarks
            | Self::SplitEditor
            | Self::MatchList
            | Self::TrimTrailing
            | Self::DocumentStats
            | Self::CopyAsHtml
            | Self::LocalHistory
            | Self::RenameFile
            | Self::SaveCopy
            | Self::CompareClipboard
            | Self::ToggleMask
            | Self::FollowEnd => &[],
        }
    }

    /// 入力欄に焦点があっても効かせるか（本文を書き換えず、キャレットも動かさないもの）
    pub fn works_in_inputs(self) -> bool {
        matches!(
            self,
            Self::CopyPath
                | Self::RevealInFolder
                | Self::SearchInSelection
                | Self::SplitEditor
                | Self::MatchList
                | Self::DocumentStats
                | Self::ToggleMask
                | Self::FollowEnd
                | Self::Print
                | Self::FolderSearch
                | Self::CycleView
        )
    }

    pub fn message(self) -> Message {
        Message::Aid(Aid::Run(self))
    }

    /// diff の画面で編集中の面へ回すか（`true`）・止めるか（`false`）。止めるのは編集中の文書に結び付くもの
    fn to_pane(self) -> bool {
        matches!(
            self,
            Self::MoveLineUp
                | Self::MoveLineDown
                | Self::WordComplete
                | Self::SearchInSelection
                | Self::MatchList
                | Self::ToggleOverwrite
                | Self::TrimTrailing
                | Self::ExpandSelection
                | Self::ShrinkSelection
                | Self::SplitIntoLines
                | Self::PastePlain
                | Self::Reflow
                | Self::ClipboardHistory
        )
    }
}

/// `Message::Aid` が運ぶもの
#[derive(Debug, Clone)]
pub enum Aid {
    /// 割り当てのある操作
    Run(AidCommand),
    /// 検索欄・置換欄で ↑ / ↓ を押した（R-04）。どちらの欄かは焦点を聞いてから決める
    HistoryKey {
        older: bool,
    },
    /// 焦点のある欄が分かった（`replace` なら置換欄）
    History {
        replace: bool,
        older: bool,
    },
    /// 一致の一覧の何番目かを押した（R-16）
    MatchPick(usize),
    /// 変えた行を比べ終わった（R-14。比べた本文の版と、行ごとの印）
    ChangeMarks {
        version: u64,
        marks: Vec<(usize, ChangeKind)>,
    },
    /// 上下に分けた面のうち、操作の相手でないほうからの知らせ（R-15）
    OtherPane(Action),
    /// マクロの何手目を流すか（R-19。再生の途中）
    MacroStep(usize),
    /// 記録を終えたマクロの名前・説明の欄に打った・保存する・保存しない（v3.5.1）
    MacroTitle(String),
    MacroDescription(String),
    MacroSave,
    MacroDiscard,
    /// 保存したマクロを再生する・削除する（v3.5.1。番号は保存した並び）
    MacroPlaySaved(usize),
    MacroDelete(usize),
    /// 字数を数え終わった（v3.5.0 R-05。数えた本文の版と結果）
    Counts {
        version: u64,
        counts: counts::Counts,
    },
    /// クリップボードの HTML を直した Markdown（v3.5.0 R-07。直せなければ `None`）
    PastedHtml(Option<String>),
    /// 書式なしで貼る文字（v3.5.0 R-07）
    PlainText(Option<String>),
    /// 設定のフォルダーを選ぶ・選んだ（v5.2.0 R-12。設定の鍵）
    PickFolder(&'static str),
    PickedFolder(&'static str, Option<std::path::PathBuf>),
    /// 常駐の状態（v5.2.0 R-12。`crate::resident` の印）
    Resident(Result<u32, String>),
    /// 裏の仕事の結果を知らせに出す
    Notice(String),
    /// 浮かせた一覧の何番目かを選んだ・閉じた（v3.5.0 R-10）
    ListPick(usize),
    ListClose,
    /// 固定表示の見出しを押した（v3.5.0 R-12。見出しの行）
    StickyJump(usize),
    /// 名前の変更・コピーの保存先が決まった（v3.5.0 R-16。やめたら `None`）
    RenamePicked(Option<std::path::PathBuf>),
    SaveCopyPicked(Option<std::path::PathBuf>),
    /// 比べるクリップボードの文字（v3.5.0 R-17）
    ClipboardCompare(Option<String>),
}

impl Aid {
    /// diff の画面での扱い（`super::diff::route`）
    pub(super) fn route(&self) -> super::diff::Route {
        use super::diff::Route;
        match self {
            Aid::Run(command) if command.to_pane() => Route::Pane,
            Aid::HistoryKey { .. }
            | Aid::History { .. }
            | Aid::MatchPick(_)
            | Aid::PastedHtml(_)
            | Aid::PlainText(_) => Route::Pane,
            // 裏で比べた結果は受け取る（出すかは受けた側で決める）
            Aid::ChangeMarks { .. }
            | Aid::Counts { .. }
            | Aid::Notice(_)
            | Aid::ListPick(_)
            | Aid::ListClose
            | Aid::StickyJump(_)
            | Aid::RenamePicked(_)
            | Aid::SaveCopyPicked(_)
            | Aid::PickFolder(_)
            | Aid::PickedFolder(..)
            | Aid::Resident(_)
            | Aid::ClipboardCompare(_) => Route::Pass,
            // マクロは流し直す 1 手ずつが振り分けを通る
            Aid::Run(AidCommand::MacroRecord | AidCommand::MacroPlay | AidCommand::ToggleMask)
            | Aid::MacroStep(_)
            | Aid::MacroTitle(_)
            | Aid::MacroDescription(_)
            | Aid::MacroSave
            | Aid::MacroDiscard
            | Aid::MacroPlaySaved(_)
            | Aid::MacroDelete(_) => Route::Pass,
            Aid::Run(_) | Aid::OtherPane(_) => Route::Blocked,
        }
    }

    /// 移動の履歴に積むか（R-13）。**戻る・進むそのものと、裏の知らせは積まない**
    fn records_jump(&self) -> bool {
        match self {
            Aid::Run(command) => !matches!(
                command,
                AidCommand::NavigateBack
                    | AidCommand::NavigateForward
                    | AidCommand::MoveLineUp
                    | AidCommand::MoveLineDown
                    | AidCommand::MacroRecord
                    | AidCommand::MacroPlay
                    | AidCommand::ExpandSelection
                    | AidCommand::ShrinkSelection
                    | AidCommand::DocumentStats
                    | AidCommand::SplitIntoLines
                    | AidCommand::PastePlain
                    | AidCommand::CopyAsHtml
                    | AidCommand::LocalHistory
                    | AidCommand::Reflow
                    | AidCommand::ClipboardHistory
                    | AidCommand::RenameFile
                    | AidCommand::SaveCopy
                    | AidCommand::CompareClipboard
                    | AidCommand::ToggleMask
                    | AidCommand::FollowEnd
                    | AidCommand::Print
                    | AidCommand::FolderSearch
                    | AidCommand::CycleView
            ),
            Aid::MatchPick(_) | Aid::StickyJump(_) => true,
            Aid::OtherPane(action) => marks::records_jump(&Message::Editor(action.clone())),
            Aid::HistoryKey { .. }
            | Aid::History { .. }
            | Aid::ChangeMarks { .. }
            | Aid::Counts { .. }
            | Aid::PastedHtml(_)
            | Aid::PickFolder(_)
            | Aid::PickedFolder(..)
            | Aid::Resident(_)
            | Aid::PlainText(_)
            | Aid::Notice(_)
            | Aid::ListPick(_)
            | Aid::ListClose
            | Aid::RenamePicked(_)
            | Aid::SaveCopyPicked(_)
            | Aid::ClipboardCompare(_)
            | Aid::MacroStep(_)
            | Aid::MacroTitle(_)
            | Aid::MacroDescription(_)
            | Aid::MacroSave
            | Aid::MacroDiscard
            | Aid::MacroPlaySaved(_)
            | Aid::MacroDelete(_) => false,
        }
    }
}

/// ステータスバーの字下げの印（v3.5.0 R-20。`&'static str` で渡すため並べておく）
const SPACE_FLAGS: [&str; 8] = [
    "空白 1", "空白 2", "空白 3", "空白 4", "空白 5", "空白 6", "空白 7", "空白 8",
];

/// 編集の手助けの状態
#[derive(Debug, Default)]
pub(super) struct AidState {
    /// 枠を引く括弧の組（R-02。バイト位置）
    pub brackets: Option<(usize, usize)>,
    /// 括弧を探し直すかの目印（本文の版・行・桁）
    bracket_key: Option<(u64, usize, usize)>,
    /// 自動で入れた閉じ（R-06。バイト位置）。打てば飛ばす
    auto_closed: Vec<usize>,
    /// 検索の履歴のどこを見ているか（R-04。`(置換欄か, 添字)`）
    history_at: Option<(bool, usize)>,
    /// 上書きモード（R-17。設定には残さない）
    pub overwrite: bool,
    /// 一致の一覧を出しているか（R-16）
    pub match_list: bool,
    /// ブックマーク（R-12。行の頭のバイト位置。前から順）
    bookmarks: Vec<usize>,
    /// 移動の履歴（R-13。バイト位置。古い順）
    back: Vec<usize>,
    forward: Vec<usize>,
    /// 文書を差し替えた回数（R-13。差し替えをまたいだ移動は積まない）
    generation: u64,
    /// 保存してある元（R-14）と、そのときの本文の版
    baseline: Option<ropey::Rope>,
    baseline_version: Option<u64>,
    /// 変えた行の印（R-14）と、それを比べた版・比べている版
    changes: Vec<(usize, ChangeKind)>,
    changes_version: Option<u64>,
    changes_pending: Option<u64>,
    /// 最後に書き換えた時刻（R-14。打鍵が止まってから比べる）
    edited_at: Option<std::time::Instant>,
    /// 行番号の欄の印（R-12・R-14。描くときに渡す）
    pub gutter: crate::render::GutterMarks,
    /// 編集画面を上下に分けているとき（R-15）
    pub split: Option<split::Split>,
    /// キーボードマクロ（R-19）
    pub macros: macros::MacroState,
    /// 開いた文書から判定した字下げ（v3.5.0 R-20。判定できなければ `None`）
    detected_indent: Option<indent::IndentUnit>,
    /// 選んだ文字と同じ所（v3.5.0 R-03。バイト位置）と、探し直すかの目印（版・行・桁・選択の起点・設定）
    pub occurrences: Vec<crate::search::Match>,
    occurrence_key: Option<(
        u64,
        usize,
        usize,
        Option<usize>,
        crate::io::aid_settings::Occurrences,
    )>,
    /// 選択範囲を広げる前の選択（v3.5.0 R-04。古い順）と、最後に広げた結果（版・始め・終わり）
    expand_stack: Vec<std::ops::Range<usize>>,
    expand_key: Option<(u64, usize, usize)>,
    /// 数えた字数（v3.5.0 R-05。数えた版と結果）と、数えている版
    counts: Option<(u64, counts::Counts)>,
    counts_pending: Option<u64>,
    /// 読んだフォルダーの中身（v3.5.0 R-09）
    paths: paths::PathCache,
    /// フォルダーの候補を選んだ。次の決め直しで中の候補を出す（v3.5.0 R-09）
    pub path_follow: bool,
    /// Esc で閉じた `/`（行と位置。v5.2.0 R-10）
    pub slash_closed: Option<(usize, usize)>,
    /// 常駐の状態（v5.2.0 R-12。聞くまで `None`）
    pub resident: Option<Result<u32, String>>,
    /// 浮かせて出している一覧（v3.5.0 R-10 ローカル履歴）
    pub list: Option<history::AidList>,
    /// バックアップと履歴の置き場を決め打ちする（試験だけ。`None` なら設定のフォルダー）
    pub data_root: Option<std::path::PathBuf>,
    /// この窓で切り取り・コピーしたもの（v3.5.0 R-14。新しい順）
    clips: Vec<String>,
    /// 掛けているロックと、掛けられなかったファイル（v3.5.0 R-18）
    lock: Option<lock::HeldLock>,
    lock_failed: Option<(std::path::PathBuf, crate::io::aid_settings::FileLock)>,
}

/// メニューに要る手助けの状態（`menu::Context` へ写す）
#[derive(Debug, Clone, Copy, Default)]
pub struct MenuState {
    /// 保存先のあるファイルか（R-10。無題・URL では押せない）
    pub has_file: bool,
    /// ブックマークがあるか（R-12）
    pub has_bookmarks: bool,
    /// 戻れる・進めるか（R-13）
    pub can_back: bool,
    pub can_forward: bool,
    /// 上下に分けているか（R-15）・上書きモードか（R-17）
    pub split: bool,
    pub overwrite: bool,
    /// マクロを記録中か・再生できるか（R-19）
    pub recording: bool,
    pub has_macro: bool,
    /// 機密値を伏せているか・伏せ字の上で右クリックしたか（v5.1.0 R-06）
    pub mask: bool,
    /// 末尾に追従しているか（v5.2.0 R-08）
    pub follow: bool,
    pub masked_value: bool,
}

impl App {
    /// `Message::Aid` を受ける
    pub(super) fn aid(&mut self, aid: Aid) -> Task<Message> {
        match aid {
            Aid::Run(command) => return self.run_aid(command),
            Aid::HistoryKey { older } => return self.history_key(older),
            Aid::History { replace, older } => {
                if self.step_history(replace, older) && !replace {
                    return self.run_search();
                }
            }
            Aid::MatchPick(index) => self.pick_match(index),
            Aid::ChangeMarks { version, marks } => self.accept_change_marks(version, marks),
            Aid::OtherPane(action) => return self.other_pane(action),
            Aid::MacroStep(index) => return self.macro_step(index),
            Aid::MacroTitle(title) => self.macro_title_input(title),
            Aid::MacroDescription(text) => self.macro_description_input(text),
            Aid::MacroSave => return self.save_macro(),
            Aid::MacroDiscard => return self.discard_macro(),
            Aid::MacroPlaySaved(index) => return self.play_saved_macro(index),
            Aid::MacroDelete(index) => self.delete_saved_macro(index),
            Aid::Counts { version, counts } => self.accept_counts(version, counts),
            Aid::PastedHtml(markdown) => return self.pasted_html(markdown),
            Aid::PlainText(text) => self.pasted_plain(text),
            Aid::PickFolder(key) => {
                if !self.picking {
                    return self
                        .ask(super::picker::Picker::folder())
                        .map(move |path| Message::Aid(Aid::PickedFolder(key, path)));
                }
            }
            Aid::PickedFolder(key, path) => {
                self.picking = false;
                if let Some(path) = path {
                    let change =
                        super::settings_view::SettingChange::Aid(key, path.display().to_string());
                    return self.handle(Message::Setting(change));
                }
            }
            Aid::Resident(status) => self.aids.resident = Some(status),
            Aid::Notice(text) => self.notice = Some(super::notice::Notice::plain(text)),
            Aid::ListPick(index) => return self.pick_from_list(index),
            Aid::ListClose => self.aids.list = None,
            Aid::StickyJump(line) => self.sticky_jump(line),
            Aid::RenamePicked(chosen) => self.renamed(chosen),
            Aid::SaveCopyPicked(chosen) => self.copy_saved(chosen),
            Aid::ClipboardCompare(text) => return self.clipboard_compared(text),
        }
        Task::none()
    }

    fn run_aid(&mut self, command: AidCommand) -> Task<Message> {
        match command {
            AidCommand::MoveLineUp => self.move_lines(true),
            AidCommand::MoveLineDown => self.move_lines(false),
            AidCommand::WordComplete => self.complete_word(),
            AidCommand::CopyPath => return self.copy_path(),
            AidCommand::RevealInFolder => self.reveal_in_folder(),
            AidCommand::SearchInSelection => return self.toggle_search_scope(),
            AidCommand::ToggleBookmark => self.toggle_bookmark(),
            AidCommand::NextBookmark => self.step_bookmark(true),
            AidCommand::PreviousBookmark => self.step_bookmark(false),
            AidCommand::ClearBookmarks => self.clear_bookmarks(),
            AidCommand::NavigateBack => self.navigate(true),
            AidCommand::NavigateForward => self.navigate(false),
            AidCommand::SplitEditor => self.toggle_split(),
            AidCommand::MatchList => self.aids.match_list = !self.aids.match_list,
            AidCommand::ToggleOverwrite => self.aids.overwrite = !self.aids.overwrite,
            AidCommand::TrimTrailing => self.trim_trailing(),
            AidCommand::MacroRecord => return self.toggle_macro_recording(),
            AidCommand::MacroPlay => return self.play_macro(),
            AidCommand::ExpandSelection => self.expand_selection(),
            AidCommand::ShrinkSelection => self.shrink_selection(),
            AidCommand::DocumentStats => self.document_stats(),
            AidCommand::SplitIntoLines => self.split_into_lines(),
            AidCommand::PastePlain => return self.paste_plain(),
            AidCommand::CopyAsHtml => return self.copy_as_html(),
            AidCommand::LocalHistory => self.open_local_history(),
            AidCommand::Reflow => self.reflow_paragraph(),
            AidCommand::ClipboardHistory => self.clipboard_history(),
            AidCommand::RenameFile => return self.rename_file(),
            AidCommand::SaveCopy => return self.save_copy(),
            AidCommand::CompareClipboard => return self.compare_clipboard(),
            AidCommand::ToggleMask => self.toggle_mask(),
            AidCommand::FollowEnd => return self.toggle_follow(),
            AidCommand::Print => self.open_print_dialog(),
            AidCommand::FolderSearch => return self.open_folder_search(),
            AidCommand::CycleView => return self.handle(Message::SetMode(self.next_view())),
        }
        Task::none()
    }

    /// `update` の出口で合わせる（括弧の強調・自動で閉じた印・行番号の欄の印）
    pub(super) fn sync_aids(&mut self) {
        self.sync_brackets();
        self.forget_auto_closed();
        self.sync_gutter_marks();
        self.sync_occurrences();
        self.sync_file_lock();
        self.sync_reading();
    }

    /// 文書を差し替えたとき（v3.5.0 の手助け）
    pub(super) fn reset_aids_v35(&mut self) {
        self.aids.occurrence_key = None;
        self.aids.occurrences.clear();
        self.aids.expand_stack.clear();
        self.aids.expand_key = None;
        self.aids.counts = None;
        self.aids.counts_pending = None;
        self.aids.paths = paths::PathCache::default();
        self.aids.path_follow = false;
        self.aids.slash_closed = None;
        self.aids.list = None;
    }

    /// 設定画面で手助けの設定を変えた（v3.5.0）。変えた鍵に応じて状態を合わせる
    pub(super) fn aid_setting_changed(&mut self, key: &str) {
        match key {
            // 表示を決め直す（次の描画で出す）
            "highlight_occurrences" => self.aids.occurrence_key = None,
            "clipboard_history" | "clipboard_history_limit" => self.trim_clips(),
            // 掛けられなかったものも試し直す
            "file_lock" => self.aids.lock_failed = None,
            _ => {}
        }
        self.sync_aids();
    }

    /// メニューへ渡す状態
    pub(super) fn aid_menu(&self) -> MenuState {
        MenuState {
            has_file: self.meta.path.is_some() && self.meta.url.is_none(),
            has_bookmarks: !self.aids.bookmarks.is_empty(),
            can_back: !self.aids.back.is_empty(),
            can_forward: !self.aids.forward.is_empty(),
            split: self.aids.split.is_some(),
            overwrite: self.aids.overwrite,
            recording: self.aids.macros.recording(),
            // 保存したものがあれば再生できる（v3.5.1）
            has_macro: self.aids.macros.has_macro() || !self.settings.macros.is_empty(),
            mask: self.settings.aid.mask_secrets,
            follow: self.follow != super::follow::Follow::Off,
            masked_value: self.reading.value.is_some(),
        }
    }

    /// 選んでいる字数と行数（R-08。ステータスバーの `{selection}`）
    pub(super) fn selection_size(&self) -> Option<(usize, usize)> {
        let range = self.selected()?;
        let rope = self.document.text();
        let chars = rope.byte_to_char(range.end) - rope.byte_to_char(range.start);
        let first = rope.byte_to_line(range.start);
        // **終わりが行頭なら、その行は数えない**（行を選んだときに 1 行多く出さない）
        let probe = range.end.saturating_sub(1).max(range.start);
        let last = rope.byte_to_line(probe);
        Some((chars, last - first + 1))
    }

    /// 状態の印（R-08。ステータスバーの `{flags}`）
    pub(super) fn status_flags(&self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        if self.aids.overwrite {
            flags.push("上書き");
        }
        if self.aids.macros.recording() {
            flags.push("● マクロを記録中");
        }
        flags.extend(self.follow_flag());
        // 編集中のファイルをロックしている（v3.5.0 R-18）
        if self.is_locked() {
            flags.push("ロック");
        }
        // 字下げが空白のとき、その数（v3.5.0 R-20）
        if let indent::IndentUnit::Spaces(size) = self.indent_unit() {
            flags.push(SPACE_FLAGS[usize::from(size.clamp(1, 8)) - 1]);
        }
        flags
    }

    /// 行番号の欄の印（描くとき。何も無ければ渡さない）
    pub(super) fn gutter_marks(&self) -> Option<&crate::render::GutterMarks> {
        let marks = &self.aids.gutter;
        (!marks.bookmarks.is_empty() || !marks.changes.is_empty()).then_some(marks)
    }

    /// 編集を当てる前に、覚えている位置をずらす（`apply_edits` から呼ぶ）。
    ///
    /// **比べる画面の面の編集はずらさない**（面の文書は編集中の文書と別）
    pub(super) fn shift_aids(&mut self, edits: &[crate::document::history::Edit]) {
        if self.diff_own {
            return;
        }
        for edit in edits {
            self.aids
                .auto_closed
                .retain_mut(|at| match shift::byte(*at, edit) {
                    Some(moved) => {
                        *at = moved;
                        true
                    }
                    None => false,
                });
            if let Some(scope) = self.search.scope.clone() {
                self.search.scope = shift::range(scope, edit);
            }
            self.shift_marks(edit);
            self.shift_split(edit);
        }
    }

    /// 編集を当てたあと（`apply_edits` の終わり）。分けたもう片方の面のキャレットを行・桁に戻す
    pub(super) fn settle_aids(&mut self) {
        if self.diff_own {
            return;
        }
        self.settle_split();
    }
}
