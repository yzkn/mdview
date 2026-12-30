// 日本語の校正。コード・URL・HTML のコメントなど、文章でない所は見ない。
//
// 指摘は { line, column, length, message, fix? }（行と桁は 1 始まり）。fix があるものだけをまとめて直せる。

const LIST_MAX = 200;
// 文章でない所を埋める字。長さを変えないので、桁がずれない
const MASK = "\u0001";

const blank = (text) => MASK.repeat(text.length);

/** 文章でない所を埋めた行を返す。kind は text・heading・list・table・skip */
function readLines(text) {
  const out = [];
  let fence = null;
  let front = false;
  let comment = false;
  let math = false;
  text.split("\n").forEach((raw, index) => {
    const line = raw.replace(/\r$/, "");
    const skip = () => out.push({ text: blank(line), kind: "skip" });
    if (index === 0 && /^---\s*$/.test(line)) {
      front = true;
      return skip();
    }
    if (front) {
      if (/^(---|\.\.\.)\s*$/.test(line)) front = false;
      return skip();
    }
    const mark = line.match(/^\s*(?:>\s*)*(`{3,}|~{3,})/);
    if (fence) {
      if (mark && mark[1][0] === fence[0] && mark[1].length >= fence.length) fence = null;
      return skip();
    }
    if (mark) {
      fence = mark[1];
      return skip();
    }
    if (/^\s*\$\$/.test(line)) {
      if (!/^\s*\$\$.+\$\$\s*$/.test(line)) math = !math;
      return skip();
    }
    if (math) return skip();

    let shown = line;
    if (comment) {
      const end = shown.indexOf("-->");
      if (end < 0) return skip();
      shown = blank(shown.slice(0, end + 3)) + shown.slice(end + 3);
      comment = false;
    }
    shown = shown.replace(/<!--.*?-->/g, blank);
    const open = shown.indexOf("<!--");
    if (open >= 0) {
      shown = shown.slice(0, open) + blank(shown.slice(open));
      comment = true;
    }
    shown = shown
      .replace(/(`+)(?!`).*?[^`]\1(?!`)/g, blank)
      .replace(/\$[^$\s](?:[^$]*[^$\s])?\$/g, blank)
      .replace(/!\[[^\]]*\]\([^)]*\)/g, blank)
      .replace(/\]\([^)]*\)/g, blank)
      .replace(/^\s*\[[^\]]+\]:\s.*$/g, blank)
      .replace(/<\/?[A-Za-z][^>]*>/g, blank)
      .replace(/https?:\/\/[^\s、。）」]+/g, blank)
      .replace(/[\w.+-]+@[\w-]+\.[\w.-]+/g, blank);
    let kind = "text";
    if (/^\s*$/.test(shown)) kind = "skip";
    else if (/^\s{0,3}#{1,6}\s/.test(shown)) kind = "heading";
    else if (/^\s*\|/.test(shown)) kind = "table";
    else if (/^\s*(?:[-*+]|\d+[.)])\s/.test(shown)) kind = "list";
    out.push({ text: shown, kind });
  });
  return out;
}

/** 続いている行を 1 つの段落にまとめる（箇条書きは項目ごと） */
function readParagraphs(lines) {
  const out = [];
  let current = null;
  lines.forEach((line, index) => {
    if (line.kind === "skip" || line.kind === "heading" || line.kind === "table") {
      current = null;
      return;
    }
    if (!current || line.kind === "list") {
      current = { kind: line.kind, text: "", at: [] };
      out.push(current);
    }
    const start = line.text.match(/^\s*(?:>\s*)*(?:(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?)?/)[0].length;
    for (let i = start; i < line.text.length; i++) {
      current.text += line.text[i];
      current.at.push([index + 1, i + 1]);
    }
  });
  return out;
}

/** 文に分ける。「」や（）の中の句点では切らない */
function readSentences(paragraph) {
  const out = [];
  let start = 0;
  let depth = 0;
  const push = (end) => {
    let from = start;
    while (from < end && /[\s\u0001]/.test(paragraph.text[from])) from++;
    if (from < end) out.push({ text: paragraph.text.slice(from, end), at: paragraph.at[from] });
    start = end;
  };
  for (let i = 0; i < paragraph.text.length; i++) {
    const c = paragraph.text[i];
    if ("「『（(".includes(c)) depth++;
    else if ("」』）)".includes(c)) depth = Math.max(0, depth - 1);
    else if ("。！？".includes(c) && depth === 0) push(i + 1);
  }
  push(paragraph.text.length);
  return out;
}

/** 辞書を読む。{ pattern, to, right } */
function readDictionary(source) {
  const rules = [];
  for (const raw of source.split("\n")) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const at = line.lastIndexOf("=>");
    if (at < 0) continue;
    const from = line.slice(0, at).trim();
    const to = line.slice(at + 2).trim();
    if (!from) continue;
    const regex = from.match(/^\/(.+)\/([iu]*)$/);
    try {
      if (regex) {
        rules.push({ pattern: new RegExp(regex[1], "g" + regex[2]), to, literal: false });
      } else {
        // カタカナの語は、後ろにカタカナが続けば別の語とみなす（「ユーザ」と「ユーザビリティ」）
        const tail = /[ァ-ヴー]$/.test(from) ? "(?![ァ-ヴー])" : "";
        const pattern = new RegExp(from.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + tail, "g");
        rules.push({ pattern, from, to, literal: true });
      }
    } catch (error) {
      console.warn(`辞書の「${from}」を読めません: ${error.message}`);
    }
  }
  return rules;
}

/** 見つけた所が、もう正しい表記の一部か（「サーバ => サーバー」で「サーバー」を指摘しない） */
function alreadyRight(text, at, rule) {
  if (!rule.literal || !rule.to) return false;
  const inside = rule.to.indexOf(rule.from);
  return inside >= 0 && text.startsWith(rule.to, at - inside);
}

const RANUKI =
  /(見|来|着|寝|出|食べ|起き|降り|借り|考え|覚え|決め|受け|逃げ|信じ|投げ|教え|答え|調べ|続け|変え|替え|開け|閉め|止め|始め|伝え|比べ|確かめ)(?=れ(?:る|な|ま|た|て))/g;

const PHRASES = [
  { pattern: /することができ/g, to: "でき", message: "冗長な表現" },
  { pattern: /することが可能です/g, to: "できます", message: "冗長な表現" },
  { pattern: /(?:なく|ない)(?:こと|わけ|もの)?(?:は|も)(?:ない|ありません)/g, message: "二重否定" },
  { pattern: /ない(?:とは|とも)[言い]え(?:ない|ません)/g, message: "二重否定" },
  { pattern: /(?:まず最初に|一番最初|後で後悔|違和感を感じ|必ず必要|各[^\s、。]{1,6}ごと)/g, message: "重複した表現" },
  { pattern: /(?:がが|をを|にに)/g, message: "助詞の重なり" },
  { pattern: /、、+/g, to: "、", message: "読点の重なり" },
  { pattern: /。。+/g, to: "。", message: "句点の重なり" },
  {
    pattern: /[^\s、。の\u0001]{1,10}の[^\s、。の\u0001]{1,10}の[^\s、。の\u0001]{1,10}の(?=[^\s、。の\u0001])/g,
    message: "「の」が 3 回続いています",
  },
];

const JA = "[ぁ-んァ-ヴー一-龠々]";

function inspect(text, options) {
  const lines = readLines(text);
  const issues = [];
  const add = (line, column, length, message, fix) =>
    issues.push(fix === undefined ? { line, column, length, message } : { line, column, length, message, fix });
  const scan = (pattern, visit) => {
    lines.forEach((line, index) => {
      if (line.kind === "skip") return;
      pattern.lastIndex = 0;
      for (const match of line.text.matchAll(pattern)) {
        if (match[0].length > 0) visit(match, index + 1, line.text);
      }
    });
  };

  // 辞書
  const dictionary = readDictionary(options.dictionary || "");
  for (const rule of dictionary) {
    scan(rule.pattern, (match, line, source) => {
      if (alreadyRight(source, match.index, rule)) return;
      if (!rule.to) {
        add(line, match.index + 1, match[0].length, `「${match[0]}」は使わない表記です`);
        return;
      }
      // 正規表現の $1 などは、置き換えの決まりに任せる（前後を見る書き方もあるので、行ごと置き換えて取り出す）
      let to = rule.to;
      if (!rule.literal) {
        to = rule.to.replace(/\$(\d)/g, (_, n) => match[Number(n)] ?? "");
      }
      if (to !== match[0]) add(line, match.index + 1, match[0].length, `「${match[0]}」→「${to}」`, to);
    });
  }

  // 文書の中の長音のゆれ（多いほうにそろえる）。辞書にある語は辞書で決める（逆向きに直さない）
  if (options.variants) {
    const decided = new Set(dictionary.flatMap((rule) => (rule.literal ? [rule.from, rule.to] : [])));
    const words = new Map();
    scan(/[ァ-ヴー]{3,}/g, (match, line) => {
      if (!words.has(match[0])) words.set(match[0], []);
      words.get(match[0]).push([line, match.index + 1]);
    });
    for (const [word, places] of words) {
      const long = words.get(word + "ー");
      if (!long || decided.has(word) || decided.has(word + "ー")) continue;
      const [minor, from, to] = long.length >= places.length ? [places, word, word + "ー"] : [long, word + "ー", word];
      for (const [line, column] of minor) {
        add(line, column, from.length, `表記ゆれ「${from}」→「${to}」（この文書で多いほう）`, to);
      }
    }
  }

  if (options.width) {
    scan(/[Ａ-Ｚａ-ｚ０-９]+/g, (match, line) => {
      const to = match[0].replace(/./g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0));
      add(line, match.index + 1, match[0].length, `全角の英数字「${match[0]}」→「${to}」`, to);
    });
    scan(/[ｦ-ﾟ]+/g, (match, line) => {
      add(line, match.index + 1, match[0].length, `半角カタカナ「${match[0]}」`, match[0].normalize("NFKC"));
    });
  }

  if (options.grammar) {
    scan(RANUKI, (match, line) => {
      add(line, match.index + 1, match[0].length + 1, `ら抜き言葉「${match[0]}れ」→「${match[0]}られ」`, match[0] + "られ");
    });
    for (const phrase of PHRASES) {
      scan(phrase.pattern, (match, line) => {
        const shown = phrase.to === undefined ? "" : `→「${phrase.to}」`;
        add(line, match.index + 1, match[0].length, `${phrase.message}「${match[0]}」${shown}`, phrase.to);
      });
    }
  }

  if (options.spacing === "空ける") {
    scan(new RegExp(`(${JA})(?=[A-Za-z0-9])|([A-Za-z0-9])(?=${JA})`, "g"), (match, line) => {
      add(line, match.index + 1, 1, "全角文字と半角英数字の間に空白がありません", match[0] + " ");
    });
  } else if (options.spacing === "空けない") {
    scan(new RegExp(`(?<=${JA}) +(?=[A-Za-z0-9])|(?<=[A-Za-z0-9]) +(?=${JA})`, "g"), (match, line) => {
      add(line, match.index + 1, match[0].length, "全角文字と半角英数字の間に空白があります", "");
    });
  }

  // 文ごとの検査
  const polite = [];
  const plain = [];
  for (const paragraph of readParagraphs(lines)) {
    for (const sentence of readSentences(paragraph)) {
      const shown = sentence.text.split(MASK).join("");
      const [line, column] = sentence.at;
      const length = Math.min(sentence.text.length, 20);
      if (options.maxLength > 0 && shown.length > options.maxLength) {
        add(line, column, length, `1 文が ${shown.length} 文字あります（上限 ${options.maxLength}）`);
      }
      const commas = (shown.match(/、/g) || []).length;
      if (options.maxCommas > 0 && commas > options.maxCommas) {
        add(line, column, length, `1 文に読点が ${commas} 個あります（上限 ${options.maxCommas}）`);
      }
      const opens = (shown.match(/[（「『]/g) || []).length;
      const closes = (shown.match(/[）」』]/g) || []).length;
      if (opens !== closes) add(line, column, length, "括弧の開きと閉じの数が合いません");
      // 文体は、句点で終わる本文だけで見る（箇条書きと体言止めは混ざってよい）
      if (paragraph.kind === "text" && /。$/.test(shown)) {
        const end = shown.replace(/(?:（[^）]*）)?。$/, "");
        if (/(?:です|ます|でした|ました|ません|でしょう|ましょう|ください)(?:か|ね|よ|が)?$/.test(end)) {
          polite.push([line, column, length]);
        } else if (/(?:である|だ|だった|だろう|ない|[うくぐすつぬぶむる]|[いっん]た|[いっん]だ)$/.test(end)) {
          plain.push([line, column, length]);
        }
      }
    }
  }
  if (options.style !== "確認しない") {
    let wantPolite = options.style === "です・ます";
    if (options.style === "多いほうにそろえる") wantPolite = polite.length >= plain.length;
    for (const [line, column, length] of wantPolite ? plain : polite) {
      add(line, column, length, wantPolite ? "「だ・である」調の文です" : "「です・ます」調の文です");
    }
  }

  // 指摘しない語に重なるものを除く
  const ignored = (options.ignore || "").split("\n").map((word) => word.trim()).filter(Boolean);
  const kept = issues.filter((issue) => {
    const line = lines[issue.line - 1].text;
    return !ignored.some((word) => {
      for (let at = line.indexOf(word); at >= 0; at = line.indexOf(word, at + 1)) {
        if (at < issue.column - 1 + issue.length && at + word.length > issue.column - 1) return true;
      }
      return false;
    });
  });
  // 辞書と表記ゆれなど、同じ所を同じように直す指摘は 1 つにする（先に見つけたほうを残す）
  const seen = new Set();
  return kept
    .filter((issue) => {
      if (issue.fix === undefined) return true;
      const key = `${issue.line}:${issue.column}:${issue.length}`;
      return !seen.has(key) && seen.add(key);
    })
    .sort((a, b) => a.line - b.line || a.column - b.column);
}

/** 直せる指摘を当てる。重なるものは先のものだけ（残りは、もう一度直せば当たる） */
function applyFixes(text, issues) {
  const lines = text.split("\n");
  let count = 0;
  const byLine = new Map();
  for (const issue of issues) {
    if (issue.fix === undefined) continue;
    if (!byLine.has(issue.line)) byLine.set(issue.line, []);
    byLine.get(issue.line).push(issue);
  }
  for (const [number, list] of byLine) {
    const line = lines[number - 1];
    let out = "";
    let at = 0;
    for (const issue of list) {
      if (issue.column - 1 < at) continue;
      out += line.slice(at, issue.column - 1) + issue.fix;
      at = issue.column - 1 + issue.length;
      count++;
    }
    lines[number - 1] = out + line.slice(at);
  }
  return { text: lines.join("\n"), count };
}

function report(issues, note) {
  const fixable = issues.filter((issue) => issue.fix !== undefined).length;
  const items = [];
  if (note) items.push({ type: "text", text: note });
  if (issues.length === 0) items.push({ type: "text", text: "指摘はありません" });
  if (fixable > 0) {
    items.push({ type: "button", label: `直せる ${fixable} 件をまとめて修正`, command: "tools.proofread.fix" });
  }
  items.push({ type: "button", label: "もう一度校正する", command: "tools.proofread.check" });
  if (issues.length > 0) items.push({ type: "separator" });
  for (const issue of issues.slice(0, LIST_MAX)) {
    items.push({
      type: "link",
      text: `${issue.line} 行目  ${issue.message}`,
      line: issue.line,
      column: issue.column,
      length: issue.length,
    });
  }
  if (issues.length > LIST_MAX) items.push({ type: "text", text: `ほか ${issues.length - LIST_MAX} 件` });
  host.ui.showPanel({ title: `日本語の校正（${issues.length} 件）`, items });
}

host.commands.register("tools.proofread.check", () => {
  report(inspect(host.document.getText(), host.settings.all()));
});

host.commands.register("tools.proofread.fix", () => {
  const options = host.settings.all();
  const before = host.document.getText();
  const fixed = applyFixes(before, inspect(before, options));
  if (fixed.count > 0) host.document.setText(fixed.text);
  report(inspect(fixed.text, options), `${fixed.count} 件を修正しました（「元に戻す」で戻せます）`);
});
