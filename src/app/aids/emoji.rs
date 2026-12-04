//! 絵文字の名前の補完（v3.5.0 R-19）。
//!
//! Markdown の文書で `:` に続けて 2 字以上の英字を打つと、名前（GitHub の短い名前）の候補を出す。
//! **名前の一覧はよく使うものだけ**（全部の 1,800 余りを持つと探す手間のほうが大きい。要件定義書 §5.2）

use super::super::marp_assist::{Completion, CompletionKind};
use super::super::App;
use crate::io::aid_settings::EmojiComplete;
use crate::marp::assist::{Candidate, Suggestion};

/// 出す候補の数
const LIMIT: usize = 30;

/// 名前と絵文字（GitHub の短い名前）
const EMOJI: &[(&str, &str)] = &[
    ("+1", "👍"),
    ("-1", "👎"),
    ("100", "💯"),
    ("alarm_clock", "⏰"),
    ("angry", "😠"),
    ("apple", "🍎"),
    ("arrow_down", "⬇️"),
    ("arrow_left", "⬅️"),
    ("arrow_right", "➡️"),
    ("arrow_up", "⬆️"),
    ("art", "🎨"),
    ("baby", "👶"),
    ("balloon", "🎈"),
    ("bangbang", "‼️"),
    ("beer", "🍺"),
    ("bell", "🔔"),
    ("bike", "🚲"),
    ("birthday", "🎂"),
    ("blush", "😊"),
    ("bomb", "💣"),
    ("book", "📖"),
    ("books", "📚"),
    ("boom", "💥"),
    ("bookmark", "🔖"),
    ("bow", "🙇"),
    ("bug", "🐛"),
    ("bulb", "💡"),
    ("bus", "🚌"),
    ("cake", "🍰"),
    ("calendar", "📆"),
    ("camera", "📷"),
    ("car", "🚗"),
    ("cat", "🐱"),
    ("chart_with_upwards_trend", "📈"),
    ("chart_with_downwards_trend", "📉"),
    ("cherry_blossom", "🌸"),
    ("clap", "👏"),
    ("clipboard", "📋"),
    ("clock3", "🕒"),
    ("cloud", "☁️"),
    ("coffee", "☕"),
    ("computer", "💻"),
    ("confused", "😕"),
    ("construction", "🚧"),
    ("cool", "🆒"),
    ("cry", "😢"),
    ("crystal_ball", "🔮"),
    ("dart", "🎯"),
    ("dash", "💨"),
    ("dog", "🐶"),
    ("door", "🚪"),
    ("e-mail", "📧"),
    ("email", "📧"),
    ("exclamation", "❗"),
    ("eyes", "👀"),
    ("facepunch", "👊"),
    ("file_folder", "📁"),
    ("fire", "🔥"),
    ("fish", "🐟"),
    ("flushed", "😳"),
    ("gear", "⚙️"),
    ("gem", "💎"),
    ("ghost", "👻"),
    ("gift", "🎁"),
    ("globe_with_meridians", "🌐"),
    ("grin", "😁"),
    ("grinning", "😀"),
    ("hammer", "🔨"),
    ("hammer_and_wrench", "🛠️"),
    ("hand", "✋"),
    ("heart", "❤️"),
    ("heart_eyes", "😍"),
    ("heavy_check_mark", "✔️"),
    ("heavy_plus_sign", "➕"),
    ("heavy_minus_sign", "➖"),
    ("hourglass", "⌛"),
    ("house", "🏠"),
    ("hugs", "🤗"),
    ("information_source", "ℹ️"),
    ("innocent", "😇"),
    ("jack_o_lantern", "🎃"),
    ("joy", "😂"),
    ("key", "🔑"),
    ("kiss", "💋"),
    ("label", "🏷️"),
    ("laughing", "😆"),
    ("leaves", "🍃"),
    ("link", "🔗"),
    ("lock", "🔒"),
    ("loudspeaker", "📢"),
    ("mag", "🔍"),
    ("mailbox", "📫"),
    ("memo", "📝"),
    ("moneybag", "💰"),
    ("moon", "🌔"),
    ("muscle", "💪"),
    ("musical_note", "🎵"),
    ("negative_squared_cross_mark", "❎"),
    ("neutral_face", "😐"),
    ("new", "🆕"),
    ("no_entry", "⛔"),
    ("no_entry_sign", "🚫"),
    ("ok", "🆗"),
    ("ok_hand", "👌"),
    ("open_mouth", "😮"),
    ("package", "📦"),
    ("paperclip", "📎"),
    ("partying_face", "🥳"),
    ("pencil2", "✏️"),
    ("penguin", "🐧"),
    ("phone", "☎️"),
    ("pill", "💊"),
    ("pizza", "🍕"),
    ("point_down", "👇"),
    ("point_left", "👈"),
    ("point_right", "👉"),
    ("point_up", "☝️"),
    ("pray", "🙏"),
    ("pushpin", "📌"),
    ("question", "❓"),
    ("rabbit", "🐰"),
    ("rage", "😡"),
    ("rainbow", "🌈"),
    ("raised_hands", "🙌"),
    ("recycle", "♻️"),
    ("red_circle", "🔴"),
    ("relaxed", "☺️"),
    ("relieved", "😌"),
    ("rice", "🍚"),
    ("robot", "🤖"),
    ("rocket", "🚀"),
    ("rose", "🌹"),
    ("rotating_light", "🚨"),
    ("sake", "🍶"),
    ("scissors", "✂️"),
    ("scream", "😱"),
    ("see_no_evil", "🙈"),
    ("seedling", "🌱"),
    ("shield", "🛡️"),
    ("ship", "🚢"),
    ("shipit", "🐿️"),
    ("sleeping", "😴"),
    ("slightly_smiling_face", "🙂"),
    ("smile", "😄"),
    ("smiley", "😃"),
    ("smirk", "😏"),
    ("snowflake", "❄️"),
    ("snowman", "⛄"),
    ("sob", "😭"),
    ("sparkles", "✨"),
    ("speech_balloon", "💬"),
    ("star", "⭐"),
    ("star2", "🌟"),
    ("stop_sign", "🛑"),
    ("sunny", "☀️"),
    ("sunglasses", "😎"),
    ("sushi", "🍣"),
    ("sweat", "😓"),
    ("sweat_smile", "😅"),
    ("tada", "🎉"),
    ("tea", "🍵"),
    ("thinking", "🤔"),
    ("thumbsdown", "👎"),
    ("thumbsup", "👍"),
    ("tired_face", "😫"),
    ("toilet", "🚽"),
    ("train", "🚋"),
    ("trophy", "🏆"),
    ("truck", "🚚"),
    ("umbrella", "☔"),
    ("unamused", "😒"),
    ("unlock", "🔓"),
    ("v", "✌️"),
    ("warning", "⚠️"),
    ("watch", "⌚"),
    ("wave", "👋"),
    ("white_check_mark", "✅"),
    ("wink", "😉"),
    ("wrench", "🔧"),
    ("x", "❌"),
    ("yum", "😋"),
    ("zap", "⚡"),
    ("zzz", "💤"),
];

/// `before`（キャレットの前の行の中身）の尻で、名前を打っている所の `:` の位置。打っていなければ `None`
pub(super) fn colon_start(before: &str) -> Option<usize> {
    let colon = before.rfind(':')?;
    let typed = &before[colon + 1..];
    let name_char = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '-');
    if typed.chars().count() < 2
        || !typed.chars().all(name_char)
        || !typed.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '+' || ch == '-')
    {
        return None;
    }
    // `12:30`・`http:` のように、前が英数字なら名前ではない
    if before[..colon]
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_alphanumeric() || ch == ':')
    {
        return None;
    }
    Some(colon)
}

/// 名前の頭で探す（頭が合うものを先に、続けて名前の途中に合うもの）
pub(super) fn matching(typed: &str, mode: EmojiComplete) -> Vec<Candidate> {
    let lower = typed.to_ascii_lowercase();
    let head = EMOJI.iter().filter(|(name, _)| name.starts_with(&lower));
    let inner = EMOJI
        .iter()
        .filter(|(name, _)| !name.starts_with(&lower) && name.contains(&lower));
    head.chain(inner)
        .take(LIMIT)
        .map(|(name, emoji)| Candidate {
            label: format!("{emoji} :{name}:"),
            insert: match mode {
                EmojiComplete::Shortcode => format!(":{name}:"),
                _ => (*emoji).to_owned(),
            },
            detail: "",
        })
        .collect()
}

impl App {
    /// いまのキャレットで出す絵文字の候補
    pub(in crate::app) fn emoji_suggestion(&self) -> Option<Completion> {
        let mode = self.settings.aid.emoji_complete;
        if mode == EmojiComplete::Off || !self.markdown_assist() || self.editor.anchor.is_some() {
            return None;
        }
        let line = self.editor.cursor_line;
        let content = self.line_text(line);
        let column = content
            .char_indices()
            .nth(self.editor.cursor_column)
            .map_or(content.len(), |(at, _)| at);
        let before = &content[..column];
        let colon = colon_start(before)?;
        let items = matching(&before[colon + 1..], mode);
        if items.is_empty() {
            return None;
        }
        Some(Completion::of(
            CompletionKind::Emoji,
            Suggestion {
                from: colon,
                to: column,
                items,
            },
            line,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colon_and_two_letters_start_a_name() {
        assert_eq!(colon_start("good :sm"), Some(5));
        assert_eq!(colon_start(":+1"), Some(0));
        assert_eq!(colon_start("a :s"), None, "1 字では出さない");
        assert_eq!(colon_start("12:30"), None);
        assert_eq!(colon_start("http://x"), None);
        assert_eq!(colon_start("key: value"), None);
    }

    #[test]
    fn names_match_by_head_first() {
        let found = matching("smi", EmojiComplete::Char);
        assert_eq!(found[0].insert, "😄");
        assert!(found
            .iter()
            .any(|item| item.label.contains(":slightly_smiling_face:")));
        let found = matching("tada", EmojiComplete::Shortcode);
        assert_eq!(found[0].insert, ":tada:");
    }

    #[test]
    fn the_names_are_unique() {
        let mut names: Vec<_> = EMOJI.iter().map(|(name, _)| *name).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "名前が重なっている");
    }
}
