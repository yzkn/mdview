//! 外で変わったファイルの扱い（v5.0.0）。保存する直前の競合チェック（R-01）と、差分だけを反映する再読み込み（R-03）。
//!
//! 変わったことに気付く側（周期的な確認）は `window.rs` にある。
//!
//! - **保存は、最後に読み書きしたファイルの上にだけ書く。** 外で変わっていたら書かずに、利用者に選んでもらう
//! - 「無視する」を選んでも、保存のときにはもう一度止める（無視したのは通知で、外の変更を捨ててよいとは聞いていない）
//! - 読み直しは 1 回の編集として当てる。元に戻す履歴・ブックマーク・折りたたみ・キャレットが残る

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iced::widget::{button, column, container, text};
use iced::{Element, Length, Task};

use super::aids::shift;
use super::{fluent, look, notice, App};
use crate::diff::{merge, Side};
use crate::document::history::{Edit, Transaction};
use crate::io::{Encoding, FileFormat, FileStamp, LoadedFile};
use crate::render::{Message, SaveAs};

/// 差分の計算にかける時間の上限（R-03）
const DIFF_LIMIT: Duration = Duration::from_secs(1);
/// 外で変わった行の印を出す時間（R-03）
const MARK_TIME: Duration = Duration::from_secs(3);

/// 書き終わるのを待つ間隔・続けて同じなら終わったとみなす回数・待つ上限（R-02）
const SETTLE_STEP: Duration = Duration::from_millis(100);
const SETTLE_COUNT: u32 = 2;
const SETTLE_LIMIT: Duration = Duration::from_secs(2);

/// 通知の帯に出す、設定をオンにするボタン（R-02）
pub(super) const RELOAD_ALWAYS: &str = "今後は自動で再読み込みする";

/// MCP に返す、保存を断る理由
pub(super) const CONFLICT_REFUSED: &str =
    "ファイルが他のアプリで変更されているため、保存していません。ウィンドウで、上書きするか再読み込みするかを選んでください";

/// 保存しようとした先が、外で変わっていた
#[derive(Debug)]
pub struct Changed {
    pub stamp: FileStamp,
    /// いまのファイルの中身。読めなければ `None`
    pub file: Option<Box<LoadedFile>>,
}

/// どこの保存を止めたか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// 編集中の文書
    Document(SaveAs),
    /// 比較画面の面
    Pane(Side),
}

/// 競合して、利用者の答えを待っている
#[derive(Debug)]
pub struct SaveConflict {
    pub target: Target,
    pub path: PathBuf,
    pub changed: Changed,
    /// 保存できたら、保留していた操作（閉じるなど）を続ける
    pub resume: bool,
}

/// 競合したときの選択肢
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAnswer {
    Overwrite,
    Reload,
    /// 編集中の内容と、ファイルの変更をまとめる（v5.1.0 R-04）
    Merge,
    Compare,
    SaveAs,
    Cancel,
}

impl ConflictAnswer {
    pub fn label(self) -> &'static str {
        match self {
            Self::Overwrite => "上書き保存",
            Self::Reload => "再読み込み",
            Self::Merge => "マージ",
            Self::Compare => "比較",
            Self::SaveAs => "名前を付けて保存",
            Self::Cancel => "キャンセル",
        }
    }

    /// 試験の口での名前
    pub fn id(self) -> &'static str {
        match self {
            Self::Overwrite => "conflict.overwrite",
            Self::Reload => "conflict.reload",
            Self::Merge => "conflict.merge",
            Self::Compare => "conflict.compare",
            Self::SaveAs => "conflict.save_as",
            Self::Cancel => "conflict.cancel",
        }
    }
}

/// 読み直した中身をどう使うか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reload {
    /// 自動の読み直し。**未保存の編集があれば使わない**
    Auto,
    /// 利用者が選んだ読み直し。編集中の内容を置き換える
    Replace,
    /// 編集中の内容とマージする（v5.1.0 R-04）
    Merge,
}

/// 読み直しの結果
#[derive(Debug, Clone)]
pub struct Reloaded {
    /// 頼んだときの見張りの世代。**その後に保存した・別の文書を開いたなら捨てる**
    generation: u64,
    /// 頼んだときの本文の版
    version: u64,
    kind: Reload,
    result: Result<(Box<LoadedFile>, Vec<Edit>), String>,
}

/// 外で変わった行の印（R-03）
#[derive(Debug, Clone)]
pub struct ExternalMarks {
    pub lines: Vec<usize>,
    pub version: u64,
    at: Instant,
}

impl ExternalMarks {
    pub fn shown(&self, version: u64) -> bool {
        self.version == version && self.at.elapsed() < MARK_TIME
    }
}

/// 最後に読み書きしたとき（`stamp`・`base`）から、ファイルが外で変わったか。
///
/// **更新時刻だけが変わったものは、変わったとみなさない**（中身と形式を比べる）。
/// 消えていれば変わっていないものとする（保存すれば作り直される）
pub(super) fn changed_since(
    path: &Path,
    stamp: Option<FileStamp>,
    base: &ropey::Rope,
    format: &FileFormat,
) -> Option<Changed> {
    let known = stamp?;
    let now = FileStamp::of(path)?;
    if now == known {
        return None;
    }
    let file = crate::io::load_as(path, Some(format.encoding)).ok();
    if let Some(file) = &file {
        if !file.lossy && file.format == *format && *base == file.text.as_str() {
            return None;
        }
    }
    Some(Changed {
        stamp: now,
        file: file.map(Box::new),
    })
}

/// 読み直すときの文字コード（R-03）。利用者が指定していればそれを使い、していなければ判定し直す。
/// **英数字だけの文書は判定できないので、いまの文字コードのままにする**
fn load_again(
    path: &Path,
    current: Encoding,
    forced: Option<Encoding>,
) -> Result<LoadedFile, String> {
    let file = crate::io::load_limited(path, forced).map_err(|error| error.to_string())?;
    if forced.is_none()
        && file.format.encoding != current
        && !file.format.has_bom
        && file.text.is_ascii()
    {
        return crate::io::load_limited(path, Some(current)).map_err(|error| error.to_string());
    }
    Ok(file)
}

/// 書き終わるのを待つ（R-02）。**いったん空にして書き直すプログラムの、途中の内容を読まない**。
/// 変わり続けていても 2 秒で打ち切る。空のままのときも、書き始めるのを待つ
fn wait_until_settled(path: &Path) {
    let started = Instant::now();
    let mut last = FileStamp::of(path);
    let mut same = 0;
    while started.elapsed() < SETTLE_LIMIT {
        std::thread::sleep(SETTLE_STEP);
        let now = FileStamp::of(path);
        same = if now == last { same + 1 } else { 0 };
        last = now;
        if same >= SETTLE_COUNT && now.is_some_and(|stamp| stamp.len > 0) {
            return;
        }
    }
}

/// 消えた位置は、消えた所の頭へ寄せる
fn moved(at: usize, edits: &[Edit]) -> usize {
    edits
        .iter()
        .fold(at, |at, edit| shift::byte(at, edit).unwrap_or(edit.at))
}

/// 行の頭の位置。前に行が増えたら、行の中身と一緒に動く
fn moved_line(at: usize, edits: &[Edit]) -> usize {
    edits
        .iter()
        .fold(at, |at, edit| shift::line_mark(at, edit).unwrap_or(edit.at))
}

impl App {
    // --- 保存する直前の競合チェック（R-01） ---

    /// 編集中の文書の保存先が、最後に読み書きした後で外で変わったか。**ほかの場所への保存では見ない**
    pub(super) fn document_conflict(&self, path: &Path) -> Option<Changed> {
        if self.meta.path.as_deref() != Some(path) {
            return None;
        }
        changed_since(
            path,
            self.watch.synced,
            self.saved_text()?,
            &self.meta.format,
        )
    }

    /// 保存の前に調べ、変わっていたら選択肢を出す。**`true` なら保存しない**
    pub(super) fn stop_for_conflict(&mut self, path: &Path, how: SaveAs) -> bool {
        let Some(changed) = self.document_conflict(path) else {
            return false;
        };
        self.save_conflict = Some(SaveConflict {
            target: Target::Document(how),
            path: path.to_path_buf(),
            changed,
            resume: false,
        });
        true
    }

    /// 利用者が見ていない保存（自動保存・閉じるときの整形・MCP）の前に調べる。**`true` なら保存せず、通知を出す**
    pub(super) fn hold_for_conflict(&mut self, path: &Path) -> bool {
        if self.document_conflict(path).is_none() {
            return false;
        }
        self.watch.changed = true;
        true
    }

    pub(super) fn answer_conflict(&mut self, answer: ConflictAnswer) -> Task<Message> {
        let Some(conflict) = self.save_conflict.take() else {
            return Task::none();
        };
        if let Target::Pane(side) = conflict.target {
            return self.answer_pane_conflict(side, answer, conflict);
        }
        let Target::Document(how) = conflict.target else {
            return Task::none();
        };
        if answer != ConflictAnswer::Overwrite && answer != ConflictAnswer::SaveAs {
            // 保存しないので、保留していた操作（閉じるなど）もやめる
            self.pending = None;
        }
        if matches!(
            answer,
            ConflictAnswer::Reload | ConflictAnswer::Merge | ConflictAnswer::Compare
        ) && self.diff_screen.is_some()
        {
            // 「保存してある元と比べる」から保存していた。左の面はもう古いので閉じる
            self.close_diff();
        }
        match answer {
            ConflictAnswer::Cancel => Task::none(),
            ConflictAnswer::Reload => self.reload_external(false),
            ConflictAnswer::Merge => {
                if let Some(file) = conflict.changed.file {
                    self.merge_outside(*file);
                }
                Task::none()
            }
            ConflictAnswer::Compare => {
                self.update(Message::Diff(super::diff::DiffMessage::OpenSaved))
            }
            ConflictAnswer::SaveAs => {
                self.resume_after_save = conflict.resume;
                self.save_now(true, how)
            }
            ConflictAnswer::Overwrite => {
                self.keep_overwritten(&conflict);
                // **いま見せた中身の上にだけ書く。** 答えるまでの間にまた変わっていれば、もう一度止まる。
                // 文字コードや改行コードは、編集中の文書のものを使う
                self.watch.synced = Some(conflict.changed.stamp);
                let task = self.save_now(false, how);
                if conflict.resume {
                    self.resume_saved(task)
                } else {
                    task
                }
            }
        }
    }

    /// 保存を試みた後で、保留していた操作（閉じるなど）を続ける。**保存できていなければ続けない**
    pub(super) fn resume_saved(&mut self, task: Task<Message>) -> Task<Message> {
        // 競合して止めた。答えを聞いてから続ける（保留は持ったまま）
        if let Some(conflict) = self.save_conflict.as_mut() {
            conflict.resume = true;
            return task;
        }
        // 権限を上げて書いている最中なら、書けてから続ける（v3 R-14）
        if self.elevating.is_some() {
            self.elevating = Some(true);
            return task;
        }
        if self.meta.dirty {
            // 書けなかった
            self.pending = None;
            return task;
        }
        Task::batch([task, self.finish_pending()])
    }

    /// 比較画面の面の保存を止めたとき
    fn answer_pane_conflict(
        &mut self,
        side: Side,
        answer: ConflictAnswer,
        conflict: SaveConflict,
    ) -> Task<Message> {
        match answer {
            ConflictAnswer::Overwrite => {
                self.keep_overwritten(&conflict);
                self.accept_pane_stamp(side, conflict.changed.stamp);
                self.save_pane(side)
            }
            ConflictAnswer::Reload => match conflict.changed.file {
                Some(file) => self.reload_pane(side, *file),
                None => {
                    self.notice = Some(notice::Notice::plain(format!(
                        "読み込めません: {}",
                        conflict.path.display()
                    )));
                    Task::none()
                }
            },
            _ => Task::none(),
        }
    }

    /// 上書きで消える中身を、ローカル履歴に残す
    fn keep_overwritten(&mut self, conflict: &SaveConflict) {
        if let Some(file) = &conflict.changed.file {
            self.record_history(&conflict.path, &file.text);
        }
    }

    /// 上書きする前の中身がローカル履歴に残るか（確認の画面に書く）
    pub(super) fn keeps_overwritten(&self, conflict: &SaveConflict) -> bool {
        let max = self.settings.aid.local_history_max_kb as usize * 1024;
        self.settings.aid.local_history
            && conflict
                .changed
                .file
                .as_ref()
                .is_some_and(|file| file.text.len() <= max)
    }

    /// 選べる答え。比較画面では、比較と別名の保存は出さない
    pub(super) fn conflict_answers(conflict: &SaveConflict) -> &'static [ConflictAnswer] {
        use ConflictAnswer::{Cancel, Compare, Merge, Overwrite, Reload, SaveAs};
        match conflict.target {
            Target::Document(_) => &[Overwrite, Reload, Merge, Compare, SaveAs, Cancel],
            Target::Pane(_) => &[Overwrite, Reload, Cancel],
        }
    }

    /// マージを選べない理由（v5.1.0 R-04）。選べるなら `None`
    pub(super) fn merge_unavailable(&self, conflict: &SaveConflict) -> Option<&'static str> {
        if !matches!(conflict.target, Target::Document(_)) {
            return None;
        }
        match &conflict.changed.file {
            None => Some("マージできません（ファイルを読み込めませんでした）。"),
            Some(file) if file.lossy => {
                Some("マージできません（この文字コードでは読み込めない部分があります）。")
            }
            Some(_) if self.saved_text().is_none() => {
                Some("マージできません（最後に読み書きした内容を保持していません）。")
            }
            Some(_) => None,
        }
    }

    pub(super) fn conflict_view<'a>(&'a self, conflict: &'a SaveConflict) -> Element<'a, Message> {
        let name = conflict
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let when = conflict.changed.stamp.modified.map_or_else(
            || "最後に読み書きした後".to_owned(),
            |at| {
                chrono::DateTime::<chrono::Local>::from(at)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
            },
        );
        let kept = if self.keeps_overwritten(conflict) {
            "上書きする場合、いまのファイルの内容はローカル履歴に残します。"
        } else {
            "上書きする場合、いまのファイルの内容はローカル履歴に残りません（履歴がオフか、大きさの上限を超えています）。"
        };
        let unavailable = self.merge_unavailable(conflict);
        let buttons = Self::conflict_answers(conflict)
            .iter()
            .map(|answer| {
                button(text(answer.label()).size(13))
                    .padding(look::current().button_padding())
                    .style(fluent::standard)
                    .on_press_maybe(
                        (*answer != ConflictAnswer::Merge || unavailable.is_none())
                            .then_some(Message::SaveConflict(*answer)),
                    )
                    .into()
            })
            .collect();
        container(
            container(
                column![
                    text("ファイルが他のアプリで変更されています").size(15),
                    text(format!(
                        "{name} は、他のアプリで変更されました（更新日時: {when}）。まだ保存していません。"
                    ))
                    .size(13),
                    text(kept).size(12),
                    text(unavailable.unwrap_or(
                        "マージする場合、両方の変更を編集中の本文にまとめます。保存はまだしません。"
                    ))
                    .size(12),
                    fluent::dialog_buttons(buttons),
                ]
                .spacing(12),
            )
            .padding(24)
            .width(Length::Fixed(700.0))
            .style(fluent::card),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    }

    // --- 差分だけを反映する再読み込み（R-03） ---

    /// ファイルを読み直す。`auto` でなければ、編集中の内容を捨てる（元に戻せる）
    pub(super) fn reload_external(&mut self, auto: bool) -> Task<Message> {
        let kind = if auto { Reload::Auto } else { Reload::Replace };
        self.reload_from(kind, false)
    }

    /// `settle` なら、書き終わるのを待ってから読む（R-02）
    pub(super) fn reload_from(&mut self, kind: Reload, settle: bool) -> Task<Message> {
        let Some(path) = self.meta.path.clone() else {
            return Task::none();
        };
        self.watch.changed = false;
        self.watch.loading = true;
        let (generation, version) = (self.watch.generation, self.document.version());
        let (current, forced) = (self.meta.format.encoding, self.forced_encoding);
        // **ロープの複製は安い**（木を共有する）。待つのも比べるのも別スレッドで行う
        let now = self.document.text().clone();
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            if settle {
                wait_until_settled(&path);
            }
            let result = load_again(&path, current, forced).map(|file| {
                let edits = crate::diff::reload_edits(&now.to_string(), &file.text, DIFF_LIMIT);
                (Box::new(file), edits)
            });
            let _ = sender.send(result);
        });
        Task::perform(
            async move {
                Box::new(Reloaded {
                    generation,
                    version,
                    kind,
                    result: receiver
                        .await
                        .unwrap_or_else(|_| Err("再読み込みできませんでした".to_owned())),
                })
            },
            Message::Reloaded,
        )
    }

    /// 「今後は自動で再読み込みする」（R-02）。設定をオンにして、いまの変更も読み直す
    pub(super) fn reload_always(&mut self) -> Task<Message> {
        self.settings.reload_unmodified = true;
        self.touch_settings_now();
        self.reload_external(false)
    }

    /// いまは読み直しで本文を動かさないか（R-02）
    pub(super) fn holds_reload(&self) -> bool {
        self.diff_screen.is_some()
            || self.merge_screen.is_some()
            || self.save_conflict.is_some()
            || self.editor.is_composing()
    }

    pub(super) fn finish_reload(&mut self, reloaded: Reloaded) {
        if reloaded.generation != self.watch.generation {
            return;
        }
        self.watch.loading = false;
        let auto = reloaded.kind == Reload::Auto;
        // 待っている間に比較の画面を開いた・変換を始めた・保存で止まった。**本文を動かさず、後で確認し直す**
        if self.holds_reload() {
            self.watch.changed = !auto;
            return;
        }
        let (file, mut edits) = match reloaded.result {
            Ok(loaded) => loaded,
            // **自動なら黙って次の確認でやり直す**（書いている途中で開けないことがある）
            Err(_) if auto => return,
            Err(reason) => {
                self.watch.changed = true;
                self.notice = Some(notice::Notice::plain(reason));
                return;
            }
        };
        if reloaded.kind == Reload::Merge {
            self.merge_outside(*file);
            return;
        }
        if reloaded.version != self.document.version() {
            // **読んでいる間に打った。** 自動なら捨てずに、次の確認で通知に回す
            if auto {
                return;
            }
            edits = crate::diff::reload_edits(
                &self.document.text().to_string(),
                &file.text,
                DIFF_LIMIT,
            );
        }
        // 更新時刻だけが変わったのなら、読み直したとは知らせない
        let same = edits.is_empty() && file.format == self.meta.format;
        let at = if auto && same {
            self.reloaded_at
        } else {
            Some(chrono::Local::now())
        };
        // 先頭だけを開く大きさなら、差分にせず差し替える（書き換えられない文書なので履歴も無い）
        if file.truncated.is_some() || self.meta.truncated.is_some() {
            self.reloading = true;
            self.forced_next = self.forced_encoding;
            self.finish_load(Ok(file));
            self.reloaded_at = at;
            if auto {
                self.notice = None;
            }
            return;
        }
        self.apply_reload(*file, edits);
        self.reloaded_at = at;
        if !auto {
            self.notice = Some(notice::Notice::plain(
                "再読み込みしました（元に戻すと、再読み込み前の内容に戻ります）".to_owned(),
            ));
        }
    }

    /// 外の変更を 1 回の編集として当てる。履歴・キャレット・表示位置を保つ。**当てられなければ `false`**
    pub(super) fn apply_outside(&mut self, edits: Vec<Edit>) -> bool {
        if !edits.is_empty() {
            let caret = self.caret_byte();
            let anchor = self.editor.anchor.map(|at| moved(at, &edits));
            let after = moved(caret, &edits);
            let extra: Vec<(usize, Option<usize>)> = self
                .editor
                .extra
                .iter()
                .map(|caret| {
                    let at = self.document.byte_at(caret.line, caret.column);
                    (
                        moved(at, &edits),
                        caret.anchor.map(|anchor| moved(anchor, &edits)),
                    )
                })
                .collect();
            let top = moved_line(self.document.byte_at(self.editor.top_line, 0), &edits);
            let segment = (self.editor.top_segment.0 == self.editor.top_line)
                .then_some(self.editor.top_segment.1);
            let carry = self.editor.scroll_carry;
            let scroll_x = self.editor.scroll_x;
            let preview = self
                .document
                .blocks()
                .get(self.preview.anchor.block_id)
                .map(|block| moved_line(block.bytes.start, &edits));

            // **読み取り専用のウィンドウでも反映する**（利用者の編集ではない）
            let read_only = std::mem::take(&mut self.read_only);
            let follow = self.follow;
            let applied = self.apply_edits(&edits);
            self.read_only = read_only;
            self.follow = follow;
            if !applied {
                return false;
            }
            let lines = self.edited_line_numbers(&edits);
            self.history.push_apart(Transaction {
                edits,
                cursor_before: caret,
                cursor_after: after,
            });

            // 居た場所に留まる。**画面は動かさない**（`move_caret_to_byte` はキャレットまで送る）
            let (line, column) = self.document.position_at(after);
            self.editor.place_caret(line, column);
            self.editor.anchor = anchor;
            self.editor.extra = extra
                .into_iter()
                .map(|(at, anchor)| {
                    let (line, column) = self.document.position_at(at);
                    crate::render::Caret {
                        line,
                        column,
                        anchor,
                        goal_column: None,
                    }
                })
                .collect();
            self.editor.top_line = self.document.position_at(top).0;
            self.editor.top_segment = (self.editor.top_line, segment.unwrap_or(0));
            self.editor.scroll_carry = carry;
            self.editor.scroll_x = scroll_x;
            if let Some(block) = preview.and_then(|at| self.document.block_at_byte(at)) {
                self.preview.anchor.block_id = block;
            }
            self.external_marks = self
                .settings
                .aid
                .external_change_marks
                .then(|| ExternalMarks {
                    lines,
                    version: self.document.version(),
                    at: Instant::now(),
                });
        }
        true
    }

    /// 読み直した中身を 1 回の編集として当て、保存済みにする
    fn apply_reload(&mut self, file: LoadedFile, edits: Vec<Edit>) {
        if !self.apply_outside(edits) {
            return;
        }
        self.meta.format = file.format;
        self.meta.dirty = false;
        self.autosave_touched = None;
        // 保存済みなので、異常終了に備えた控えは要らない
        self.remember_draft();
        self.saved_aids();
        self.sync_watch(file.stamp);
        self.refresh_saved_bytes();
        self.sync_remote_images();
        if file.lossy {
            self.notice = Some(notice::Notice::plain(format!(
                "{} として読み込めない部分がありました。文字コードを指定して開き直してください",
                self.meta.format.encoding.label()
            )));
        }
    }

    // --- 未保存の編集と外の変更のマージ（v5.1.0 R-04） ---

    /// 最後に読み書きした内容を共通の元、編集中の内容を左、ファイルの内容を右としてまとめる。
    /// 衝突があればマージの画面を開く
    pub(super) fn merge_outside(&mut self, file: LoadedFile) {
        if self.refuse_edit() {
            return;
        }
        let base = self.saved_text().map(ToString::to_string);
        let (Some(base), false, None) = (base, file.lossy, file.truncated) else {
            self.watch.changed = true;
            self.notice = Some(notice::Notice::plain(
                "マージできません。最後に読み書きした内容か、ファイルの内容を使えません".to_owned(),
            ));
            return;
        };
        let now = self.document.text().to_string();
        let merged = merge::merge(&base, &now, &file.text, false);
        if merged.conflicts() > 0 {
            self.open_document_merge(base, now, file);
            return;
        }
        let taken = merged
            .regions
            .iter()
            .filter(|region| region.kind == merge::RegionKind::Right)
            .count();
        self.take_merged(&merged.text, &file);
        self.notice = Some(notice::Notice::plain(if taken == 0 {
            "他のアプリでの変更は、編集中の内容にすべて含まれていました".to_owned()
        } else {
            format!("他のアプリでの変更を {taken} か所取り込みました（まだ保存していません。元に戻せます）")
        }));
    }

    /// マージの結果を本文に反映する。**保存はしない**。マージに使ったファイルの中身を、次の競合チェックの基準にする
    pub(super) fn take_merged(&mut self, text: &str, file: &LoadedFile) {
        let edits = crate::diff::reload_edits(&self.document.text().to_string(), text, DIFF_LIMIT);
        if !self.apply_outside(edits) {
            return;
        }
        self.meta.format = file.format.clone();
        self.meta.dirty = true;
        self.remember_draft();
        self.set_saved_text(file.text.as_str().into());
        self.sync_watch(file.stamp);
    }

    /// 当てた編集で変わった行（当てた後の行番号。前から順）
    fn edited_line_numbers(&self, edits: &[Edit]) -> Vec<usize> {
        let rope = self.document.text();
        let mut lines = Vec::new();
        let mut grown: isize = 0;
        // 編集は後ろから並んでいる。前から見て、増えた分をずらす
        for edit in edits.iter().rev() {
            let start = (edit.at as isize + grown) as usize;
            let body = edit.inserted.strip_suffix('\n').unwrap_or(&edit.inserted);
            let first = rope.byte_to_line(start.min(rope.len_bytes()));
            let last = rope.byte_to_line((start + body.len()).min(rope.len_bytes()));
            lines.extend(first..=last);
            grown += edit.inserted.len() as isize - edit.removed.len() as isize;
        }
        lines.dedup();
        lines
    }

    /// ステータスバーに出す、最後に読み直した時刻
    pub(super) fn reload_status(&self) -> Option<String> {
        self.reloaded_at
            .map(|at| format!(" ・ {} に再読み込み", at.format("%H:%M:%S")))
    }
}

#[cfg(test)]
mod tests {
    use super::super::file::{Answer, Pending};
    use super::*;
    use crate::diff::Side;
    use crate::render::FileCommand;

    /// ファイルを書いて開いた窓。**試験ごとに別のフォルダーを使う**
    fn opened(name: &str, text: &str) -> (App, PathBuf) {
        let folder =
            std::env::temp_dir().join(format!("mdview-external-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("作れる");
        let path = folder.join("doc.md");
        std::fs::write(&path, text).expect("書ける");
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        load(&mut app, &path, None);
        (app, path)
    }

    fn load(app: &mut App, path: &Path, forced: Option<Encoding>) {
        app.forced_next = forced;
        let file = crate::io::load_limited(path, forced).expect("読める");
        app.finish_load(Ok(Box::new(file)));
    }

    /// ほかのアプリが書いたことにする。**更新時刻を必ず進める**（刻みの粗さに左右されない）
    fn outside(path: &Path, bytes: impl AsRef<[u8]>) {
        let before = FileStamp::of(path).and_then(|stamp| stamp.modified);
        std::fs::write(path, bytes).expect("書ける");
        let next = before.unwrap_or_else(std::time::SystemTime::now) + Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(next))
            .expect("時刻を変えられる");
    }

    fn text(app: &App) -> String {
        app.document.text().to_string()
    }

    fn on_disk(path: &Path) -> String {
        std::fs::read_to_string(path).expect("読める")
    }

    fn type_at(app: &mut App, line: usize, typed: &str) {
        app.editor.place_caret(line, 0);
        let _ = app.update(Message::Editor(crate::render::Action::Insert(
            typed.to_owned(),
        )));
    }

    fn save(app: &mut App) {
        let _ = app.update(Message::File(FileCommand::Save));
    }

    fn answer(app: &mut App, answer: ConflictAnswer) {
        let _ = app.update(Message::SaveConflict(answer));
    }

    /// 別スレッドで行う分をその場で行う
    fn reload(app: &mut App, auto: bool) {
        let reloaded = read(app, auto);
        let _ = app.update(Message::Reloaded(Box::new(reloaded)));
    }

    fn read(app: &App, auto: bool) -> Reloaded {
        let kind = if auto { Reload::Auto } else { Reload::Replace };
        let path = app.meta.path.clone().expect("開いている");
        let result = load_again(&path, app.meta.format.encoding, app.forced_encoding).map(|file| {
            let edits = crate::diff::reload_edits(&text(app), &file.text, DIFF_LIMIT);
            (Box::new(file), edits)
        });
        Reloaded {
            generation: app.watch.generation,
            version: app.document.version(),
            kind,
            result,
        }
    }

    // --- R-01 ---

    #[test]
    fn saving_over_an_outside_change_asks_first() {
        let (mut app, path) = opened("ask", "一\n");
        type_at(&mut app, 0, "編集");
        outside(&path, "外\n");
        save(&mut app);
        assert!(app.save_conflict.is_some());
        assert_eq!(on_disk(&path), "外\n", "聞く前に上書きした");
        assert!(app.meta.dirty);
        // 答えるまで、本文も保存も受け付けない
        type_at(&mut app, 0, "x");
        save(&mut app);
        assert_eq!(text(&app), "編集一\n");
        assert_eq!(on_disk(&path), "外\n");
        answer(&mut app, ConflictAnswer::Cancel);
        assert!(app.save_conflict.is_none() && app.meta.dirty);
        assert_eq!(on_disk(&path), "外\n");
        // もう一度保存しても止まる
        save(&mut app);
        assert!(app.save_conflict.is_some());
        answer(&mut app, ConflictAnswer::Overwrite);
        assert_eq!(on_disk(&path), "編集一\n");
        assert!(!app.meta.dirty && app.save_conflict.is_none());
        // 上書きした後は、ふだんどおり保存できる
        type_at(&mut app, 0, "再");
        save(&mut app);
        assert_eq!(on_disk(&path), "再編集一\n");
    }

    #[test]
    fn a_change_of_the_time_only_does_not_stop_saving() {
        let (mut app, path) = opened("touch", "一\n");
        type_at(&mut app, 0, "編集");
        outside(&path, "一\n");
        save(&mut app);
        assert!(app.save_conflict.is_none());
        assert_eq!(on_disk(&path), "編集一\n");
    }

    #[test]
    fn a_change_of_the_line_ending_only_stops_saving() {
        let (mut app, path) = opened("eol", "一\n二\n");
        type_at(&mut app, 0, "編集");
        outside(&path, "一\r\n二\r\n");
        save(&mut app);
        assert!(app.save_conflict.is_some());
    }

    #[test]
    fn a_deleted_file_is_written_again() {
        let (mut app, path) = opened("deleted", "一\n");
        type_at(&mut app, 0, "編集");
        std::fs::remove_file(&path).expect("消せる");
        save(&mut app);
        assert!(app.save_conflict.is_none());
        assert_eq!(on_disk(&path), "編集一\n");
    }

    /// 無視したのは通知で、上書きしてよいとは聞いていない。設定がオフでも止める
    #[test]
    fn ignoring_the_notice_does_not_allow_overwriting() {
        let (mut app, path) = opened("ignore", "一\n");
        app.settings.watch_external = false;
        type_at(&mut app, 0, "編集");
        outside(&path, "外\n");
        let _ = app.update(Message::IgnoreExternal);
        save(&mut app);
        assert!(app.save_conflict.is_some());
        assert_eq!(on_disk(&path), "外\n");
    }

    /// 答えるまでの間にまた変わったら、もう一度聞く
    #[test]
    fn overwriting_covers_only_what_was_shown() {
        let (mut app, path) = opened("again", "一\n");
        type_at(&mut app, 0, "編集");
        outside(&path, "外\n");
        save(&mut app);
        outside(&path, "外 2\n");
        answer(&mut app, ConflictAnswer::Overwrite);
        assert!(app.save_conflict.is_some());
        assert_eq!(on_disk(&path), "外 2\n");
    }

    #[test]
    fn overwriting_keeps_the_encoding_and_leaves_a_version() {
        let (mut app, path) = opened("version", "\u{feff}一\n");
        let root = path.parent().expect("ある").join("data");
        app.aids.data_root = Some(root.clone());
        type_at(&mut app, 0, "編集");
        outside(&path, "外\r\n");
        save(&mut app);
        assert!(app.keeps_overwritten(app.save_conflict.as_ref().expect("止まる")));
        answer(&mut app, ConflictAnswer::Overwrite);
        assert_eq!(on_disk(&path), "\u{feff}編集一\n", "外の形式で書いた");
        let versions = crate::io::history::versions(&root, &path);
        assert_eq!(versions.len(), 2, "上書きした中身が残っていない");
    }

    /// 自動保存は書かずに知らせる
    #[test]
    fn autosave_holds_back() {
        let (mut app, path) = opened("autosave", "一\n");
        app.settings.autosave = true;
        app.settings.autosave_seconds = 0;
        type_at(&mut app, 0, "編集");
        outside(&path, "外\n");
        let _ = app.flush_autosave();
        assert!(app.watch.changed && app.meta.dirty && app.save_conflict.is_none());
        assert_eq!(on_disk(&path), "外\n");
        // 無視しても、次の自動保存でまた止まる
        app.ignore_external();
        type_at(&mut app, 0, "x");
        let _ = app.flush_autosave();
        assert!(app.watch.changed);
        assert_eq!(on_disk(&path), "外\n");
    }

    #[test]
    fn mcp_cannot_overwrite() {
        let (mut app, path) = opened("mcp", "一\n");
        type_at(&mut app, 0, "編集");
        outside(&path, "外\n");
        for (command, request) in [
            ("save", serde_json::json!({})),
            ("save_as", serde_json::json!({ "path": path })),
        ] {
            let (reply, _) = app.ipc_command(command, &request);
            assert_eq!(reply["ok"], false, "{command}: {reply}");
            assert_eq!(on_disk(&path), "外\n");
        }
        assert!(app.save_conflict.is_none(), "ウィンドウに画面を出した");
        assert!(app.watch.changed);
    }

    /// 「保存して続ける」は、保存できるまで進まない
    #[test]
    fn a_pending_operation_waits_for_the_answer() {
        for (choice, goes_on) in [
            (ConflictAnswer::Overwrite, true),
            (ConflictAnswer::Cancel, false),
            (ConflictAnswer::Reload, false),
        ] {
            let (mut app, path) = opened("pending", "一\n");
            type_at(&mut app, 0, "編集");
            outside(&path, "外\n");
            assert!(!app.begin(Pending::New));
            let _ = app.update(Message::Answer(Answer::Save));
            assert!(app.save_conflict.is_some());
            assert_eq!(app.meta.path.as_deref(), Some(path.as_path()));
            answer(&mut app, choice);
            assert_eq!(app.meta.path.is_none(), goes_on, "{choice:?}");
            assert!(app.pending.is_none(), "{choice:?}");
        }
    }

    /// 止めている間に閉じる操作を始めたら、競合の画面は下げる（確認の画面が隠れない）
    #[test]
    fn another_operation_drops_the_question() {
        let (mut app, path) = opened("close", "一\n");
        type_at(&mut app, 0, "編集");
        outside(&path, "外\n");
        save(&mut app);
        assert!(!app.begin(Pending::Exit));
        assert!(app.save_conflict.is_none() && app.confirming);
    }

    #[test]
    fn a_pane_of_the_comparison_asks_too() {
        let (mut app, path) = opened("pane", "一\n");
        let other = path.with_file_name("other.md");
        std::fs::write(&other, "二\n").expect("書ける");
        let read = |path: &Path| Box::new(crate::io::load_as(path, None).expect("読める"));
        let _ = app.update(Message::Diff(super::super::diff::DiffMessage::LoadedFiles(
            Ok((read(&path), read(&other))),
        )));
        outside(&other, "外\n");
        let _ = app.save_pane(Side::Right);
        assert!(app.save_conflict.is_some());
        assert_eq!(on_disk(&other), "外\n");
        answer(&mut app, ConflictAnswer::Overwrite);
        assert_eq!(on_disk(&other), "二\n");
        // 自分で書いた後は止まらない
        let _ = app.save_pane(Side::Right);
        assert!(app.save_conflict.is_none());
        // 再読み込みなら、面の中身が変わる
        outside(&other, "三\n");
        let _ = app.save_pane(Side::Right);
        answer(&mut app, ConflictAnswer::Reload);
        let pane = app
            .diff_screen
            .as_ref()
            .expect("開いている")
            .pane(Side::Right);
        let doc = pane.doc.as_ref().expect("持つ");
        assert_eq!(doc.document.text().to_string(), "三\n");
        assert_eq!(on_disk(&other), "三\n");
    }

    // --- R-03 ---

    #[test]
    fn reloading_keeps_the_history_and_can_be_undone() {
        let (mut app, path) = opened("undo", "一\n二\n三\n");
        type_at(&mut app, 1, "編集");
        outside(&path, "零\n一\n二\n三の三\n");
        reload(&mut app, false);
        assert_eq!(text(&app), "零\n一\n二\n三の三\n");
        assert!(!app.meta.dirty);
        let _ = app.update(Message::Undo);
        assert_eq!(text(&app), "一\n編集二\n三\n", "再読み込み前に戻らない");
        assert!(app.meta.dirty);
        let _ = app.update(Message::Undo);
        assert_eq!(text(&app), "一\n二\n三\n", "その前の履歴が消えた");
        let _ = app.update(Message::Redo);
        let _ = app.update(Message::Redo);
        assert_eq!(text(&app), "零\n一\n二\n三の三\n");
    }

    #[test]
    fn reloading_keeps_the_places() {
        let body: String = (0..60).map(|n| format!("行 {n}\n\n")).collect();
        let (mut app, path) = opened("places", &format!("# 甲\n\n本文\n\n# 乙\n\n{body}"));
        app.toggle_fold_at(0);
        assert_eq!(app.folded.len(), 1);
        app.editor.place_caret(20, 2);
        app.editor.anchor = Some(app.document.byte_at(20, 0));
        app.editor.top_line = 16;
        let _ = app.update(Message::Aid(super::super::aids::Aid::Run(
            super::super::aids::AidCommand::ToggleBookmark,
        )));
        app.editor.place_caret(20, 2);
        app.editor.anchor = Some(app.document.byte_at(20, 0));
        app.editor.top_line = 16;
        let line = |app: &App, at: usize| app.document.text().line(at).to_string();
        let (at_caret, at_top) = (line(&app, 20), line(&app, 16));

        outside(
            &path,
            format!("# 甲\n\n本文\n\n# 乙\n\n足した\n\n足した\n\n{body}終わり\n"),
        );
        reload(&mut app, true);
        assert_eq!(app.editor.cursor_line, 24);
        assert_eq!(line(&app, app.editor.cursor_line), at_caret);
        assert_eq!(app.editor.cursor_column, 2);
        assert_eq!(app.editor.anchor, Some(app.document.byte_at(24, 0)));
        assert_eq!(line(&app, app.editor.top_line), at_top);
        assert_eq!(app.folded.len(), 1, "折りたたみが消えた");
        assert_eq!(app.folds.ranges().len(), 1);
        assert_eq!(app.aids.gutter.bookmarks, [24], "ブックマークがずれた");
        assert!(app.notice.is_none(), "自動なのに通知を出した");
        assert!(app.reload_status().is_some());
    }

    #[test]
    fn changed_lines_are_marked_for_a_while() {
        let (mut app, path) = opened("marks", "一\n二\n三\n");
        outside(&path, "一\n二の二\n三\n四\n五\n");
        reload(&mut app, true);
        let lines =
            |app: &App| -> Vec<usize> { app.aids.gutter.changes.iter().map(|c| c.0).collect() };
        assert_eq!(lines(&app), [1, 3, 4]);
        if let Some(marks) = app.external_marks.as_mut() {
            marks.at = Instant::now().checked_sub(MARK_TIME).expect("引ける");
        }
        let _ = app.update(Message::Noop);
        assert!(lines(&app).is_empty(), "印が消えない");

        app.settings.aid.external_change_marks = false;
        outside(&path, "一\n");
        reload(&mut app, true);
        assert!(lines(&app).is_empty(), "オフなのに印を出した");
    }

    #[test]
    fn the_format_follows_the_file() {
        let (mut app, path) = opened("format", "日本語の本文です\n");
        outside(&path, "\u{feff}日本語の本文です\r\n");
        reload(&mut app, true);
        assert!(app.meta.format.has_bom);
        assert_eq!(app.meta.format.line_ending.label(), "CRLF");
        type_at(&mut app, 0, "x");
        save(&mut app);
        assert_eq!(on_disk(&path), "\u{feff}x日本語の本文です\r\n");
    }

    /// 利用者が指定した文字コードは、読み直しても使う
    #[test]
    fn a_chosen_encoding_is_kept() {
        let (mut app, path) = opened("encoding", "abc\n");
        load(&mut app, &path, Some(Encoding::ShiftJis));
        assert_eq!(app.forced_encoding, Some(Encoding::ShiftJis));
        outside(&path, "日本語の本文です\n");
        reload(&mut app, true);
        assert_eq!(app.meta.format.encoding, Encoding::ShiftJis);
        // 指定が無ければ判定し直す
        load(&mut app, &path, None);
        assert_eq!(app.forced_encoding, None);
        assert_eq!(app.meta.format.encoding, Encoding::Utf8);
    }

    #[test]
    fn a_read_only_window_is_reloaded_too() {
        let (mut app, path) = opened("readonly", "一\n");
        app.read_only = true;
        outside(&path, "二\n");
        reload(&mut app, true);
        assert_eq!(text(&app), "二\n");
        assert!(app.read_only);
    }

    /// 読んでいる間に打ったら、自動では差し替えない。古い結果も使わない
    #[test]
    fn typing_while_reading_is_not_lost() {
        let (mut app, path) = opened("typing", "一\n");
        outside(&path, "外\n");
        let late = read(&app, true);
        type_at(&mut app, 0, "打った");
        let _ = app.update(Message::Reloaded(Box::new(late)));
        assert_eq!(text(&app), "打った一\n");
        assert!(app.meta.dirty && !app.watch.loading);

        let old = read(&app, false);
        app.sync_watch(None);
        let _ = app.update(Message::Reloaded(Box::new(old)));
        assert_eq!(text(&app), "打った一\n", "見張りをやり直す前の結果を使った");
    }

    #[test]
    fn a_failed_reading_keeps_the_text_and_tries_again() {
        let (mut app, path) = opened("failed", "一\n");
        let known = app.watch.known;
        std::fs::remove_file(&path).expect("消せる");
        reload(&mut app, true);
        assert_eq!(text(&app), "一\n");
        assert!(app.notice.is_none());
        assert_eq!(
            app.watch.known, known,
            "読めていないのに、知っていることにした"
        );
        assert!(!app.watch.loading);
    }

    // --- v5.1.0 R-04 ---

    #[test]
    fn merging_takes_both_changes() {
        let (mut app, path) = opened("merge", "一\n二\n三\n四\n五\n");
        type_at(&mut app, 0, "編集");
        outside(&path, "一\n二\n三\n四\n五の五\n");
        save(&mut app);
        answer(&mut app, ConflictAnswer::Merge);
        assert_eq!(text(&app), "編集一\n二\n三\n四\n五の五\n");
        assert!(app.meta.dirty && app.merge_screen.is_none());
        assert_eq!(
            on_disk(&path),
            "一\n二\n三\n四\n五の五\n",
            "マージで保存した"
        );
        assert!(app
            .notice
            .as_ref()
            .is_some_and(|n| n.text.contains("1 か所")));
        // 1 回で戻る
        let _ = app.update(Message::Undo);
        assert_eq!(text(&app), "編集一\n二\n三\n四\n五\n");
        let _ = app.update(Message::Redo);
        // マージに使った中身が基準になるので、そのまま保存できる
        save(&mut app);
        assert!(app.save_conflict.is_none());
        assert_eq!(on_disk(&path), "編集一\n二\n三\n四\n五の五\n");
    }

    #[test]
    fn a_change_after_merging_is_a_new_conflict() {
        let (mut app, path) = opened("merge-again", "一\n二\n三\n");
        type_at(&mut app, 0, "編集");
        outside(&path, "一\n二\n三の三\n");
        save(&mut app);
        answer(&mut app, ConflictAnswer::Merge);
        outside(&path, "一\n二\n三の四\n");
        save(&mut app);
        assert!(app.save_conflict.is_some());
        answer(&mut app, ConflictAnswer::Merge);
        assert_eq!(text(&app), "編集一\n二\n三の四\n", "2 回目の基準が古い");
    }

    /// 衝突があれば画面を開く。採用するまで本文は変わらない
    #[test]
    fn conflicts_open_the_merge_screen() {
        use super::super::MergeMessage;
        use crate::diff::merge::Take;
        let start = |name: &str| {
            let (mut app, path) = opened(name, "一\n二\n三\n");
            type_at(&mut app, 1, "編集");
            outside(&path, "一\n外\n三\n");
            save(&mut app);
            answer(&mut app, ConflictAnswer::Merge);
            assert_eq!(app.merge_screen.as_ref().map(|s| s.remaining()), Some(1));
            assert_eq!(text(&app), "一\n編集二\n三\n");
            (app, path)
        };
        let send = |app: &mut App, message| {
            let _ = app.update(Message::Merge(message));
        };
        // やめたら何も変えず、通知に戻る
        let (mut app, _) = start("merge-cancel");
        send(&mut app, MergeMessage::Close);
        send(&mut app, MergeMessage::ConfirmClose(true));
        assert!(app.merge_screen.is_none() && app.meta.dirty && app.watch.changed);
        assert_eq!(text(&app), "一\n編集二\n三\n");

        let (mut app, path) = start("merge-take");
        send(&mut app, MergeMessage::Take(Take::LeftThenRight));
        send(&mut app, MergeMessage::Save);
        assert!(app.merge_screen.is_none());
        assert_eq!(text(&app), "一\n編集二\n外\n三\n");
        assert_eq!(on_disk(&path), "一\n外\n三\n");
        assert!(app.meta.dirty && !app.watch.changed);
        save(&mut app);
        assert_eq!(on_disk(&path), "一\n編集二\n外\n三\n");
    }

    #[test]
    fn merging_an_unreadable_file_is_refused_with_a_reason() {
        let (mut app, path) = opened("merge-lossy", "一\n");
        type_at(&mut app, 0, "編集");
        outside(&path, b"\x80\xff\n");
        save(&mut app);
        let conflict = app.save_conflict.as_ref().expect("止まる");
        assert!(app.merge_unavailable(conflict).is_some());
    }

    // --- R-02 ---

    #[test]
    fn the_watch_reloads_only_an_unmodified_document() {
        let (mut app, path) = opened("watch", "一\n");
        outside(&path, "外\n");
        let stamp = FileStamp::of(&path);
        let _ = app.external_checked(app.watch.generation, stamp);
        assert!(app.watch.loading && !app.watch.changed);

        app.sync_watch(None);
        type_at(&mut app, 0, "x");
        outside(&path, "外 2\n");
        let _ = app.external_checked(app.watch.generation, FileStamp::of(&path));
        assert!(app.watch.changed && !app.watch.loading);
    }

    #[test]
    fn nothing_is_checked_while_comparing() {
        let pending = |app: &App| app.watch.pending.load(std::sync::atomic::Ordering::Relaxed);
        let (mut app, path) = opened("comparing", "一\n");
        app.watch.checked = None;
        let file = Box::new(crate::io::load_as(&path, None).expect("読める"));
        let _ = app.update(Message::Diff(super::super::diff::DiffMessage::LoadedSaved(
            Ok(file),
        )));
        let _ = app.poll_external();
        assert!(!pending(&app));
        app.close_diff();
        let _ = app.poll_external();
        assert!(pending(&app), "閉じても確認しない");
    }

    #[test]
    fn always_reloading_turns_the_setting_on() {
        let (mut app, _path) = opened("always", "一\n");
        app.settings.reload_unmodified = false;
        let _ = app.update(Message::ReloadExternalAlways);
        assert!(app.settings.reload_unmodified && app.watch.loading);
    }

    /// 空にしてから書き直すプログラムの、途中の空を読まない
    #[test]
    fn an_emptied_file_is_waited_for() {
        let (_app, path) = opened("settle", "");
        let writer = {
            let path = path.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(400));
                std::fs::write(&path, "書き終えた\n").expect("書ける");
            })
        };
        wait_until_settled(&path);
        assert_eq!(on_disk(&path), "書き終えた\n");
        writer.join().expect("終わる");
    }
}
