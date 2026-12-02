// 見本のプラグイン（文字列加工）。使える API は ../mdview-plugin.d.ts と doc/プラグインの作り方.md を参照。
// @ts-check
/// <reference path="../mdview-plugin.d.ts" />
//
// 操作は下の TOOLS の表にまとめてある。足すときは、表に 1 行足し、plugin.json の commands にも同じ id を足す。
// 選んでいる所があればそこを、無ければ文書全体を変える（scope: "selection" の操作は、選んでいる所だけ）。

const ID = "sample.text-tools.";

// ---------------------------------------------------------------- 文字の種類

/** 全角の英数字・記号（！〜～）を半角にする。全角の空白はそのまま */
const toHalfWidth = (text) =>
  text.replace(/[！-～]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0));

/** 半角の英数字・記号を全角にする。半角の空白はそのまま */
const toFullWidth = (text) =>
  text.replace(/[!-~]/g, (c) => String.fromCharCode(c.charCodeAt(0) + 0xfee0));

const HALF_KANA = "｡｢｣､･ｦｧｨｩｪｫｬｭｮｯｰｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜﾝ";
const FULL_KANA = "。「」、・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";
const VOICED = "カキクケコサシスセソタチツテトハヒフヘホウ";
const SEMI_VOICED = "ハヒフヘホ";

/** 半角カナを全角カナにする（濁点・半濁点は前の字と合わせる） */
function halfKanaToFull(text) {
  let out = "";
  for (const c of text) {
    const at = HALF_KANA.indexOf(c);
    if (at >= 0) {
      out += FULL_KANA[at];
      continue;
    }
    const last = out.slice(-1);
    if (c === "ﾞ" && VOICED.includes(last)) {
      out = out.slice(0, -1) + (last === "ウ" ? "ヴ" : String.fromCharCode(last.charCodeAt(0) + 1));
    } else if (c === "ﾟ" && SEMI_VOICED.includes(last)) {
      out = out.slice(0, -1) + String.fromCharCode(last.charCodeAt(0) + 2);
    } else if (c === "ﾞ") {
      out += "゛";
    } else if (c === "ﾟ") {
      out += "゜";
    } else {
      out += c;
    }
  }
  return out;
}

const hiraganaToKatakana = (text) =>
  text.replace(/[ぁ-ゖゝゞ]/g, (c) => String.fromCharCode(c.charCodeAt(0) + 0x60));
const katakanaToHiragana = (text) =>
  text.replace(/[ァ-ヶヽヾ]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0x60));

// ---------------------------------------------------------------- 英字の大小と書き方

/** 識別子を単語に分ける（camelCase・snake_case・kebab-case・空白区切りのどれでも） */
function splitWords(text) {
  return text
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/([A-Z]+)([A-Z][a-z])/g, "$1 $2")
    .split(/[^A-Za-z0-9]+/)
    .filter((word) => word !== "");
}

const capitalize = (word) => word.charAt(0).toUpperCase() + word.slice(1).toLowerCase();

/** 1 行ずつ、行頭の字下げを残して書き方を変える */
const perIdentifier = (join) => (text) =>
  mapLines(text, (line) => {
    const indent = line.match(/^\s*/)[0];
    const words = splitWords(line);
    return words.length === 0 ? line : indent + join(words);
  });

const toCamel = perIdentifier((w) => w[0].toLowerCase() + w.slice(1).map(capitalize).join(""));
const toPascal = perIdentifier((w) => w.map(capitalize).join(""));
const toSnake = perIdentifier((w) => w.map((x) => x.toLowerCase()).join("_"));
const toKebab = perIdentifier((w) => w.map((x) => x.toLowerCase()).join("-"));
const toConstant = perIdentifier((w) => w.map((x) => x.toUpperCase()).join("_"));
const toTrain = perIdentifier((w) => w.map(capitalize).join("-"));
const toSpacedLower = perIdentifier((w) => w.map((x) => x.toLowerCase()).join(" "));
const toSpacedUpper = perIdentifier((w) => w.map((x) => x.toUpperCase()).join(" "));
const toTitle = (text) => text.replace(/\b([a-z])([a-zA-Z']*)/g, (_, head, rest) => head.toUpperCase() + rest);

// ---------------------------------------------------------------- 行

/** 行ごとに変える（最後の改行は残す） */
function mapLines(text, fn) {
  return withLines(text, (lines) => lines.map(fn));
}

/** 行の並びを変える（最後の改行は残す） */
function withLines(text, fn) {
  const trailing = text.endsWith("\n");
  const body = trailing ? text.slice(0, -1) : text;
  const result = fn(body.split("\n")).join("\n");
  return trailing ? result + "\n" : result;
}

/** 数を数として比べる並べ方（「第2章」が「第10章」より前） */
function naturalCompare(a, b) {
  const pa = a.match(/\d+|\D+/g) || [];
  const pb = b.match(/\d+|\D+/g) || [];
  for (let i = 0; i < Math.min(pa.length, pb.length); i++) {
    const x = pa[i];
    const y = pb[i];
    if (x === y) continue;
    const nx = /^\d/.test(x);
    const ny = /^\d/.test(y);
    if (nx && ny) {
      const diff = Number(x) - Number(y);
      if (diff !== 0) return diff;
      return x.length - y.length;
    }
    return x < y ? -1 : 1;
  }
  return pa.length - pb.length;
}

const sortAsc = (text) => withLines(text, (lines) => lines.slice().sort(naturalCompare));
const sortDesc = (text) => withLines(text, (lines) => lines.slice().sort((a, b) => naturalCompare(b, a)));
const reverseLines = (text) => withLines(text, (lines) => lines.slice().reverse());
const uniqueLines = (text) => withLines(text, (lines) => [...new Set(lines)]);
const removeBlankLines = (text) => withLines(text, (lines) => lines.filter((l) => l.trim() !== ""));
const trimTrailing = (text) => mapLines(text, (l) => l.replace(/[ \t　]+$/, ""));
const squeezeBlankLines = (text) => text.replace(/\n[ \t]*(\n[ \t]*)+\n/g, "\n\n");
const squeezeSpaces = (text) => mapLines(text, (l) => {
  const indent = l.match(/^[ \t]*/)[0];
  return indent + l.slice(indent.length).replace(/[ \t]{2,}/g, " ");
});

/** 行頭のリストの印・引用の印を外す */
const LIST_MARK = /^(\s*)(?:>\s?|[-*+]\s+\[[ xX]\]\s+|[-*+]\s+|\d+[.)]\s+)/;
const stripMark = (line) => line.replace(LIST_MARK, "$1");
const prefixLines = (make) => (text) => {
  let n = 0;
  return mapLines(text, (line) => {
    if (line.trim() === "") return line;
    n += 1;
    const indent = line.match(/^\s*/)[0];
    return indent + make(n) + stripMark(line).slice(indent.length);
  });
};
const toBullets = prefixLines(() => "- ");
const toNumbered = prefixLines((n) => `${n}. `);
const toChecklist = prefixLines(() => "- [ ] ");
const toQuote = (text) => mapLines(text, (line) => (line === "" ? ">" : `> ${line}`));
const removeMarks = (text) => mapLines(text, stripMark);

// ---------------------------------------------------------------- 表

/** 表示の幅（全角は 2） */
function displayWidth(text) {
  let width = 0;
  for (const c of text) {
    const code = c.codePointAt(0) || 0;
    const wide =
      (code >= 0x1100 && code <= 0x115f) ||
      (code >= 0x2e80 && code <= 0xa4cf) ||
      (code >= 0xac00 && code <= 0xd7a3) ||
      (code >= 0xf900 && code <= 0xfaff) ||
      (code >= 0xfe30 && code <= 0xfe4f) ||
      (code >= 0xff00 && code <= 0xff60) ||
      (code >= 0xffe0 && code <= 0xffe6) ||
      (code >= 0x1f300 && code <= 0x1faff) ||
      (code >= 0x20000 && code <= 0x3fffd);
    width += wide ? 2 : 1;
  }
  return width;
}

/** CSV・TSV を読む（引用符の中の区切り・改行・"" に対応） */
function parseDelimited(text, delimiter) {
  const rows = [];
  let row = [];
  let cell = "";
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        cell += '"';
        i++;
      } else if (c === '"') {
        quoted = false;
      } else {
        cell += c;
      }
    } else if (c === '"' && cell === "") {
      quoted = true;
    } else if (c === delimiter) {
      row.push(cell);
      cell = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(cell);
      rows.push(row);
      row = [];
      cell = "";
    } else {
      cell += c;
    }
  }
  if (cell !== "" || row.length > 0) {
    row.push(cell);
    rows.push(row);
  }
  return rows.filter((r) => !(r.length === 1 && r[0].trim() === ""));
}

/** 行の並び（1 行目が見出し）を、列をそろえた Markdown の表にする */
function renderTable(rows, aligns) {
  const columns = Math.max(...rows.map((r) => r.length));
  const cells = rows.map((r) => {
    const filled = r.slice();
    while (filled.length < columns) filled.push("");
    return filled.map((c) => c.trim());
  });
  const align = [];
  for (let i = 0; i < columns; i++) align.push((aligns && aligns[i]) || "");
  const widths = [];
  for (let i = 0; i < columns; i++) {
    widths.push(Math.max(3, ...cells.map((r) => displayWidth(r[i]))));
  }
  const pad = (text, width, how) => {
    const space = width - displayWidth(text);
    if (how === "right") return " ".repeat(space) + text;
    if (how === "center") {
      const left = Math.floor(space / 2);
      return " ".repeat(left) + text + " ".repeat(space - left);
    }
    return text + " ".repeat(space);
  };
  const line = (r) => "| " + r.map((c, i) => pad(c, widths[i], align[i])).join(" | ") + " |";
  const rule = widths.map((w, i) => {
    const a = align[i];
    if (a === "left") return ":" + "-".repeat(w - 1);
    if (a === "right") return "-".repeat(w - 1) + ":";
    if (a === "center") return ":" + "-".repeat(w - 2) + ":";
    return "-".repeat(w);
  });
  return [line(cells[0]), "| " + rule.join(" | ") + " |", ...cells.slice(1).map(line)].join("\n");
}

function delimitedToTable(text) {
  const firstLine = text.split("\n")[0];
  const delimiter = firstLine.includes("\t") ? "\t" : firstLine.includes(",") ? "," : null;
  if (delimiter === null) {
    throw new Error("カンマかタブで区切った行を選んでください");
  }
  const rows = parseDelimited(text, delimiter).map((r) =>
    r.map((c) => c.replace(/\|/g, "\\|").replace(/\r?\n/g, "<br>"))
  );
  if (rows.length === 0) throw new Error("表にする行がありません");
  return renderTable(rows) + (text.endsWith("\n") ? "\n" : "");
}

/** 表の 1 行を区切る（`\|` は区切りにしない） */
function splitRow(line) {
  let body = line.trim();
  if (body.startsWith("|")) body = body.slice(1);
  if (body.endsWith("|") && !body.endsWith("\\|")) body = body.slice(0, -1);
  const cells = [];
  let cell = "";
  for (let i = 0; i < body.length; i++) {
    if (body[i] === "\\" && body[i + 1] === "|") {
      cell += "\\|";
      i++;
    } else if (body[i] === "|") {
      cells.push(cell);
      cell = "";
    } else {
      cell += body[i];
    }
  }
  cells.push(cell);
  return cells.map((c) => c.trim());
}

/** Markdown の表を読む（見出し・揃え・中身） */
function parseTable(text) {
  const lines = text.split("\n").filter((l) => l.trim() !== "");
  if (lines.length < 2 || !/^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(lines[1])) {
    throw new Error("Markdown の表（見出しの行と --- の行）を選んでください");
  }
  const aligns = splitRow(lines[1]).map((c) => {
    const left = c.startsWith(":");
    const right = c.endsWith(":");
    return left && right ? "center" : right ? "right" : left ? "left" : "";
  });
  return { rows: [lines[0], ...lines.slice(2)].map(splitRow), aligns };
}

const formatTable = (text) => {
  const { rows, aligns } = parseTable(text);
  return renderTable(rows, aligns) + (text.endsWith("\n") ? "\n" : "");
};

const tableToCsv = (text) => {
  const { rows } = parseTable(text);
  const quote = (c) => {
    const plain = c.replace(/\\\|/g, "|");
    return /[",\n]/.test(plain) ? `"${plain.replace(/"/g, '""')}"` : plain;
  };
  return rows.map((r) => r.map(quote).join(",")).join("\n") + "\n";
};

// ---------------------------------------------------------------- 符号化

/** 文字列を UTF-8 のバイト列にする */
function utf8Encode(text) {
  const bytes = [];
  for (const c of text) {
    const code = c.codePointAt(0) || 0;
    if (code < 0x80) bytes.push(code);
    else if (code < 0x800) bytes.push(0xc0 | (code >> 6), 0x80 | (code & 63));
    else if (code < 0x10000) bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63));
    else bytes.push(0xf0 | (code >> 18), 0x80 | ((code >> 12) & 63), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63));
  }
  return bytes;
}

/** UTF-8 のバイト列を文字列にする（壊れていれば例外） */
function utf8Decode(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; ) {
    const b = bytes[i];
    const need = b < 0x80 ? 0 : b >= 0xf0 ? 3 : b >= 0xe0 ? 2 : b >= 0xc0 ? 1 : -1;
    if (need < 0) {
      throw new Error("UTF-8 として読めません");
    }
    let code = need === 0 ? b : b & (0x3f >> need);
    for (let k = 1; k <= need; k++) {
      const next = bytes[i + k];
      if (next === undefined || (next & 0xc0) !== 0x80) throw new Error("UTF-8 として読めません");
      code = (code << 6) | (next & 63);
    }
    out += String.fromCodePoint(code);
    i += need + 1;
  }
  return out;
}

const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

function base64Encode(text) {
  const bytes = utf8Encode(text);
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | ((bytes[i + 1] || 0) << 8) | (bytes[i + 2] || 0);
    out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63];
    out += i + 1 < bytes.length ? B64[(n >> 6) & 63] : "=";
    out += i + 2 < bytes.length ? B64[n & 63] : "=";
  }
  return out;
}

function base64Decode(text) {
  const clean = text.replace(/\s/g, "").replace(/-/g, "+").replace(/_/g, "/").replace(/=+$/, "");
  if (!/^[A-Za-z0-9+/]*$/.test(clean) || clean.length % 4 === 1) {
    throw new Error("Base64 として読めません");
  }
  const bytes = [];
  let buffer = 0;
  let bits = 0;
  for (const c of clean) {
    buffer = (buffer << 6) | B64.indexOf(c);
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((buffer >> bits) & 255);
    }
  }
  return utf8Decode(bytes);
}

const urlEncode = (text) => encodeURIComponent(text);
const urlDecode = (text) => {
  try {
    return decodeURIComponent(text.replace(/\+/g, " "));
  } catch (_) {
    throw new Error("URL のエンコードとして読めません");
  }
};

const htmlEscape = (text) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");
const NAMED = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " ", copy: "©", reg: "®", hellip: "…" };
const htmlUnescape = (text) =>
  text.replace(/&(#x[0-9a-fA-F]+|#\d+|[a-zA-Z]+);/g, (whole, body) => {
    if (body[0] === "#") {
      const code = body[1] === "x" || body[1] === "X" ? parseInt(body.slice(2), 16) : parseInt(body.slice(1), 10);
      return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : whole;
    }
    return Object.prototype.hasOwnProperty.call(NAMED, body) ? NAMED[body] : whole;
  });

const parseJson = (text) => {
  try {
    return JSON.parse(text);
  } catch (error) {
    throw new Error(`JSON として読めません（${error instanceof Error ? error.message : error}）`);
  }
};
const jsonPretty = (text) => JSON.stringify(parseJson(text), null, 2) + (text.endsWith("\n") ? "\n" : "");
const jsonCompact = (text) => JSON.stringify(parseJson(text)) + (text.endsWith("\n") ? "\n" : "");

/** 4 桁以上の整数に 3 桁ごとのカンマを入れる（小数点の後ろ・すでにカンマのあるものは触らない） */
const groupDigits = (text) =>
  text.replace(/(^|[^\d.,])(\d{4,})(?!\d)/g, (_, head, digits) => head + digits.replace(/\B(?=(\d{3})+$)/g, ","));

/** JSON の文字列の中身としてエスケープする（" \ 改行・制御文字） */
const jsonEscape = (text) => JSON.stringify(text).slice(1, -1);
/** JSON の文字列のエスケープを戻す */
const jsonUnescape = (text) => {
  try {
    return JSON.parse(`"${text.replace(/\n/g, "\\n").replace(/\r/g, "\\r").replace(/\t/g, "\\t")}"`);
  } catch (_) {
    throw new Error("JSON の文字列のエスケープとして読めません（エスケープしていない \" があるなど）");
  }
};

/** ASCII でない字を \uXXXX にする（サロゲートペアは 2 つの \u） */
const unicodeEscape = (text) =>
  text.replace(/[^\x00-\x7f]/g, (c) => "\\u" + c.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0"));
/** \uXXXX・\u{XXXXX} を字に戻す */
const unicodeUnescape = (text) =>
  text
    .replace(/\\u\{([0-9a-fA-F]{1,6})\}/g, (whole, hex) => {
      const code = parseInt(hex, 16);
      return code <= 0x10ffff ? String.fromCodePoint(code) : whole;
    })
    .replace(/\\u([0-9a-fA-F]{4})/g, (_, hex) => String.fromCharCode(parseInt(hex, 16)));

// ---------------------------------------------------------------- 日本語（漢数字・ローマ字）

const KANJI_DIGITS = "〇一二三四五六七八九";
const SMALL_UNITS = { 十: 10, 百: 100, 千: 1000 };
const LARGE_UNITS = { 万: 1e4, 億: 1e8, 兆: 1e12 };

/** 漢数字の並び 1 つを数にする（「二千二十六」「二〇二六」「十」のどれも読む） */
function kanjiToNumber(text) {
  const plain = text.replace(/零/g, "〇");
  if (!/[十百千万億兆]/.test(plain)) {
    return Number([...plain].map((c) => KANJI_DIGITS.indexOf(c)).join(""));
  }
  let total = 0;
  let section = 0;
  let current = 0;
  for (const c of plain) {
    const digit = KANJI_DIGITS.indexOf(c);
    if (digit >= 0) current = current * 10 + digit;
    else if (c in SMALL_UNITS) {
      section += (current || 1) * SMALL_UNITS[c];
      current = 0;
    } else if (c in LARGE_UNITS) {
      total += (section + current || 1) * LARGE_UNITS[c];
      section = 0;
      current = 0;
    }
  }
  return total + section + current;
}
const kanjiToArabic = (text) => text.replace(/[〇零一二三四五六七八九十百千万億兆]+/g, (run) => String(kanjiToNumber(run)));

/** 4 桁までの数を漢数字にする（一千・一百・一十の「一」は書かない） */
function smallToKanji(n) {
  let out = "";
  for (const [unit, value] of [["千", 1000], ["百", 100], ["十", 10]]) {
    const digit = Math.floor(n / value) % 10;
    if (digit > 0) out += (digit === 1 ? "" : KANJI_DIGITS[digit]) + unit;
  }
  const one = n % 10;
  return one > 0 ? out + KANJI_DIGITS[one] : out;
}
/** 整数（16 桁まで）を漢数字にする */
function numberToKanji(digits) {
  const n = digits.replace(/^0+(?=\d)/, "");
  if (n === "0") return "〇";
  if (n.length > 16) return digits;
  let out = "";
  const groups = [];
  for (let end = n.length; end > 0; end -= 4) groups.unshift(Number(n.slice(Math.max(0, end - 4), end)));
  const units = ["兆", "億", "万", ""].slice(4 - groups.length);
  groups.forEach((group, i) => {
    if (group > 0) out += smallToKanji(group) + units[i];
  });
  return out;
}
/** 整数を漢数字にする（カンマ区切りの数はカンマを外して読む。**小数は変えない**） */
const arabicToKanji = (text) =>
  text.replace(/\d{1,3}(?:,\d{3})+(?!\d)|\d+/g, (run, offset, whole) => {
    const before = whole[offset - 1];
    const after = whole.slice(offset + run.length, offset + run.length + 2);
    return before === "." || /^\.\d/.test(after) ? run : numberToKanji(run.replace(/,/g, ""));
  });

const ROMAJI = {
  あ: "a", い: "i", う: "u", え: "e", お: "o", か: "ka", き: "ki", く: "ku", け: "ke", こ: "ko",
  さ: "sa", し: "shi", す: "su", せ: "se", そ: "so", た: "ta", ち: "chi", つ: "tsu", て: "te", と: "to",
  な: "na", に: "ni", ぬ: "nu", ね: "ne", の: "no", は: "ha", ひ: "hi", ふ: "fu", へ: "he", ほ: "ho",
  ま: "ma", み: "mi", む: "mu", め: "me", も: "mo", や: "ya", ゆ: "yu", よ: "yo",
  ら: "ra", り: "ri", る: "ru", れ: "re", ろ: "ro", わ: "wa", ゐ: "i", ゑ: "e", を: "o", ん: "n",
  が: "ga", ぎ: "gi", ぐ: "gu", げ: "ge", ご: "go", ざ: "za", じ: "ji", ず: "zu", ぜ: "ze", ぞ: "zo",
  だ: "da", ぢ: "ji", づ: "zu", で: "de", ど: "do", ば: "ba", び: "bi", ぶ: "bu", べ: "be", ぼ: "bo",
  ぱ: "pa", ぴ: "pi", ぷ: "pu", ぺ: "pe", ぽ: "po", ゔ: "vu",
  ぁ: "a", ぃ: "i", ぅ: "u", ぇ: "e", ぉ: "o", ゃ: "ya", ゅ: "yu", ょ: "yo", ゎ: "wa",
};
const YOUON = { ゃ: "a", ゅ: "u", ょ: "o" };

/** ひらがな・カタカナをヘボン式ローマ字にする（きゃ → kya・しゃ → sha・っ は子音を重ね、ん は b m p の前で m） */
function toRomaji(text) {
  const kana = katakanaToHiragana(text);
  let out = "";
  const chars = [...kana];
  for (let i = 0; i < chars.length; i++) {
    const c = chars[i];
    const next = chars[i + 1];
    // 拗音（きゃ・しゃ・ちゃ・じゃ…）
    if (next && next in YOUON && ROMAJI[c] && /i$/.test(ROMAJI[c]) && c !== "い") {
      const base = ROMAJI[c].slice(0, -1);
      out += (/(sh|ch|j)$/.test(base) ? base : base + "y") + YOUON[next];
      i++;
      continue;
    }
    if (c === "っ") {
      const following = toRomaji(chars.slice(i + 1, i + 3).join("")).charAt(0);
      out += following === "c" ? "t" : /[a-z]/.test(following) ? following : "";
      continue;
    }
    if (c === "ん") {
      const following = next ? toRomaji(next).charAt(0) : "";
      out += /[bmp]/.test(following) ? "m" : "n";
      continue;
    }
    if (c === "ー") {
      out += "-";
      continue;
    }
    out += ROMAJI[c] !== undefined ? ROMAJI[c] : c;
  }
  return out;
}

/** 行をランダムに並べる（Fisher–Yates） */
const shuffleLines = (text) =>
  withLines(text, (lines) => {
    const out = lines.slice();
    for (let i = out.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [out[i], out[j]] = [out[j], out[i]];
    }
    return out;
  });

/** 前後を括弧で囲む（選んだ所だけ） */
const wrap = (open, close) => (text) => open + text + close;

// ---------------------------------------------------------------- 文字の情報（パネル）

function showStats() {
  const selection = mdview.document.getSelection();
  const text = selection !== "" ? selection : mdview.document.getText();
  const chars = [...text];
  const visible = chars.filter((c) => !/\s/.test(c));
  let wide = 0;
  for (const c of visible) if (displayWidth(c) === 2) wide++;
  const lines = text === "" ? 0 : text.replace(/\n$/, "").split("\n").length;
  const words = (text.match(/[A-Za-z0-9_'-]+/g) || []).length;
  const paragraphs = text.split(/\n\s*\n/).filter((p) => p.trim() !== "").length;
  mdview.ui.showPanel({
    title: selection !== "" ? "文字の情報（選んだ所）" : "文字の情報（文書全体）",
    items: [
      { type: "text", text: `文字数: ${chars.length}（空白・改行を除くと ${visible.length}）` },
      { type: "text", text: `全角 ${wide}・半角 ${visible.length - wide}` },
      { type: "text", text: `行 ${lines}・段落 ${paragraphs}・英単語 ${words}` },
      { type: "text", text: `原稿用紙（400 字詰め）で約 ${Math.ceil(visible.length / 400)} 枚` },
      { type: "text", text: `読むのに約 ${Math.max(1, Math.round(visible.length / 500))} 分（1 分 500 字）` },
    ],
  });
}

// ---------------------------------------------------------------- 操作の表

/**
 * group: パネルの見出し。scope: "any"（選んでいなければ文書全体）・"selection"（選んだ所だけ）
 * @type {{ id: string, title: string, group: string, scope?: "any" | "selection", run: (text: string) => string }[]}
 */
const TOOLS = [
  { id: "half-width", title: "全角英数字を半角にする", group: "文字の種類", run: toHalfWidth },
  { id: "full-width", title: "半角英数字を全角にする", group: "文字の種類", run: toFullWidth },
  { id: "half-kana", title: "半角カナを全角カナにする", group: "文字の種類", run: halfKanaToFull },
  { id: "katakana", title: "ひらがなをカタカナにする", group: "文字の種類", run: hiraganaToKatakana },
  { id: "hiragana", title: "カタカナをひらがなにする", group: "文字の種類", run: katakanaToHiragana },
  { id: "upper", title: "英字を大文字にする", group: "英字", run: (t) => t.toUpperCase() },
  { id: "lower", title: "英字を小文字にする", group: "英字", run: (t) => t.toLowerCase() },
  { id: "title", title: "英単語の頭を大文字にする", group: "英字", run: toTitle },
  { id: "camel", title: "camelCase にする", group: "英字", run: toCamel },
  { id: "pascal", title: "PascalCase にする", group: "英字", run: toPascal },
  { id: "snake", title: "snake_case にする", group: "英字", run: toSnake },
  { id: "kebab", title: "kebab-case にする", group: "英字", run: toKebab },
  { id: "constant", title: "CONSTANT_CASE にする", group: "英字", run: toConstant },
  { id: "train", title: "Train-Case にする", group: "英字", run: toTrain },
  { id: "spaced-lower", title: "空白区切り（小文字）にする", group: "英字", run: toSpacedLower },
  { id: "spaced-upper", title: "空白区切り（大文字）にする", group: "英字", run: toSpacedUpper },
  { id: "sort-asc", title: "行を昇順に並べる", group: "行", run: sortAsc },
  { id: "sort-desc", title: "行を降順に並べる", group: "行", run: sortDesc },
  { id: "reverse", title: "行を逆順にする", group: "行", run: reverseLines },
  { id: "shuffle", title: "行をランダムに並べる", group: "行", run: shuffleLines },
  { id: "unique", title: "重複した行を消す", group: "行", run: uniqueLines },
  { id: "remove-blank", title: "空行を消す", group: "行", run: removeBlankLines },
  { id: "squeeze-blank", title: "続いた空行を 1 行にする", group: "行", run: squeezeBlankLines },
  { id: "trim", title: "行末の空白を消す", group: "行", run: trimTrailing },
  { id: "squeeze-spaces", title: "続いた空白を 1 つにする", group: "行", run: squeezeSpaces },
  { id: "bullets", title: "箇条書きにする", group: "Markdown", scope: "selection", run: toBullets },
  { id: "numbered", title: "番号付きの箇条書きにする", group: "Markdown", scope: "selection", run: toNumbered },
  { id: "checklist", title: "チェックリストにする", group: "Markdown", scope: "selection", run: toChecklist },
  { id: "quote", title: "引用にする", group: "Markdown", scope: "selection", run: toQuote },
  { id: "unmark", title: "行頭の印（箇条書き・引用）を外す", group: "Markdown", scope: "selection", run: removeMarks },
  { id: "csv-table", title: "CSV・TSV を表にする", group: "表", scope: "selection", run: delimitedToTable },
  { id: "format-table", title: "表の列をそろえる", group: "表", scope: "selection", run: formatTable },
  { id: "table-csv", title: "表を CSV にする", group: "表", scope: "selection", run: tableToCsv },
  { id: "url-encode", title: "URL エンコードする", group: "符号化", scope: "selection", run: urlEncode },
  { id: "url-decode", title: "URL エンコードを戻す", group: "符号化", scope: "selection", run: urlDecode },
  { id: "base64-encode", title: "Base64 にする", group: "符号化", scope: "selection", run: base64Encode },
  { id: "base64-decode", title: "Base64 を戻す", group: "符号化", scope: "selection", run: base64Decode },
  { id: "html-escape", title: "HTML の特殊文字をエスケープする", group: "符号化", scope: "selection", run: htmlEscape },
  { id: "html-unescape", title: "HTML のエスケープを戻す", group: "符号化", scope: "selection", run: htmlUnescape },
  { id: "json-pretty", title: "JSON を整形する", group: "符号化", scope: "selection", run: jsonPretty },
  { id: "json-compact", title: "JSON を 1 行にする", group: "符号化", scope: "selection", run: jsonCompact },
  { id: "json-escape", title: "JSON の文字列にエスケープする", group: "エスケープ", scope: "selection", run: jsonEscape },
  { id: "json-unescape", title: "JSON の文字列のエスケープを戻す", group: "エスケープ", scope: "selection", run: jsonUnescape },
  { id: "unicode-escape", title: "Unicode エスケープにする", group: "エスケープ", scope: "selection", run: unicodeEscape },
  { id: "unicode-unescape", title: "Unicode エスケープを戻す", group: "エスケープ", scope: "selection", run: unicodeUnescape },
  { id: "kanji-to-arabic", title: "漢数字を算用数字にする", group: "日本語", run: kanjiToArabic },
  { id: "arabic-to-kanji", title: "算用数字を漢数字にする", group: "日本語", scope: "selection", run: arabicToKanji },
  { id: "romaji", title: "かなをヘボン式ローマ字にする", group: "日本語", scope: "selection", run: toRomaji },
  { id: "digits", title: "数字に 3 桁ごとのカンマを入れる", group: "そのほか", scope: "selection", run: groupDigits },
  { id: "kakko", title: "「」で囲む", group: "そのほか", scope: "selection", run: wrap("「", "」") },
  { id: "nijukakko", title: "『』で囲む", group: "そのほか", scope: "selection", run: wrap("『", "』") },
  { id: "paren", title: "（）で囲む", group: "そのほか", scope: "selection", run: wrap("（", "）") },
];

/** 操作を当てる。選んでいなければ文書全体（scope が selection のものは断る） */
function apply(tool) {
  const selection = mdview.document.getSelection();
  if (selection === "" && tool.scope === "selection") {
    mdview.ui.notify(`「${tool.title}」は、変える所を選んでから使います`);
    return;
  }
  const source = selection !== "" ? selection : mdview.document.getText();
  const result = tool.run(source);
  if (result === source) {
    mdview.ui.notify(`「${tool.title}」: 変わる所はありませんでした`);
    return;
  }
  if (selection !== "") {
    mdview.document.replaceSelection(result);
  } else {
    mdview.document.setText(result);
    mdview.ui.notify(`「${tool.title}」を文書全体に当てました（元に戻すで戻せます）`);
  }
}

for (const tool of TOOLS) {
  mdview.commands.register(ID + tool.id, () => apply(tool));
}

mdview.commands.register(ID + "stats", showStats);

// 操作の一覧をパネルに出す（ボタンで動かす）
mdview.commands.register(ID + "panel", () => {
  /** @type {mdview.PanelItem[]} */
  const items = [{ type: "button", label: "文字の情報を見る", command: ID + "stats" }];
  let group = "";
  for (const tool of TOOLS) {
    if (tool.group !== group) {
      group = tool.group;
      items.push({ type: "separator" }, { type: "text", text: group });
    }
    items.push({ type: "button", label: tool.title, command: ID + tool.id });
  }
  mdview.ui.showPanel({ title: "文字列加工（選んだ所。選んでいなければ文書全体）", items });
});
