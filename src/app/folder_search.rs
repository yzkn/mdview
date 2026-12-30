//! フォルダーの検索の画面（v5.3.0 R-14）。下の階層までの Markdown を探し、ファイルごとにまとめて出す。
//!
//! **本文を覆う画面**（フォルダーの比較と同じ）。探すのは `crate::search::folder` で、専用のスレッドで動かし、
//! 見つかったものから順に受け取る。条件を変えたら前の検索を止めて始め直す。打っている間は少し待つ。
//!
//! **一覧は見えている行だけを組み立てる**（5,000 行を毎回並べると、スクロールが重くなる）。行の高さは
//! どれも同じにして、位置から行の番号を決める。
//!
//! 検索語と結果はディスクに残さない。残すのは、最近使ったフォルダーの場所だけ。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use iced::widget::{button, column, container, mouse_area, row, text, Space};
use iced::{Element, Length, Task};

use super::{fluent, App};
use crate::render::Message;
use crate::search::folder::{self, FileHit, Matcher, Scope, Summary, MAX_LINES};

/// 1 ファイルにつき、はじめに出す行の数
const SHOWN_LINES: usize = 3;
/// 一覧の 1 行の高さ
const ROW_HEIGHT: f32 = 24.0;
/// 見えている範囲の外に、余分に組み立てる行の数
const OVERSCAN: usize = 4;
/// 打ち終わったとみなすまでの間
const TYPING: Duration = Duration::from_millis(250);
/// 選んだ行の前後に出す行の数
const AROUND: usize = 3;
/// 検索する文字の初めの値に使う、選んだ文字の長さの上限
const SEED_MAX: usize = 200;

fn input_id() -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::new("folder-search-input")
}

fn list_id() -> iced::advanced::widget::Id {
    iced::advanced::widget::Id::new("folder-search-list")
}

/// 探す条件
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// 一覧の 1 行（`hits` の番号）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    File(usize),
    /// ファイルの番号と、その中の何行目の一致か
    Line(usize, usize),
    /// 残りの行を出す
    More(usize),
}

impl Row {
    fn file(self) -> usize {
        match self {
            Row::File(file) | Row::Line(file, _) | Row::More(file) => file,
        }
    }
}

/// 動いている検索。**捨てると止まる**
#[derive(Debug)]
struct Job(Arc<AtomicBool>);

impl Drop for Job {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// 選んだ行の前後
#[derive(Debug)]
struct Context {
    path: PathBuf,
    line: usize,
    /// 最初の行番号（0 から）と行
    lines: Result<(usize, Vec<String>), String>,
}

/// フォルダーの検索の画面
#[derive(Debug, Default)]
pub struct FolderSearch {
    pub root: Option<PathBuf>,
    pub query: Query,
    recent: Vec<PathBuf>,
    pub hits: Vec<FileHit>,
    /// 残りの行も出しているファイル
    expanded: HashSet<usize>,
    pub rows: Vec<Row>,
    pub selected: Option<usize>,
    /// 一覧のスクロールの位置と、見えている高さ
    offset: f32,
    height: f32,
    /// 頼んだ番号（**古い答えは捨てる**）
    generation: u64,
    job: Option<Job>,
    /// 打ち終わりを待っている（まだ探し始めていない）
    pub waiting: bool,
    pub scanned: usize,
    pub total: usize,
    pub summary: Option<Summary>,
    /// 探せない理由（正規表現の誤り・フォルダーを読めない）
    pub error: Option<String>,
    context: Option<Context>,
}

/// 検索のスレッドから届くもの
#[derive(Debug, Clone)]
pub enum Progress {
    Started,
    Found(folder::Event),
    Finished(Result<Summary, String>),
}

/// フォルダーの検索の画面へのメッセージ
#[derive(Debug, Clone)]
pub enum FolderSearchMessage {
    Input(String),
    CaseSensitive(bool),
    WholeWord(bool),
    Regex(bool),
    /// フォルダーを選ぶ・選んだ
    Browse,
    Picked(Option<PathBuf>),
    Root(PathBuf),
    /// `Enter`。探し始めていなければすぐに探し、そうでなければ選んだ行を開く
    Submit,
    /// 途中で止める
    Cancel,
    Progress(u64, Progress),
    Scrolled {
        offset: f32,
        height: f32,
    },
    /// 一覧の見えている高さが分かった・変わった
    Resized(f32),
    Select(usize),
    /// 選択を動かす（行の数）
    Step(isize),
    Open(usize),
    /// 選んだ行の前後を読んだ
    Context {
        path: PathBuf,
        line: usize,
        lines: Result<(usize, Vec<String>), String>,
    },
    /// ほかのウィンドウで開いているかを問い合わせた
    Asked {
        path: PathBuf,
        line: usize,
        elsewhere: bool,
    },
    Close,
}

fn send(message: FolderSearchMessage) -> Message {
    Message::FolderSearch(message)
}

impl FolderSearch {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// 一致した行の数
    pub fn lines(&self) -> usize {
        self.hits.iter().map(|hit| hit.lines.len()).sum()
    }

    fn clear(&mut self) {
        self.hits.clear();
        self.expanded.clear();
        self.rows.clear();
        self.selected = None;
        self.context = None;
        self.offset = 0.0;
        self.scanned = 0;
        self.total = 0;
        self.summary = None;
        self.error = None;
    }

    /// ファイル 1 つ分の行を、一覧の末尾に足す
    fn push_rows(rows: &mut Vec<Row>, file: usize, hit: &FileHit, expanded: bool) {
        rows.push(Row::File(file));
        let shown = if expanded {
            hit.lines.len()
        } else {
            hit.lines.len().min(SHOWN_LINES)
        };
        rows.extend((0..shown).map(|line| Row::Line(file, line)));
        if shown < hit.lines.len() {
            rows.push(Row::More(file));
        }
    }

    fn accept(&mut self, event: folder::Event) {
        self.scanned = event.scanned;
        self.total = event.total;
        for hit in event.hits {
            Self::push_rows(&mut self.rows, self.hits.len(), &hit, false);
            self.hits.push(hit);
        }
    }

    /// 残りの行を出す。**選択は同じ位置に残す**（「ほか n 件」の所に、続きの行が来る）
    fn expand(&mut self, file: usize) {
        if !self.expanded.insert(file) {
            return;
        }
        self.rows.clear();
        for (index, hit) in self.hits.iter().enumerate() {
            Self::push_rows(&mut self.rows, index, hit, self.expanded.contains(&index));
        }
    }

    /// 行が指すファイルと行番号（0 から）
    pub fn target(&self, row: Row) -> Option<(PathBuf, usize)> {
        let hit = self.hits.get(row.file())?;
        let line = match row {
            Row::Line(_, index) => hit.lines.get(index)?.line,
            _ => hit.lines.first().map_or(0, |line| line.line),
        };
        Some((self.root.as_ref()?.join(&hit.path), line))
    }

    /// 行の文字（試験の口に見せる）
    pub fn row_text(&self, row: Row) -> String {
        let hit = &self.hits[row.file()];
        match row {
            Row::File(_) => hit.path.to_string_lossy().replace('\\', "/"),
            Row::Line(_, line) => {
                format!("{}: {}", hit.lines[line].line + 1, hit.lines[line].text)
            }
            Row::More(_) => format!("ほか {} 行を表示", hit.lines.len() - SHOWN_LINES),
        }
    }

    /// スクロールの位置（試験の口に見せる）
    pub fn offset(&self) -> f32 {
        self.offset
    }

    /// 前後の行として出している数（試験の口に見せる。出していなければ `None`）
    pub fn context_lines(&self) -> Option<usize> {
        let (_, lines) = self.context.as_ref()?.lines.as_ref().ok()?;
        Some(lines.len())
    }

    /// 見えている行の範囲
    fn visible(&self) -> std::ops::Range<usize> {
        let first = ((self.offset / ROW_HEIGHT) as usize).saturating_sub(OVERSCAN);
        // 高さが分かるまでは、大きい画面でも足りる数を組み立てる
        let height = if self.height > 0.0 {
            self.height
        } else {
            1600.0
        };
        let count = (height / ROW_HEIGHT).ceil() as usize + OVERSCAN * 2;
        let first = first.min(self.rows.len());
        first..(first + count).min(self.rows.len())
    }

    /// 選んだ行が見えるスクロールの位置（もう見えていれば `None`）
    fn reveal(&self, index: usize) -> Option<f32> {
        let top = index as f32 * ROW_HEIGHT;
        if top < self.offset {
            Some(top)
        } else if self.height > 0.0 && top + ROW_HEIGHT > self.offset + self.height {
            Some(top + ROW_HEIGHT - self.height)
        } else {
            None
        }
    }

    /// 進み具合と結果の説明
    pub fn status(&self) -> String {
        if let Some(error) = &self.error {
            return error.clone();
        }
        let found = format!("{} ファイル・{} 行", self.hits.len(), self.lines());
        if self.root.is_none() {
            return "検索するフォルダーを選択してください".to_owned();
        }
        if self.query.text.is_empty() {
            return "検索する文字を入力してください".to_owned();
        }
        if self.running() {
            return if self.total == 0 {
                "検索しています…".to_owned()
            } else {
                format!(
                    "検索しています… {} / {}（{found}）",
                    self.scanned, self.total
                )
            };
        }
        let Some(summary) = &self.summary else {
            return "検索を中止しました".to_owned();
        };
        if summary.truncated {
            return format!("{found}。{MAX_LINES} 行を超えたため、途中で停止しました");
        }
        if self.hits.is_empty() {
            return format!("見つかりませんでした（{} ファイルを検索）", summary.files);
        }
        format!("{found}（{} ファイルを検索）", summary.files)
    }

    /// 探さなかったものの説明（無ければ `None`）
    pub fn skipped(&self) -> Option<String> {
        let skipped = self.summary.as_ref()?.skipped;
        if skipped.total() == 0 {
            return None;
        }
        let parts: Vec<String> = [
            (skipped.large, "10 MB を超えるファイル"),
            (skipped.cloud, "クラウドにだけあるファイル"),
            (skipped.unreadable, "読み込めないファイル"),
            (skipped.folders, "読み込めないフォルダー"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, label)| format!("{label} {count}"))
        .collect();
        Some(format!("検索しなかったもの: {}", parts.join("・")))
    }
}

/// 最近使ったフォルダーを置く場所
fn recent_file() -> Option<PathBuf> {
    // 単体試験では、利用者の設定フォルダーに触らない
    if cfg!(test) {
        return None;
    }
    Some(
        crate::io::settings::settings_path()?
            .parent()?
            .join("search-folders.txt"),
    )
}

/// 一致した範囲に色を付けた字
fn marked<'a>(
    line: &str,
    marks: &[(usize, usize)],
    size: f32,
    font: Option<iced::Font>,
    color: iced::Color,
) -> Element<'a, Message> {
    // 行頭の空白は出さない（一致がその中から始まるときは残す）
    let blank = line.len() - line.trim_start().len();
    let start = marks.first().map_or(blank, |mark| mark.0.min(blank));
    // タブは 1 字の空白にする（長さが変わらないので、印の位置もそのまま使える）
    let line = line.replace('\t', " ");
    let mut spans: Vec<iced::widget::text::Span<'a, ()>> = Vec::new();
    let mut at = start;
    for &(from, to) in marks {
        if from > at {
            spans.push(iced::widget::span(line[at..from].to_owned()));
        }
        spans.push(iced::widget::span(line[from..to].to_owned()).background(color));
        at = to;
    }
    spans.push(iced::widget::span(line[at..].to_owned()));
    let line = iced::widget::rich_text(spans)
        .size(size)
        .wrapping(iced::widget::text::Wrapping::None);
    // **決めなければアプリの既定のフォントにする。** `Font::DEFAULT` を渡すと、数字が絵文字のフォントで出る
    match font {
        Some(font) => line.font(font),
        None => line,
    }
    .into()
}

fn faint(theme: &iced::Theme) -> text::Style {
    text::Style {
        color: Some(iced::Color {
            a: 0.65,
            ..theme.palette().text
        }),
    }
}

impl App {
    /// 「フォルダー内を検索」。フォルダーは開いている文書の場所、文字は選んでいるものを初めの値にする
    pub(super) fn open_folder_search(&mut self) -> Task<Message> {
        if self.search.open {
            let _ = self.handle(Message::CloseSearch);
        }
        self.open_menu = None;
        if self.picking || !self.nothing_on_top() {
            return Task::none();
        }
        let recent = recent_file().map_or_else(Vec::new, |path| folder::recent(&path));
        let root = self
            .meta
            .path
            .as_deref()
            .filter(|_| self.meta.url.is_none())
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| recent.first().cloned());
        let mut query = self.folder_search_last.clone();
        if let Some(range) = self.selected().filter(|range| range.len() <= SEED_MAX) {
            let seed = self.document.text().byte_slice(range).to_string();
            if !seed.contains('\n') {
                query.text = seed;
            }
        }
        self.folder_search = Some(FolderSearch {
            root,
            query,
            recent,
            ..FolderSearch::default()
        });
        let focus = iced::advanced::widget::operate(
            iced::advanced::widget::operation::focusable::focus(input_id()),
        );
        Task::batch([focus, self.start_folder_search(Duration::ZERO)])
    }

    /// フォルダーの検索の画面へのメッセージを処理する
    pub(super) fn folder_search_message(&mut self, message: FolderSearchMessage) -> Task<Message> {
        use FolderSearchMessage as M;
        let Some(screen) = self.folder_search.as_mut() else {
            // 閉じた後に届いた答え（フォルダーの選択・開く前の問い合わせ）
            match message {
                M::Picked(_) => self.picking = false,
                M::Asked {
                    path,
                    line,
                    elsewhere: false,
                } => self.spawn_window_at(&path, line + 1),
                _ => {}
            }
            return Task::none();
        };
        match message {
            M::Input(text) => {
                screen.query.text = text;
                return self.start_folder_search(TYPING);
            }
            M::CaseSensitive(on) => {
                screen.query.case_sensitive = on;
                return self.start_folder_search(Duration::ZERO);
            }
            M::WholeWord(on) => {
                screen.query.whole_word = on;
                return self.start_folder_search(Duration::ZERO);
            }
            M::Regex(on) => {
                screen.query.regex = on;
                return self.start_folder_search(Duration::ZERO);
            }
            M::Browse => {
                if self.picking {
                    return Task::none();
                }
                let from = screen.root.clone();
                return self
                    .ask(super::picker::Picker::folder().in_directory(from))
                    .map(|path| send(M::Picked(path)));
            }
            M::Picked(path) => {
                self.picking = false;
                if let Some(path) = path {
                    return self.folder_search_message(M::Root(path));
                }
            }
            M::Root(path) => {
                screen.root = Some(path);
                return self.start_folder_search(Duration::ZERO);
            }
            M::Submit => {
                // 打ち終わりを待たずに探す。探し始めていれば、選んだ行（無ければ先頭）を開く
                if screen.waiting || (!screen.running() && screen.summary.is_none()) {
                    return self.start_folder_search(Duration::ZERO);
                }
                let index = screen.selected.unwrap_or(0);
                return self.open_search_row(index);
            }
            M::Cancel => {
                screen.job = None;
                screen.waiting = false;
                screen.generation += 1;
            }
            M::Progress(generation, progress) => {
                if screen.generation != generation {
                    return Task::none();
                }
                match progress {
                    Progress::Started => screen.waiting = false,
                    Progress::Found(event) => screen.accept(event),
                    Progress::Finished(result) => {
                        screen.job = None;
                        match result {
                            Ok(summary) => screen.summary = Some(summary),
                            Err(error) => screen.error = Some(error),
                        }
                    }
                }
            }
            M::Scrolled { offset, height } => {
                screen.offset = offset;
                screen.height = height;
            }
            M::Resized(height) => screen.height = height,
            M::Select(index) => return self.select_search_row(index),
            M::Step(by) => {
                let Some(last) = screen.rows.len().checked_sub(1) else {
                    return Task::none();
                };
                let index = match screen.selected {
                    Some(now) => now.saturating_add_signed(by).min(last),
                    None => 0,
                };
                return self.select_search_row(index);
            }
            M::Open(index) => return self.open_search_row(index),
            M::Context { path, line, lines } => {
                // 選び直していたら、前の行の答えは捨てる
                let now = screen
                    .selected
                    .and_then(|index| screen.target(screen.rows[index]));
                if now.is_some_and(|now| now == (path.clone(), line)) {
                    screen.context = Some(Context { path, line, lines });
                }
            }
            M::Asked {
                path,
                line,
                elsewhere,
            } => {
                if !elsewhere {
                    self.spawn_window_at(&path, line + 1);
                }
            }
            M::Close => {
                self.close_folder_search();
                return self.focus_editor_now();
            }
        }
        Task::none()
    }

    /// 画面を閉じる。**条件は、この窓を閉じるまで覚えておく**（自分の文書の行を開いて戻るとき、打ち直さずに済む）
    fn close_folder_search(&mut self) {
        if let Some(screen) = self.folder_search.take() {
            self.folder_search_last = screen.query.clone();
        }
    }

    /// 前の検索を止めて、`delay` の後に探し始める
    fn start_folder_search(&mut self, delay: Duration) -> Task<Message> {
        let ignore = crate::diff::folder::parse_ignore(&self.settings.aid.folder_search_ignore.0);
        let extensions = folder::parse_extensions(&self.settings.aid.folder_search_extensions.0);
        let Some(screen) = self.folder_search.as_mut() else {
            return Task::none();
        };
        screen.job = None;
        screen.waiting = false;
        screen.generation += 1;
        screen.clear();
        let Some(root) = screen.root.clone() else {
            return Task::none();
        };
        if screen.query.text.is_empty() {
            return Task::none();
        }
        let query = &screen.query;
        let matcher = match Matcher::compile(
            &query.text,
            query.regex,
            query.case_sensitive,
            query.whole_word,
        ) {
            Ok(matcher) => matcher,
            Err(error) => {
                screen.error = Some(format!("正規表現を解釈できません: {error}"));
                return Task::none();
            }
        };
        if let Some(path) = recent_file() {
            // 覚えられなくても検索はできる
            let _ = folder::remember(&path, &root);
            screen.recent = folder::recent(&path);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        screen.job = Some(Job(cancel.clone()));
        screen.waiting = true;
        let generation = screen.generation;
        let scope = Scope {
            root,
            ignore,
            extensions,
        };
        let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let _ = sender.unbounded_send(Progress::Started);
            let result = folder::run(&scope, &matcher, &cancel, &mut |event| {
                let _ = sender.unbounded_send(Progress::Found(event));
            });
            let _ = sender.unbounded_send(Progress::Finished(result));
        });
        let top = iced::widget::operation::scroll_to(
            list_id(),
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
        );
        Task::batch([
            top,
            Task::run(receiver, move |progress| {
                send(FolderSearchMessage::Progress(generation, progress))
            }),
        ])
    }

    /// 行を選び、前後の行を裏で読む
    fn select_search_row(&mut self, index: usize) -> Task<Message> {
        let Some(screen) = self.folder_search.as_mut() else {
            return Task::none();
        };
        let Some(&row) = screen.rows.get(index) else {
            return Task::none();
        };
        screen.selected = Some(index);
        let scroll = match screen.reveal(index) {
            Some(y) => {
                screen.offset = y;
                iced::widget::operation::scroll_to(
                    list_id(),
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
                )
            }
            None => Task::none(),
        };
        // ファイル名だけが一致したものは、読まない（大きいもの・クラウドにだけあるものがある）
        let has_lines = !screen.hits[row.file()].lines.is_empty();
        let Some((path, line)) = screen.target(row).filter(|_| has_lines) else {
            screen.context = None;
            return scroll;
        };
        if screen
            .context
            .as_ref()
            .is_some_and(|context| context.path == path && context.line == line)
        {
            return scroll;
        }
        let asked = path.clone();
        let read = Task::perform(
            async move { folder::context(&asked, line, AROUND) },
            move |lines| {
                send(FolderSearchMessage::Context {
                    path: path.clone(),
                    line,
                    lines,
                })
            },
        );
        Task::batch([scroll, read])
    }

    /// 行を開く。この窓の文書ならその行へ移り、ほかの窓で開いていればその窓を前に出し、無ければ新しい窓で開く
    fn open_search_row(&mut self, index: usize) -> Task<Message> {
        let Some(screen) = self.folder_search.as_mut() else {
            return Task::none();
        };
        let Some(&row) = screen.rows.get(index) else {
            return Task::none();
        };
        if let Row::More(file) = row {
            screen.expand(file);
            return self.select_search_row(index);
        }
        let Some((path, line)) = screen.target(row) else {
            return Task::none();
        };
        screen.selected = Some(index);
        if self
            .meta
            .path
            .as_deref()
            .is_some_and(|mine| crate::ipc::same_path(mine, &path))
        {
            self.close_folder_search();
            self.open_at_line(line + 1);
            return self.focus_editor_now();
        }
        let asked = path.clone();
        Task::perform(
            async move {
                crate::ipc::focus_if_open(&asked, Some(line + 1))
                    .await
                    .is_some()
            },
            move |elsewhere| {
                send(FolderSearchMessage::Asked {
                    path: path.clone(),
                    line,
                    elsewhere,
                })
            },
        )
    }

    /// 画面を出している間の打鍵（上下で選ぶ・`Enter` で開く）
    pub(super) fn folder_search_keys(&self) -> iced::Subscription<Message> {
        if self.folder_search.is_none() || self.browser.is_some() {
            return iced::Subscription::none();
        }
        iced::event::listen_with(|event, status, _window| {
            use iced::keyboard::key::Named;
            let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { ref key, .. }) = event
            else {
                return None;
            };
            let iced::keyboard::Key::Named(key) = key else {
                return None;
            };
            match key {
                Named::ArrowUp => Some(send(FolderSearchMessage::Step(-1))),
                Named::ArrowDown => Some(send(FolderSearchMessage::Step(1))),
                Named::PageUp => Some(send(FolderSearchMessage::Step(-10))),
                Named::PageDown => Some(send(FolderSearchMessage::Step(10))),
                // 欄に焦点があれば、欄が受け取る（`on_submit`）
                Named::Enter if status == iced::event::Status::Ignored => {
                    Some(send(FolderSearchMessage::Submit))
                }
                _ => None,
            }
        })
    }

    /// フォルダーの検索の画面
    pub(super) fn folder_search_view<'a>(
        &'a self,
        screen: &'a FolderSearch,
    ) -> Element<'a, Message> {
        use FolderSearchMessage as M;
        let small = |label: &'static str, message: Option<M>| {
            button(text(label).size(12))
                .padding([4, 10])
                .on_press_maybe(message.map(send))
        };
        let check = |label: &'static str, on: bool, message: fn(bool) -> M| {
            fluent::checkbox(on)
                .label(label)
                .text_size(12)
                .on_toggle(move |on| send(message(on)))
        };
        let header = row![
            text("フォルダー内を検索").size(15),
            text("保存済みの内容だけを検索します（未保存の編集は含めません）")
                .size(11)
                .style(faint)
                .width(Length::Fill),
            small("閉じる", Some(M::Close)),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        let query = row![
            fluent::text_input("検索する文字", &screen.query.text)
                .id(input_id())
                .on_input(|value| send(M::Input(value)))
                .on_submit(send(M::Submit))
                .size(13)
                .width(Length::Fill),
            check(
                "大文字と小文字を区別",
                screen.query.case_sensitive,
                M::CaseSensitive
            ),
            check("単語単位", screen.query.whole_word, M::WholeWord),
            check("正規表現", screen.query.regex, M::Regex),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        let recent: Vec<String> = screen
            .recent
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        let place = row![
            text("フォルダー").size(12),
            text(screen.root.as_ref().map_or_else(
                || "（未選択）".to_owned(),
                |root| root.display().to_string()
            ))
            .size(12)
            .width(Length::Fill),
            fluent::pick_list(recent, None::<String>, |path| send(M::Root(path.into())))
                .placeholder("最近使ったフォルダー")
                .text_size(12)
                .width(Length::Fixed(200.0)),
            small("参照", Some(M::Browse)),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        let mut status = row![text(screen.status()).size(12)]
            .spacing(12)
            .align_y(iced::Alignment::Center);
        if let Some(skipped) = screen.skipped() {
            status = status.push(text(skipped).size(12));
        }
        status = status.push(Space::new().width(Length::Fill));
        if screen.running() {
            status = status.push(small("中止", Some(M::Cancel)));
        }

        let visible = screen.visible();
        let below = (screen.rows.len() - visible.end) as f32 * ROW_HEIGHT;
        let mut list =
            column![Space::new().height(Length::Fixed(visible.start as f32 * ROW_HEIGHT))];
        for index in visible {
            list = list.push(self.search_row(screen, index));
        }
        list = list.push(Space::new().height(Length::Fixed(below)));
        let list = fluent::scrollable(list.width(Length::Fill))
            .id(list_id())
            .on_scroll(|viewport| {
                send(M::Scrolled {
                    offset: viewport.absolute_offset().y,
                    height: viewport.bounds().height,
                })
            })
            .width(Length::Fill)
            .height(Length::Fill);
        // **高さは先に知っておく。** `on_scroll` は利用者が動かすまで届かず、キーで選んだ行を見える所へ送れない
        let list = iced::widget::sensor(list)
            .on_show(|size| send(M::Resized(size.height)))
            .on_resize(|size| send(M::Resized(size.height)));

        let mut body = column![
            header,
            query,
            place,
            status,
            container(list)
                .padding(2)
                .height(Length::Fill)
                .style(container::bordered_box),
        ]
        .spacing(6)
        .padding(8);
        if let Some(context) = &screen.context {
            body = body.push(self.search_context(screen, context));
        }
        body = body.push(
            text("上下キーかクリックで選択すると、前後の行を表示します。Enter キーかダブルクリックで開きます")
                .size(11)
                .style(faint),
        );
        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// 一致した範囲の色（設定の「検索の一致の色」。無ければ配色から）
    fn search_mark_color(&self) -> iced::Color {
        self.match_colors()
            .0
            .unwrap_or(iced::Color::from_rgba(1.0, 0.75, 0.0, 0.4))
    }

    fn search_row<'a>(&'a self, screen: &'a FolderSearch, index: usize) -> Element<'a, Message> {
        let row_at = screen.rows[index];
        let hit = &screen.hits[row_at.file()];
        let color = self.search_mark_color();
        let content: Element<'a, Message> = match row_at {
            Row::File(_) => {
                let name = hit
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let place = hit
                    .path
                    .parent()
                    .map(|parent| parent.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let count = match hit.lines.len() {
                    0 => "ファイル名が一致".to_owned(),
                    count => format!("{count} 行"),
                };
                row![
                    marked(&name, &hit.name_marks, 13.0, None, color),
                    text(place).size(11).style(faint),
                    text(count).size(11).style(faint),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center)
                .into()
            }
            Row::Line(_, line) => {
                let line = &hit.lines[line];
                row![
                    text((line.line + 1).to_string())
                        .size(11)
                        .style(faint)
                        .width(Length::Fixed(56.0))
                        .align_x(iced::alignment::Horizontal::Right),
                    marked(
                        &line.text,
                        &line.marks,
                        12.0,
                        Some(self.editor_font()),
                        color
                    ),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center)
                .into()
            }
            Row::More(_) => row![
                Space::new().width(Length::Fixed(56.0)),
                text(format!("ほか {} 行を表示", hit.lines.len() - SHOWN_LINES)).size(11),
            ]
            .spacing(10)
            .into(),
        };
        let selected = screen.selected == Some(index);
        let content = container(content)
            .width(Length::Fill)
            .height(Length::Fixed(ROW_HEIGHT))
            .padding([0, 6])
            .align_y(iced::alignment::Vertical::Center)
            .clip(true)
            .style(move |theme: &iced::Theme| container::Style {
                background: selected.then(|| {
                    theme
                        .extended_palette()
                        .primary
                        .weak
                        .color
                        .scale_alpha(0.35)
                        .into()
                }),
                ..container::Style::default()
            });
        let area = mouse_area(content).interaction(iced::mouse::Interaction::Pointer);
        match row_at {
            // 「ほか n 行」は 1 回のクリックで開く
            Row::More(_) => area.on_press(send(FolderSearchMessage::Open(index))),
            _ => area
                .on_press(send(FolderSearchMessage::Select(index)))
                .on_double_click(send(FolderSearchMessage::Open(index))),
        }
        .into()
    }

    /// 選んだ行の前後
    fn search_context<'a>(
        &'a self,
        screen: &'a FolderSearch,
        context: &'a Context,
    ) -> Element<'a, Message> {
        let shown = screen
            .root
            .as_ref()
            .and_then(|root| context.path.strip_prefix(root).ok())
            .unwrap_or(&context.path);
        let mut body = column![text(format!(
            "{}（{} 行目）",
            shown.to_string_lossy().replace('\\', "/"),
            context.line + 1
        ))
        .size(11)
        .style(faint)]
        .spacing(1);
        match &context.lines {
            Ok((first, lines)) => {
                for (index, line) in lines.iter().enumerate() {
                    let number = first + index;
                    let here = number == context.line;
                    let content = row![
                        text((number + 1).to_string())
                            .size(11)
                            .style(faint)
                            .width(Length::Fixed(56.0))
                            .align_x(iced::alignment::Horizontal::Right),
                        text(line.replace('\t', "    "))
                            .size(12)
                            .font(self.editor_font())
                            .wrapping(iced::widget::text::Wrapping::None),
                    ]
                    .spacing(10);
                    body = body.push(container(content).width(Length::Fill).clip(true).style(
                        move |theme: &iced::Theme| container::Style {
                            background: here.then(|| {
                                theme
                                    .extended_palette()
                                    .primary
                                    .weak
                                    .color
                                    .scale_alpha(0.25)
                                    .into()
                            }),
                            ..container::Style::default()
                        },
                    ));
                }
            }
            Err(error) => {
                body = body.push(text(format!("読み込めません: {error}")).size(12));
            }
        }
        container(body)
            .width(Length::Fill)
            .padding(6)
            .style(container::bordered_box)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::super::DocumentMeta;
    use super::*;
    use crate::search::folder::{Event, LineHit, Skipped};

    fn hit(path: &str, lines: &[usize]) -> FileHit {
        FileHit {
            path: path.into(),
            name_marks: Vec::new(),
            lines: lines
                .iter()
                .map(|line| LineHit {
                    line: *line,
                    text: "あいう".to_owned(),
                    marks: vec![(0, 3)],
                })
                .collect(),
        }
    }

    fn app_with(text: &str, path: &str) -> App {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app.replace_document(
            text.to_owned(),
            DocumentMeta {
                // 区切りの字を OS に合わせる（実在しないファイルは、字のまま比べる）
                path: Some(path.split('/').collect()),
                ..DocumentMeta::untitled()
            },
        );
        app
    }

    fn found(app: &mut App, hits: Vec<FileHit>) {
        let generation = app.folder_search.as_ref().unwrap().generation;
        let mut tell = |progress| {
            let _ = app.update(send(FolderSearchMessage::Progress(generation, progress)));
        };
        tell(Progress::Started);
        tell(Progress::Found(Event {
            hits,
            scanned: 3,
            total: 3,
        }));
        tell(Progress::Finished(Ok(Summary {
            files: 3,
            ..Summary::default()
        })));
    }

    /// 3 行まで出し、残りは開くと続きが出る。選択はその場に残る
    #[test]
    fn long_files_show_three_lines_until_opened() {
        let mut app = app_with("x", "docs/me.md");
        let _ = app.update(Message::Aid(super::super::aids::Aid::Run(
            super::super::aids::AidCommand::FolderSearch,
        )));
        let _ = app.update(send(FolderSearchMessage::Input("あ".to_owned())));
        found(
            &mut app,
            vec![hit("a.md", &[1, 2, 3, 4, 9]), hit("b.md", &[7])],
        );
        let screen = app.folder_search.as_ref().unwrap();
        assert_eq!(
            screen.rows,
            [
                Row::File(0),
                Row::Line(0, 0),
                Row::Line(0, 1),
                Row::Line(0, 2),
                Row::More(0),
                Row::File(1),
                Row::Line(1, 0)
            ]
        );
        assert_eq!(
            screen.target(Row::File(1)),
            Some((PathBuf::from("docs").join("b.md"), 7))
        );
        let _ = app.update(send(FolderSearchMessage::Open(4)));
        let screen = app.folder_search.as_ref().unwrap();
        assert_eq!(screen.rows.len(), 8);
        assert_eq!(screen.rows[4], Row::Line(0, 3));
        assert_eq!(screen.selected, Some(4));
        // 端で止まる
        let _ = app.update(send(FolderSearchMessage::Step(100)));
        assert_eq!(app.folder_search.as_ref().unwrap().selected, Some(7));
    }

    /// 前の条件の答えは捨てる。条件を変えると、前の検索に止める印が付く
    #[test]
    fn old_answers_are_dropped() {
        let mut app = app_with("検索する語", "docs/me.md");
        app.editor.place_caret(0, 2);
        app.editor.anchor = Some(0);
        let _ = app.open_folder_search();
        let screen = app.folder_search.as_ref().unwrap();
        assert_eq!(screen.query.text, "検索", "選んだ文字を使う");
        assert_eq!(screen.root.as_deref(), Some(Path::new("docs")));
        let (old, cancel) = (screen.generation, screen.job.as_ref().unwrap().0.clone());
        let _ = app.update(send(FolderSearchMessage::WholeWord(true)));
        assert!(cancel.load(Ordering::Relaxed));
        let event = Event {
            hits: vec![hit("a.md", &[1])],
            scanned: 1,
            total: 1,
        };
        let _ = app.update(send(FolderSearchMessage::Progress(
            old,
            Progress::Found(event),
        )));
        assert!(app.folder_search.as_ref().unwrap().hits.is_empty());
        // 誤った正規表現は理由を出し、探さない
        let _ = app.update(send(FolderSearchMessage::Regex(true)));
        let _ = app.update(send(FolderSearchMessage::Input("(".to_owned())));
        let screen = app.folder_search.as_ref().unwrap();
        assert!(screen.error.is_some() && !screen.running());
    }

    /// この窓の文書の行は、画面を閉じてその行へ移る。条件は次に開いたときに残る
    #[test]
    fn lines_of_this_document_are_shown_here() {
        let text: String = (0..50).map(|n| format!("行 {n}\n")).collect();
        let mut app = app_with(&text, "docs/me.md");
        let _ = app.open_folder_search();
        let _ = app.update(send(FolderSearchMessage::Input("行".to_owned())));
        found(&mut app, vec![hit("me.md", &[30])]);
        let _ = app.update(send(FolderSearchMessage::Submit));
        assert!(app.folder_search.is_none());
        assert_eq!(app.editor.cursor_line, 30);
        let _ = app.open_folder_search();
        assert_eq!(app.folder_search.as_ref().unwrap().query.text, "行");
    }

    /// 本文を書き換える操作は、画面を出している間は受け付けない
    #[test]
    fn the_document_is_kept_while_searching() {
        let mut app = app_with("abc", "docs/me.md");
        let _ = app.open_folder_search();
        let _ = app.update(Message::DeleteLine);
        assert_eq!(app.document.text().to_string(), "abc");
        let _ = app.update(send(FolderSearchMessage::Close));
        assert!(app.folder_search.is_none());
    }

    /// 見えている行だけを組み立てる
    #[test]
    fn only_visible_rows_are_built() {
        let mut screen = FolderSearch {
            height: 240.0,
            ..FolderSearch::default()
        };
        screen.accept(Event {
            hits: (0..1000).map(|n| hit(&format!("{n}.md"), &[0])).collect(),
            scanned: 1000,
            total: 1000,
        });
        assert_eq!(screen.rows.len(), 2000);
        screen.offset = 1000.0 * ROW_HEIGHT;
        let visible = screen.visible();
        assert!(visible.contains(&1000) && visible.contains(&1009));
        assert!(visible.len() < 20);
        assert_eq!(screen.reveal(1005), None);
        assert_eq!(screen.reveal(0), Some(0.0));
        assert_eq!(screen.reveal(1010), Some(1001.0 * ROW_HEIGHT));
    }

    #[test]
    fn skipped_files_are_reported_by_reason() {
        let mut screen = FolderSearch::default();
        assert_eq!(screen.skipped(), None);
        screen.summary = Some(Summary {
            skipped: Skipped {
                large: 2,
                cloud: 0,
                unreadable: 1,
                folders: 0,
            },
            ..Summary::default()
        });
        assert_eq!(
            screen.skipped().unwrap(),
            "検索しなかったもの: 10 MB を超えるファイル 2・読み込めないファイル 1"
        );
    }
}
