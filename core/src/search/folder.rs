//! フォルダーの検索（v5.3.0 R-14）。下の階層までの Markdown のファイル名と本文を探す。
//!
//! **索引を作らない。** そのつどファイルを読み、検索語も結果もディスクに残さない。
//!
//! 進め方は 3 段。(1) 先に全部たどって対象を集める（ファイル名の一致を先頭に置くため、並びをここで決める）。
//! (2) 複数のスレッドで読んで探す。(3) 決めた並びのとおりに、少しずつ [`Event`] で渡す。読み終わる順は
//! 前後するので、前のファイルが済むまで後ろの結果を手元に置く。
//!
//! **リンクとジャンクションの先には入らない**（輪になっていると終わらない）。クラウドにだけあるファイルは、
//! 読むとダウンロードが始まるので読まない。読まなかったものは理由ごとに数えて渡す。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::pattern::{Pattern, PatternError};
use super::word::is_whole_word;
use crate::diff::folder::ignored;

/// これより大きいファイルは読まない
pub const MAX_FILE: u64 = 10 * 1024 * 1024;
/// 一致した行の上限。超えたら止める
pub const MAX_LINES: usize = 5_000;
/// 1 行に付ける印の上限（1 行が長いファイルで、印だけが膨らまないように）
const MAX_MARKS: usize = 64;
/// 結果に出す 1 行の長さ（文字）と、最初の一致より前に残す長さ
const LINE_CHARS: usize = 240;
const LEAD_CHARS: usize = 40;
/// 結果を渡す間隔（最初の 1 件はすぐ渡す）
const INTERVAL: Duration = Duration::from_millis(100);

/// 探し方。[`Pattern`] と**同じ所に当たる**が、連続した文字列だけを相手にし、1 件ずつ取り出せる
#[derive(Debug, Clone)]
pub struct Matcher {
    regex: regex::Regex,
    whole_word: bool,
}

impl Matcher {
    pub fn compile(
        query: &str,
        use_regex: bool,
        case_sensitive: bool,
        whole_word: bool,
    ) -> Result<Self, PatternError> {
        let regex = match Pattern::compile(query, use_regex, case_sensitive)? {
            Pattern::Regex(regex) => regex,
            _ => regex::Regex::new(&literal(query, case_sensitive))
                .map_err(|error| PatternError(error.to_string()))?,
        };
        Ok(Self { regex, whole_word })
    }

    /// `from` より後ろの最初の一致。幅 0 の一致は数えない
    fn next(&self, text: &str, mut from: usize) -> Option<(usize, usize)> {
        while from <= text.len() {
            let hit = self.regex.find_at(text, from)?;
            if hit.is_empty() {
                from = hit.end() + text[hit.end()..].chars().next()?.len_utf8();
            } else if self.whole_word && !is_whole_word(text, hit.start(), hit.end()) {
                from = hit.end();
            } else {
                return Some((hit.start(), hit.end()));
            }
        }
        None
    }
}

/// そのままの文字を正規表現に直す。**大文字小文字は ASCII だけ無視する**（`Pattern::Plain` と同じ）
fn literal(query: &str, case_sensitive: bool) -> String {
    let mut out = String::with_capacity(query.len() * 4);
    for ch in query.chars() {
        if !case_sensitive && ch.is_ascii_alphabetic() {
            out.extend(['[', ch.to_ascii_lowercase(), ch.to_ascii_uppercase(), ']']);
        } else {
            out.push_str(&regex::escape(ch.encode_utf8(&mut [0; 4])));
        }
    }
    out
}

/// 探す範囲
#[derive(Debug, Clone)]
pub struct Scope {
    pub root: PathBuf,
    /// 対象外の名前（`diff::folder::parse_ignore` で読んだもの）
    pub ignore: Vec<String>,
    /// Markdown のほかに探す拡張子（[`parse_extensions`] で読んだもの）
    pub extensions: Vec<String>,
}

/// 設定の「加える拡張子」（`,` か `;` で区切る。`txt`・`.txt`・`*.txt` のどれでもよい）を読む
pub fn parse_extensions(setting: &str) -> Vec<String> {
    setting
        .split([',', ';'])
        .map(|name| {
            name.trim()
                .trim_start_matches('*')
                .trim_start_matches('.')
                .to_lowercase()
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// 一致した 1 行
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineHit {
    /// 行番号（0 から）
    pub line: usize,
    /// 行の文字。長い行は、最初の一致の前後だけ
    pub text: String,
    /// `text` の中の一致した範囲（バイト）
    pub marks: Vec<(usize, usize)>,
}

/// 一致した 1 ファイル
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHit {
    /// フォルダーの頭からの相対パス
    pub path: PathBuf,
    /// ファイル名の中の一致した範囲（バイト）。空なら、本文だけが一致した
    pub name_marks: Vec<(usize, usize)>,
    pub lines: Vec<LineHit>,
}

/// 探さなかったものの数（理由ごと）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    /// [`MAX_FILE`] を超える
    pub large: usize,
    /// クラウドにだけある
    pub cloud: usize,
    /// 読めなかったファイル
    pub unreadable: usize,
    /// 中を見られなかったフォルダー
    pub folders: usize,
}

impl Skipped {
    pub fn total(&self) -> usize {
        self.large + self.cloud + self.unreadable + self.folders
    }
}

/// 途中で渡すもの
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// 新しく見つかったもの（決めた並びの続き）
    pub hits: Vec<FileHit>,
    /// 調べ終えたファイルと、対象のファイルの数
    pub scanned: usize,
    pub total: usize,
}

/// 終わったときの結果
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    /// 対象のファイルの数
    pub files: usize,
    pub skipped: Skipped,
    /// [`MAX_LINES`] で止めたか
    pub truncated: bool,
    pub cancelled: bool,
}

/// 読まない理由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Skip {
    Large,
    Cloud,
}

#[derive(Debug)]
struct Target {
    path: PathBuf,
    name_marks: Vec<(usize, usize)>,
    skip: Option<Skip>,
}

/// フォルダーを探す。**終わるまで戻らない**ので、裏のスレッドで呼ぶ。`cancel` が立てば早めに戻る
pub fn run(
    scope: &Scope,
    matcher: &Matcher,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) -> Result<Summary, String> {
    let mut summary = Summary::default();
    let targets = collect(scope, matcher, cancel, &mut summary.skipped)
        .map_err(|error| format!("{}: {error}", scope.root.display()))?;
    summary.files = targets.len();
    if cancel.load(Ordering::Relaxed) {
        summary.cancelled = true;
        return Ok(summary);
    }

    let next = AtomicUsize::new(0);
    // 上限に届いたとき、残りのスレッドを止める
    let stop = AtomicBool::new(false);
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8)
        .min(targets.len().max(1));

    std::thread::scope(|threads_scope| {
        let (sender, receiver) = mpsc::channel();
        for _ in 0..threads {
            let sender = sender.clone();
            let (targets, next, stop) = (&targets, &next, &stop);
            threads_scope.spawn(move || {
                while !stop.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(target) = targets.get(index) else {
                        break;
                    };
                    let found = match target.skip {
                        Some(_) => Ok(Vec::new()),
                        None => read(&scope.root.join(&target.path))
                            .map(|text| matching_lines(&text, matcher, MAX_LINES + 1)),
                    };
                    if sender.send((index, found)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);

        // 先に済んだ後ろのファイル
        let mut early = BTreeMap::new();
        let mut hits: Vec<FileHit> = Vec::new();
        let (mut done, mut lines) = (0_usize, 0_usize);
        let mut last: Option<Instant> = None;
        while done < targets.len() && !cancel.load(Ordering::Relaxed) {
            match receiver.recv_timeout(INTERVAL) {
                Ok((index, found)) => {
                    early.insert(index, found);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            while let Some(found) = early.remove(&done) {
                let target = &targets[done];
                done += 1;
                match target.skip {
                    Some(Skip::Large) => summary.skipped.large += 1,
                    Some(Skip::Cloud) => summary.skipped.cloud += 1,
                    None => {}
                }
                let mut found = found.unwrap_or_else(|_| {
                    summary.skipped.unreadable += 1;
                    Vec::new()
                });
                if lines + found.len() > MAX_LINES {
                    found.truncate(MAX_LINES - lines);
                    summary.truncated = true;
                }
                lines += found.len();
                if !found.is_empty() || !target.name_marks.is_empty() {
                    hits.push(FileHit {
                        path: target.path.clone(),
                        name_marks: target.name_marks.clone(),
                        lines: found,
                    });
                }
                if summary.truncated {
                    break;
                }
            }
            if summary.truncated {
                break;
            }
            // **最初の 1 件はすぐに渡す。** あとは間を空けて、進み具合と一緒に渡す
            let due = match last {
                None => !hits.is_empty(),
                Some(at) => at.elapsed() >= INTERVAL,
            };
            if due {
                last = Some(Instant::now());
                emit(Event {
                    hits: std::mem::take(&mut hits),
                    scanned: done,
                    total: targets.len(),
                });
            }
        }
        stop.store(true, Ordering::Relaxed);
        summary.cancelled = cancel.load(Ordering::Relaxed);
        if !summary.cancelled {
            emit(Event {
                hits,
                scanned: done,
                total: targets.len(),
            });
        }
    });
    Ok(summary)
}

/// 対象のファイルを集めて並べる（ファイル名が一致したものが先。その中はパスの順）
fn collect(
    scope: &Scope,
    matcher: &Matcher,
    cancel: &AtomicBool,
    skipped: &mut Skipped,
) -> std::io::Result<Vec<Target>> {
    let mut out = Vec::new();
    let mut pending = vec![(PathBuf::new(), fs::read_dir(&scope.root)?)];
    while let Some((relative, entries)) = pending.pop() {
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                return Ok(out);
            }
            let Ok(entry) = entry else {
                skipped.folders += 1;
                break;
            };
            let name = entry.file_name();
            let shown = name.to_string_lossy();
            if ignored(&shown, &scope.ignore) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                skipped.unreadable += 1;
                continue;
            };
            let path = relative.join(&name);
            if kind.is_dir() {
                match fs::read_dir(entry.path()) {
                    Ok(entries) => pending.push((path, entries)),
                    Err(_) => skipped.folders += 1,
                }
            } else if kind.is_file() && wanted(&path, &scope.extensions) {
                let skip = match entry.metadata() {
                    Ok(meta) if in_cloud_only(&meta) => Some(Skip::Cloud),
                    Ok(meta) if meta.len() > MAX_FILE => Some(Skip::Large),
                    // 大きさが分からなくても、読めるかは読んで決める
                    _ => None,
                };
                let mut name_marks = Vec::new();
                let mut from = 0;
                while let Some((start, end)) = matcher.next(&shown, from) {
                    name_marks.push((start, end));
                    from = end;
                }
                out.push(Target {
                    path,
                    name_marks,
                    skip,
                });
            }
            // リンクの先には入らない（ファイルへのリンクも探さない）
        }
    }
    out.sort_by(|a, b| (a.name_marks.is_empty(), &a.path).cmp(&(b.name_marks.is_empty(), &b.path)));
    Ok(out)
}

fn wanted(path: &Path, extensions: &[String]) -> bool {
    crate::io::is_markdown(path)
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| extensions.contains(&ext.to_lowercase()))
}

/// 中身がクラウドにだけあるか（読むとダウンロードが始まる）
#[cfg(windows)]
fn in_cloud_only(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    cloud_attributes(meta.file_attributes())
}

#[cfg(target_os = "macos")]
fn in_cloud_only(meta: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    /// 中身がまだ手元に無い印（`sys/stat.h` の `SF_DATALESS`）
    const SF_DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & SF_DATALESS != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
fn in_cloud_only(_: &fs::Metadata) -> bool {
    false
}

/// `FILE_ATTRIBUTE_OFFLINE`・`RECALL_ON_OPEN`・`RECALL_ON_DATA_ACCESS` のどれかが付いているか
#[cfg(windows)]
fn cloud_attributes(attributes: u32) -> bool {
    attributes & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

/// 開くときと同じ方法で文字コードを決めて読む
fn read(path: &Path) -> std::io::Result<String> {
    // 集めたあとで大きくなったものも、上限までしか読まない
    use std::io::Read;
    let mut bytes = Vec::new();
    let file = fs::File::open(path)?;
    if let Ok(meta) = file.metadata() {
        bytes.reserve(meta.len().min(MAX_FILE) as usize + 1);
    }
    file.take(MAX_FILE).read_to_end(&mut bytes)?;
    Ok(crate::io::from_bytes(PathBuf::new(), &bytes, None).text)
}

/// 一致した行を、上から `limit` 行まで集める。行をまたぐ一致は、始まりの行に入れる
fn matching_lines(text: &str, matcher: &Matcher, limit: usize) -> Vec<LineHit> {
    let mut out: Vec<LineHit> = Vec::new();
    let (mut from, mut line, mut counted) = (0_usize, 0_usize, 0_usize);
    while out.len() < limit {
        let Some((start, end)) = matcher.next(text, from) else {
            break;
        };
        line += newlines(&text[counted..start]);
        counted = start;
        let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
        let line_end = text[start..].find('\n').map_or(text.len(), |at| start + at);
        let mut marks = vec![(start, end.min(line_end))];
        from = end;
        while from < line_end {
            match matcher.next(text, from) {
                Some((start, end)) if start < line_end => {
                    from = end;
                    marks.push((start, end.min(line_end)));
                    if marks.len() == MAX_MARKS {
                        from = from.max(line_end);
                    }
                }
                _ => from = line_end,
            }
        }
        // 改行だけの一致（`\n` を探したとき）は、行の終わりを指す幅 0 の印になる
        marks.retain(|(start, end)| start < end);
        out.push(clip(text, line, (line_start, line_end), &marks));
    }
    out
}

fn newlines(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count()
}

/// 長い行を、最初の一致の前後だけにする
fn clip(
    text: &str,
    line: usize,
    (line_start, line_end): (usize, usize),
    marks: &[(usize, usize)],
) -> LineHit {
    let first = marks.first().map_or(line_start, |mark| mark.0);
    let lead = text[line_start..first]
        .char_indices()
        .rev()
        .nth(LEAD_CHARS - 1)
        .map_or(0, |(at, _)| at);
    // 行が短ければ、頭から出す
    let short = text[line_start..line_end]
        .char_indices()
        .nth(LINE_CHARS)
        .is_none();
    let start = if short { line_start } else { line_start + lead };
    let end = text[start..line_end]
        .char_indices()
        .nth(LINE_CHARS)
        .map_or(line_end, |(at, _)| start + at);
    LineHit {
        line,
        text: text[start..end].to_owned(),
        marks: marks
            .iter()
            .filter(|(from, _)| *from < end)
            .map(|(from, to)| (from - start, (*to).min(end) - start))
            .collect(),
    }
}

/// 覚えておく最近使ったフォルダーの数
pub const RECENT_MAX: usize = 10;

/// 最近使ったフォルダー（新しい順。1 行に 1 つ）。**検索語は書かない**
pub fn recent(file: &Path) -> Vec<PathBuf> {
    fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(RECENT_MAX)
        .map(PathBuf::from)
        .collect()
}

/// 先頭に足す（同じものは前から除く）。変わらなければ書かない
pub fn remember(file: &Path, folder: &Path) -> std::io::Result<()> {
    let mut list = recent(file);
    if list.first().is_some_and(|first| first == folder) {
        return Ok(());
    }
    list.retain(|known| known != folder);
    list.insert(0, folder.to_path_buf());
    list.truncate(RECENT_MAX);
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let text: String = list
        .iter()
        .map(|path| format!("{}\n", path.display()))
        .collect();
    fs::write(file, text)
}

/// 選んだ行の前後（画面の中の表示に使う）。(最初の行番号, 行) を返す
pub fn context(path: &Path, line: usize, around: usize) -> Result<(usize, Vec<String>), String> {
    let text = read(path).map_err(|error| error.to_string())?;
    let first = line.saturating_sub(around);
    let lines = text
        .lines()
        .skip(first)
        .take(line - first + around + 1)
        .map(|line| line.chars().take(LINE_CHARS * 2).collect())
        .collect();
    Ok((first, lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("mdview-search-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for (path, body) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        }
        root
    }

    fn scope(root: &Path) -> Scope {
        Scope {
            root: root.to_owned(),
            ignore: vec![".git".into(), "node_modules".into()],
            extensions: Vec::new(),
        }
    }

    fn plain(query: &str) -> Matcher {
        Matcher::compile(query, false, false, false).unwrap()
    }

    fn search(scope: &Scope, matcher: &Matcher) -> (Vec<FileHit>, Summary) {
        let mut hits = Vec::new();
        let summary = run(scope, matcher, &AtomicBool::new(false), &mut |event| {
            hits.extend(event.hits)
        })
        .unwrap();
        (hits, summary)
    }

    fn names(hits: &[FileHit]) -> Vec<String> {
        hits.iter()
            .map(|hit| hit.path.to_string_lossy().replace('\\', "/"))
            .collect()
    }

    /// 文書内の検索（`Pattern`）と同じ所に当たる
    #[test]
    fn it_agrees_with_the_document_search() {
        let texts = [
            "abc ABC aBc.abc concat cat CAT-cat cats",
            "全文検索と検索。検索できる ＡＢＣ Å å ﾊﾞ",
            "a+b (a+b) [x] $1 \\d 12 345\n\n xx\nab\nb",
            "K と K（ケルビン）と k、ſ と s",
            "",
        ];
        let queries = [
            ("abc", false),
            ("cat", false),
            ("検索", false),
            ("a+b", false),
            ("\\d", false),
            ("k", false),
            ("s", false),
            ("å", false),
            ("aa", false),
            (r"\d+", true),
            ("x*", true),
            ("^b", true),
            (r"\bcat", true),
            (r"b\n", true),
        ];
        for text in texts {
            for (query, regex) in queries {
                for (case, word) in [(false, false), (true, false), (false, true), (true, true)] {
                    let expected: Vec<_> = Pattern::compile(query, regex, case)
                        .unwrap()
                        .whole_words(word)
                        .find_in(text)
                        .iter()
                        .map(|hit| (hit.start, hit.end))
                        .collect();
                    let matcher = Matcher::compile(query, regex, case, word).unwrap();
                    let (mut found, mut from) = (Vec::new(), 0);
                    while let Some((start, end)) = matcher.next(text, from) {
                        found.push((start, end));
                        from = end;
                    }
                    assert_eq!(found, expected, "{query} {regex} {case} {word}: {text}");
                }
            }
        }
        assert!(Matcher::compile("(", true, false, false).is_err());
    }

    /// ファイル名の一致が先、あとはパスの順。対象外の名前と、ほかの種類のファイルは探さない
    #[test]
    fn names_come_first_and_the_rest_follow_the_path() {
        let root = folder(
            "order",
            &[
                ("a.md", "これは設計の話\n二行目\n設計と設計".as_bytes()),
                ("sub/b.markdown", "設計".as_bytes()),
                ("z/設計.md", b"none"),
                ("none.md", b"x"),
                ("c.txt", "設計".as_bytes()),
                (".git/d.md", "設計".as_bytes()),
                ("sub/node_modules/e.md", "設計".as_bytes()),
            ],
        );
        let mut scope = scope(&root);
        let (hits, summary) = search(&scope, &plain("設計"));
        assert_eq!(names(&hits), ["z/設計.md", "a.md", "sub/b.markdown"]);
        assert_eq!(hits[0].name_marks, [(0, 6)]);
        assert!(hits[0].lines.is_empty());
        let lines: Vec<_> = hits[1].lines.iter().map(|hit| hit.line).collect();
        assert_eq!(lines, [0, 2]);
        assert_eq!(hits[1].lines[1].marks, [(0, 6), (9, 15)]);
        assert_eq!(summary.files, 4);
        assert_eq!(summary.skipped, Skipped::default());

        scope.extensions = parse_extensions(" *.TXT; .log ,");
        assert_eq!(scope.extensions, ["txt", "log"]);
        assert!(names(&search(&scope, &plain("設計")).0).contains(&"c.txt".to_owned()));
        let _ = fs::remove_dir_all(root);
    }

    /// 文字コードは開くときと同じに決める。大きいファイルは探さずに数える
    #[test]
    fn encodings_and_large_files() {
        let (sjis, _, _) =
            encoding_rs::SHIFT_JIS.encode("一行目です。\r\n日本語の検索をします。\r\n");
        let large = vec![b'a'; MAX_FILE as usize + 1];
        let root = folder("encodings", &[("sjis.md", &sjis), ("large.md", &large)]);
        let (hits, summary) = search(&scope(&root), &plain("検索"));
        assert_eq!(names(&hits), ["sjis.md"]);
        assert_eq!(hits[0].lines[0].line, 1);
        assert_eq!(hits[0].lines[0].text, "日本語の検索をします。");
        assert_eq!(summary.skipped.large, 1);
        // 探さなくても、ファイル名の一致は出す
        assert_eq!(
            names(&search(&scope(&root), &plain("large")).0),
            ["large.md"]
        );
        let _ = fs::remove_dir_all(root);
    }

    /// 上限で止まり、それまでの結果は並びどおりに残る。取り消すと早く戻る
    #[test]
    fn it_stops_at_the_limit_and_when_cancelled() {
        let body = "x\n".repeat(MAX_LINES / 2);
        let files: Vec<(String, &[u8])> = (0..4)
            .map(|n| (format!("{n}.md"), body.as_bytes()))
            .collect();
        let files: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), *b)).collect();
        let root = folder("limit", &files[..2]);
        let (hits, summary) = search(&scope(&root), &plain("x"));
        assert_eq!(
            hits.iter().map(|hit| hit.lines.len()).sum::<usize>(),
            MAX_LINES
        );
        assert!(!summary.truncated, "ちょうど上限なら、漏れは無い");
        fs::write(root.join("2.md"), &body).unwrap();
        let (hits, summary) = search(&scope(&root), &plain("x"));
        assert_eq!(
            hits.iter().map(|hit| hit.lines.len()).sum::<usize>(),
            MAX_LINES
        );
        assert!(summary.truncated);

        let summary = run(
            &scope(&root),
            &plain("x"),
            &AtomicBool::new(true),
            &mut |_| panic!("取り消した後に結果を渡している"),
        )
        .unwrap();
        assert!(summary.cancelled);
        let _ = fs::remove_dir_all(&root);
        assert!(run(
            &scope(&root),
            &plain("x"),
            &AtomicBool::new(false),
            &mut |_| {}
        )
        .is_err());
    }

    /// 長い行は一致の前後だけにし、印は切った後の位置を指す
    #[test]
    fn long_lines_are_clipped_around_the_match() {
        let text = format!("頭\n{}検索{}検索\n", "あ".repeat(1000), "い".repeat(1000));
        let hits = matching_lines(&text, &plain("検索"), 10);
        assert_eq!(hits.len(), 1);
        let hit = &hits[0];
        assert_eq!(hit.text.chars().count(), LINE_CHARS);
        assert_eq!(hit.marks.len(), 1);
        assert_eq!(&hit.text[hit.marks[0].0..hit.marks[0].1], "検索");
        // 1 行に一致が多くても、次の行へ進む
        let crowded = format!("{}\nx", "x".repeat(1000));
        let hits = matching_lines(&crowded, &plain("x"), 10);
        assert_eq!(hits.iter().map(|hit| hit.line).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(hits[0].marks.len(), MAX_MARKS);
    }

    #[test]
    fn context_returns_the_lines_around() {
        let root = folder("context", &[("a.md", b"0\n1\n2\n3\n4\n5")]);
        let path = root.join("a.md");
        assert_eq!(
            context(&path, 3, 1).unwrap(),
            (2, vec!["2".into(), "3".into(), "4".into()])
        );
        assert_eq!(context(&path, 0, 2).unwrap().1.len(), 3);
        assert!(context(&root.join("none.md"), 0, 1).is_err());
        let _ = fs::remove_dir_all(root);
    }

    /// 最近使ったフォルダーは新しい順に 10 件まで。同じものは先頭へ移す
    #[test]
    fn recent_folders_are_kept_in_order() {
        let root = folder("recent", &[]);
        let file = root.join("conf").join("folders.txt");
        assert!(recent(&file).is_empty());
        for n in 0..12 {
            remember(&file, Path::new(&format!("f{n}"))).unwrap();
        }
        remember(&file, Path::new("f5")).unwrap();
        let list = recent(&file);
        assert_eq!(list.len(), RECENT_MAX);
        assert_eq!(list[..3], ["f5", "f11", "f10"].map(PathBuf::from));
        let _ = fs::remove_dir_all(root);
    }

    /// 輪になったリンクがあっても終わる
    #[test]
    fn links_are_not_followed() {
        let root = folder("links", &[("a.md", b"x"), ("sub/b.md", b"x")]);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("sub/loop")).unwrap();
        // Windows では、権限の要らないジャンクションで輪を作る
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(root.join("sub").join("loop"))
            .arg(&root)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap()
            .success());
        assert_eq!(
            names(&search(&scope(&root), &plain("x")).0),
            ["a.md", "sub/b.md"]
        );
        #[cfg(windows)]
        fs::remove_dir(root.join("sub").join("loop")).unwrap();
        let _ = fs::remove_dir_all(root);
    }

    /// 読めないファイルがあっても最後まで進み、数を伝える（ほかのアプリが独占しているファイル）
    #[cfg(windows)]
    #[test]
    fn unreadable_files_are_counted() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = folder("locked", &[("a.md", b"x"), ("b.md", b"x"), ("c.md", b"x")]);
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(root.join("b.md"))
            .unwrap();
        let (hits, summary) = search(&scope(&root), &plain("x"));
        drop(held);
        assert_eq!(names(&hits), ["a.md", "c.md"]);
        assert_eq!(summary.skipped.unreadable, 1);
        assert_eq!(summary.skipped.total(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(windows)]
    #[test]
    fn cloud_files_are_recognized_by_attributes() {
        assert!(!cloud_attributes(0x20));
        for flag in [0x1000, 0x4_0000, 0x40_0000] {
            assert!(cloud_attributes(0x20 | flag));
        }
    }

    /// 時間の計測（OPEN-504）。`MDVIEW_SEARCH_BENCH` にフォルダーを指定し、`--ignored` で動かす
    #[test]
    #[ignore = "計測用"]
    fn bench() {
        let root = PathBuf::from(std::env::var("MDVIEW_SEARCH_BENCH").unwrap());
        for query in ["zzqqzz", "検索", "の"] {
            for turn in 0..3 {
                let start = Instant::now();
                let (mut first, mut lines) = (None, 0);
                let summary = run(
                    &scope(&root),
                    &plain(query),
                    &AtomicBool::new(false),
                    &mut |event| {
                        if !event.hits.is_empty() {
                            first.get_or_insert(start.elapsed());
                        }
                        lines += event.hits.iter().map(|hit| hit.lines.len()).sum::<usize>();
                    },
                )
                .unwrap();
                println!(
                    "BENCH {query} #{turn}: {:?} first={first:?} lines={lines} {summary:?}",
                    start.elapsed()
                );
            }
        }
    }
}
