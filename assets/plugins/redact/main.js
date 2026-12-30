// 機密情報の検出とマスク。値はこのアプリの中だけで扱い、ログにも設定にも残さない。
//
// コードブロックの中も見る（設定ファイルや実行例に秘密が入りやすいため）。

const LIST_MAX = 200;

/** カード番号の検査数字（Luhn） */
function isCard(digits) {
  let sum = 0;
  for (let i = 0; i < digits.length; i++) {
    let n = Number(digits[digits.length - 1 - i]);
    if (i % 2 === 1) {
      n *= 2;
      if (n > 9) n -= 9;
    }
    sum += n;
  }
  return sum % 10 === 0 && !/^(\d)\1+$/.test(digits);
}

/** 個人番号の検査数字 */
function isMyNumber(digits) {
  let sum = 0;
  for (let n = 1; n <= 11; n++) sum += Number(digits[11 - n]) * (n <= 6 ? n + 1 : n - 5);
  const rest = sum % 11;
  return Number(digits[11]) === (rest <= 1 ? 0 : 11 - rest) && !/^(\d)\1+$/.test(digits);
}

const PREFECTURES =
  "北海道|青森県|岩手県|宮城県|秋田県|山形県|福島県|茨城県|栃木県|群馬県|埼玉県|千葉県|東京都|神奈川県|新潟県|富山県|石川県|福井県|山梨県|長野県|岐阜県|静岡県|愛知県|三重県|滋賀県|京都府|大阪府|兵庫県|奈良県|和歌山県|鳥取県|島根県|岡山県|広島県|山口県|徳島県|香川県|愛媛県|高知県|福岡県|佐賀県|長崎県|熊本県|大分県|宮崎県|鹿児島県|沖縄県";

// 先に書いたものが勝つ（秘密の中の数字を電話番号とみなさない）。group があれば、その組だけを伏せる
const RULES = [
  {
    key: "secret",
    name: "秘密",
    patterns: [
      { re: /-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----/g },
      { re: /\b(?:AKIA|ASIA)[0-9A-Z]{16}\b/g },
      { re: /\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36,}\b/g },
      { re: /\bgithub_pat_[A-Za-z0-9_]{40,}\b/g },
      { re: /\bglpat-[A-Za-z0-9_-]{20,}/g },
      { re: /\bsk-[A-Za-z0-9_-]{20,}/g },
      { re: /\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{16,}\b/g },
      { re: /\bxox[abprs]-[A-Za-z0-9-]{10,}/g },
      { re: /\bAIza[0-9A-Za-z_-]{35}/g },
      { re: /\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*/g },
      { re: /\b(?:Bearer|Basic)\s+([A-Za-z0-9._~+/=-]{16,})/g, group: 1 },
      { re: /\b[a-z][a-z0-9+.-]*:\/\/[^\s:/@]+:([^\s@/]+)@/gi, group: 1 },
      {
        re: /(?:password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|パスワード|暗証番号)["']?\s*[:：=]\s*["']?([^\s"'`,;、。|<>]{4,})/gi,
        group: 1,
      },
    ],
  },
  { key: "email", name: "メール", patterns: [{ re: /[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+/g }] },
  {
    key: "host",
    name: "ホスト",
    patterns: [
      { re: /\\\\[A-Za-z0-9._-]+(?:\\[^\s\\/:*?"<>|、。]+)+/g },
      { re: /\b[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9-]+)*\.(?:local|internal|intra|corp|lan)\b/gi },
    ],
  },
  {
    key: "ip",
    name: "IP",
    patterns: [
      {
        re: /(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.]*\d)/g,
        test: (value) => value.split(".").every((part) => Number(part) <= 255),
      },
      { re: /(?<![\w:])(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}(?![\w:])/gi },
      { re: /(?<![\w:])(?:fe80|fd[0-9a-f]{2}|2[0-9a-f]{3})(?::[0-9a-f]{0,4}){2,7}(?![\w:])/gi, test: (value) => value.includes("::") },
    ],
  },
  {
    key: "card",
    name: "カード",
    patterns: [
      { re: /(?<![\d-])\d{4}([ -]?)\d{4}\1\d{4}\1\d{2,4}(?![\d-])/g, test: (value) => isCard(value.replace(/\D/g, "")) },
      { re: /(?<![\d-])3[47]\d{2}([ -]?)\d{6}\1\d{5}(?![\d-])/g, test: (value) => isCard(value.replace(/\D/g, "")) },
    ],
  },
  {
    key: "mynumber",
    name: "個人番号",
    patterns: [{ re: /(?<![\d-])\d{4}([ -]?)\d{4}\1\d{4}(?![\d-])/g, test: (value) => isMyNumber(value.replace(/\D/g, "")) }],
  },
  {
    key: "phone",
    name: "電話",
    patterns: [
      {
        // 区切りのあるもの（市外局番・携帯・フリーダイヤル・かっこ書き）。数字は 10〜11 桁
        re: /(?<![\d-])(?:\+81[ -]?\(?0?\)?|0)\d{1,4}[-(（ ]\d{1,4}[-)） ]\d{3,4}(?![\d-])/g,
        test: (value) => {
          const digits = value.replace(/^\+81[ -]?(?:\(0\))?/, "0").replace(/\D/g, "");
          return digits.length === 10 || digits.length === 11;
        },
      },
      { re: /(?<![\d.-])0[5789]0\d{8}(?![\d.-])/g },
    ],
  },
  {
    key: "address",
    name: "住所",
    patterns: [
      { re: /〒\s*\d{3}-?\d{4}/g },
      { re: new RegExp(`(?:${PREFECTURES})[^\\s、。,|「」（）()<>]{1,12}?[市区町村郡][^\\s、。,|「」（）()<>]*[0-9０-９一二三四五六七八九十][0-9０-９一二三四五六七八九十丁目番地号の-]*`, "g") },
    ],
  },
];

const listOf = (source) =>
  String(source || "")
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line && !line.startsWith("#"));

const escapeRegExp = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** 見つけたもの: { start, end, value, key, name, to? }。重なりは無く、前から並ぶ */
function detect(text, options) {
  const allow = listOf(options.allow);
  const found = [];
  const add = (start, value, rest) => {
    const end = start + value.length;
    if (allow.some((word) => value.includes(word))) return;
    if (found.some((other) => start < other.end && end > other.start)) return;
    found.push({ start, end, value, ...rest });
  };
  // 決めた語がいちばん強い（長い語から）
  const words = listOf(options.words).map((line) => {
    const at = line.indexOf("=>");
    return at < 0 ? { from: line } : { from: line.slice(0, at).trim(), to: line.slice(at + 2).trim() };
  });
  for (const word of words.filter((w) => w.from).sort((a, b) => b.from.length - a.from.length)) {
    for (const match of text.matchAll(new RegExp(escapeRegExp(word.from), "g"))) {
      add(match.index, match[0], { key: "words", name: "語", to: word.to || undefined });
    }
  }
  for (const rule of RULES) {
    if (options[rule.key] === false) continue;
    for (const { re, group, test } of rule.patterns) {
      for (const match of text.matchAll(re)) {
        const value = group ? match[group] : match[0];
        // もうマスクしたもの
        if (/^(?:\[[^\]]*\]?|●+|\*+)$/.test(value)) continue;
        if (test && !test(value)) continue;
        const inside = group ? match[0].lastIndexOf(value) : 0;
        add(match.index + inside, value, { key: rule.key, name: rule.name });
      }
    }
  }
  return found.sort((a, b) => a.start - b.start);
}

// 仮名 → 元の値（アプリが動いている間だけ覚える。保存しない）
const originals = new Map();
const aliases = new Map();

function aliasOf(text, entry) {
  const key = `${entry.name}\n${entry.value}`;
  if (aliases.has(key)) return aliases.get(key);
  // 文書にもともとある字（前に伏せたもの）とは重ねない
  for (let n = 1; ; n++) {
    const alias = `[${entry.name}${n}]`;
    if (!originals.has(alias) && !text.includes(alias)) {
      originals.set(alias, entry.value);
      aliases.set(key, alias);
      return alias;
    }
  }
}

function replacement(text, entry, style) {
  if (entry.to) return entry.to;
  if (style.startsWith("種類")) return `[${entry.name}]`;
  if (style.startsWith("伏せ字")) return "●●●●";
  return aliasOf(text, entry);
}

function mask(text, found, options) {
  const style = String(options.style || "仮名");
  let out = "";
  let at = 0;
  for (const entry of found) {
    out += text.slice(at, entry.start) + replacement(text, entry, style);
    at = entry.end;
  }
  return out + text.slice(at);
}

const summary = (found) => {
  const counts = new Map();
  for (const entry of found) counts.set(entry.name, (counts.get(entry.name) || 0) + 1);
  return [...counts].map(([name, count]) => `${name} ${count} 件`).join("・");
};

/** パネルに出す形。**秘密そのものは出さない**（画面の共有や写真に写るため、頭の数字だけ） */
function shown(entry) {
  const one = entry.value.replace(/\s+/g, " ");
  if (entry.key === "secret" || entry.key === "card" || entry.key === "mynumber") return `${one.slice(0, 4)}…（${one.length} 文字）`;
  return one.length > 40 ? one.slice(0, 40) + "…" : one;
}

host.commands.register("tools.redact.check", () => {
  const text = host.document.getText();
  const found = detect(text, host.settings.all());
  if (found.length === 0) {
    host.ui.notify("機密情報は見つかりませんでした（検出できない種類もあります。渡す前に目で確認してください）");
    return;
  }
  const items = [
    { type: "text", text: summary(found) },
    { type: "button", label: `${found.length} 件をすべてマスク`, command: "tools.redact.mask" },
  ];
  const kinds = new Map(found.map((entry) => [entry.key, entry.name]));
  if (kinds.size > 1) {
    for (const [key, name] of kinds) {
      items.push({ type: "button", label: `「${name}」だけをマスク`, command: "tools.redact.mask", args: { key } });
    }
  }
  items.push({ type: "separator" });
  let line = 1;
  let start = 0;
  let at = 0;
  for (const entry of found.slice(0, LIST_MAX)) {
    for (; at < entry.start; at++) {
      if (text[at] === "\n") {
        line++;
        start = at + 1;
      }
    }
    items.push({
      type: "link",
      text: `${line} 行目  ${entry.name}: ${shown(entry)}`,
      line,
      column: entry.start - start + 1,
      length: entry.value.split("\n")[0].length,
    });
  }
  if (found.length > LIST_MAX) items.push({ type: "text", text: `ほか ${found.length - LIST_MAX} 件` });
  items.push({ type: "text", text: "検出できない種類もあります。渡す前に目で確認してください" });
  host.ui.showPanel({ title: `機密情報の検出（${found.length} 件）`, items });
});

host.commands.register("tools.redact.mask", (args) => {
  const options = host.settings.all();
  const text = host.document.getText();
  const found = detect(text, options).filter((entry) => !args || entry.key === args.key);
  if (found.length === 0) {
    host.ui.notify("マスクするものはありません");
    return;
  }
  host.document.setText(mask(text, found, options));
  host.ui.notify(
    `${summary(found)} をマスクしました。元のファイルを残すには、上書きせずに名前を付けて保存してください（「元に戻す」で戻せます）`
  );
});

host.commands.register("tools.redact.selection", () => {
  const options = host.settings.all();
  const selection = host.document.getSelection();
  if (!selection) {
    host.ui.notify("マスクする範囲を選んでください");
    return;
  }
  const found = detect(selection, options);
  if (found.length === 0) {
    host.ui.notify("選択範囲に機密情報は見つかりませんでした");
    return;
  }
  // 仮名が文書のほかの所と重ならないよう、番号は文書全体を見て決める
  const text = host.document.getText();
  if (String(options.style || "仮名").startsWith("仮名")) {
    for (const entry of found) if (!entry.to) aliasOf(text, entry);
  }
  host.document.replaceSelection(mask(selection, found, options));
  host.ui.notify(`${summary(found)} をマスクしました`);
});

host.commands.register("tools.redact.restore", () => {
  const text = host.document.getText();
  let count = 0;
  const restored = text.replace(/\[[^\[\]\s]{1,12}\d+\]/g, (alias) => {
    if (!originals.has(alias)) return alias;
    count++;
    return originals.get(alias);
  });
  if (count === 0) {
    host.ui.notify("元に戻せる仮名がありません（戻せるのは、アプリを起動してからマスクしたものだけです）");
    return;
  }
  host.document.setText(restored);
  host.ui.notify(`${count} か所を元の値に戻しました`);
});
