// 図表番号と相互参照。
//
// 目印は HTML のコメントなので、ほかの Markdown の表示でも見えない:
//   見出し: 図 1 全体の構成 <!-- fig:arch -->
//   参照:   図 1<!-- @fig:arch --> を参照
// 種類は fig（図）・tbl（表）・lst（コード）・eq（式）。番号は「番号と参照を更新する」が書き直す。

const KINDS = ["fig", "tbl", "lst", "eq"];
const LIST_OPEN = "<!-- figure-list -->";
const LIST_CLOSE = "<!-- /figure-list -->";

const escapeRegExp = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const NUMBER = "[0-9?]+(?:-[0-9?]+)?";

function readOptions() {
  const all = host.settings.all();
  const names = {};
  for (const kind of KINDS) names[kind] = all[kind] || { fig: "図", tbl: "表", lst: "リスト", eq: "式" }[kind];
  return {
    names,
    perChapter: String(all.numbering || "").startsWith("章ごと"),
    chapter: all.chapter || "自動",
    separator: all.separator === undefined || all.separator === "" ? " " : all.separator,
  };
}

/** 行を読み、コードブロックの中かを付ける（改行の CR は外して覚える） */
function readLines(text) {
  let fence = null;
  return text.split("\n").map((raw) => {
    const cr = raw.endsWith("\r") ? "\r" : "";
    const line = cr ? raw.slice(0, -1) : raw;
    const mark = line.match(/^\s*(?:>\s*)*(`{3,}|~{3,})/);
    let code = fence !== null;
    if (fence) {
      if (mark && mark[1][0] === fence[0] && mark[1].length >= fence.length) fence = null;
    } else if (mark) {
      fence = mark[1];
      code = true;
    }
    return { text: line, cr, code };
  });
}

const joinLines = (lines) => lines.map((line) => line.text + line.cr).join("\n");

function chapterLevel(lines, options) {
  if (options.chapter === "見出し 1") return 1;
  if (options.chapter === "見出し 2") return 2;
  return lines.filter((line) => !line.code && /^#\s/.test(line.text)).length >= 2 ? 1 : 2;
}

/** 番号と参照を付け直す。{ text, captions, problems, changed } */
function number(text, options) {
  const lines = readLines(text);
  const level = chapterLevel(lines, options);
  const captions = [];
  const problems = [];
  const byId = new Map();
  const counts = {};
  let chapter = 0;
  const captionMark = /^(.*?)\s*<!--\s*(fig|tbl|lst|eq):([\w-]+)\s*-->\s*$/;

  lines.forEach((line, index) => {
    if (line.code) return;
    const heading = line.text.match(/^(#{1,6})\s/);
    if (heading && heading[1].length === level) {
      chapter++;
      for (const kind of KINDS) counts[kind] = 0;
    }
    const match = line.text.match(captionMark);
    if (!match) return;
    const [, body, kind, id] = match;
    counts[kind] = (counts[kind] || 0) + 1;
    if (!options.perChapter) counts[kind + "*"] = (counts[kind + "*"] || 0) + 1;
    const shown = options.perChapter ? `${chapter}-${counts[kind]}` : String(counts[kind + "*"]);
    const name = options.names[kind];
    const parts = body.match(
      new RegExp(`^(\\s*(?:>\\s*)*)(\\*\\*|__|\\*|_)?(?:${escapeRegExp(name)}\\s*${NUMBER}[\\s:：.．]*)?(.*)$`)
    );
    const emphasis = parts[2] || "";
    const title = parts[3].trim();
    const bare = emphasis && title.endsWith(emphasis) ? title.slice(0, -emphasis.length) : title;
    const close = emphasis && bare !== title ? emphasis : "";
    const label = `${name} ${shown}`;
    line.text = `${parts[1]}${emphasis}${label}${bare ? options.separator + bare : ""}${close} <!-- ${kind}:${id} -->`;
    const caption = { kind, id, label, title: bare, line: index + 1, used: 0 };
    const key = `${kind}:${id}`;
    if (byId.has(key)) problems.push({ line: index + 1, text: `${label}: ID「${key}」が重なっています` });
    else byId.set(key, caption);
    captions.push(caption);
    if (!bare) problems.push({ line: index + 1, text: `${label}: タイトルがありません` });
  });

  // 参照（目印の直前にある古い番号ごと置き換える）
  const names = KINDS.map((kind) => escapeRegExp(options.names[kind])).join("|");
  const reference = new RegExp(`(?:(?:${names})\\s*${NUMBER})?<!--\\s*@(fig|tbl|lst|eq):([\\w-]+)\\s*-->`, "g");
  lines.forEach((line, index) => {
    if (line.code) return;
    line.text = line.text.replace(reference, (_, kind, id) => {
      const caption = byId.get(`${kind}:${id}`);
      if (caption) caption.used++;
      else problems.push({ line: index + 1, text: `参照先がありません: ${kind}:${id}` });
      return `${caption ? caption.label : `${options.names[kind]} ?`}<!-- @${kind}:${id} -->`;
    });
  });
  for (const caption of captions) {
    if (caption.used === 0) {
      problems.push({ line: caption.line, text: `${caption.label} ${caption.title}: 本文から参照されていません` });
    }
  }

  // 一覧
  const open = lines.findIndex((line) => !line.code && line.text.trim() === LIST_OPEN);
  const close = lines.findIndex((line, index) => index > open && !line.code && line.text.trim() === LIST_CLOSE);
  let shift = 0;
  if (open >= 0 && close > open) {
    const listed = captions.map((caption) => ({
      text: `- ${caption.label}${caption.title ? options.separator + caption.title : ""}`,
      cr: lines[open].cr,
      code: false,
    }));
    shift = listed.length - (close - open - 1);
    lines.splice(open + 1, close - open - 1, ...listed);
    for (const entry of [...captions, ...problems]) if (entry.line > open + 1) entry.line += shift;
  }
  const result = joinLines(lines);
  problems.sort((a, b) => a.line - b.line);
  return { text: result, captions, problems, changed: result !== text };
}

/** 見出しの無い画像と表を探す。{ kind, line, end, alt } */
function findBare(text) {
  const lines = readLines(text);
  const marked = (index, kind) =>
    index >= 0 && index < lines.length && new RegExp(`<!--\\s*${kind}:[\\w-]+\\s*-->\\s*$`).test(lines[index].text);
  // すぐ隣か、空行を 1 つ挟んだ所の見出しを、その図表のものとみなす
  const near = (from, step, kind) =>
    marked(from, kind) || (lines[from] && lines[from].text.trim() === "" && marked(from + step, kind));
  const out = [];
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].code) continue;
    const image = lines[i].text.match(/^\s*!\[([^\]]*)\]\([^)]*\)\s*$/);
    if (image) {
      if (!near(i + 1, 1, "fig") && !near(i - 1, -1, "fig")) out.push({ kind: "fig", line: i, end: i, alt: image[1] });
      continue;
    }
    const rule = lines[i + 1];
    if (/\|/.test(lines[i].text) && rule && !rule.code && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(rule.text) && /\|/.test(rule.text)) {
      let end = i + 1;
      while (end + 1 < lines.length && !lines[end + 1].code && /\|/.test(lines[end + 1].text)) end++;
      if (!near(i - 1, -1, "tbl") && !near(end + 1, 1, "tbl")) out.push({ kind: "tbl", line: i, end, alt: "" });
      i = end;
    }
  }
  return out;
}

/** まだ使っていない ID */
function freshId(text, kind, taken) {
  for (let n = 1; ; n++) {
    const id = `${kind}${n}`;
    if (!taken.has(id) && !new RegExp(`<!--\\s*@?${kind}:${id}\\s*-->`).test(text)) {
      taken.add(id);
      return id;
    }
  }
}

function showProblems(result, note) {
  const items = [{ type: "text", text: note }];
  const bare = findBare(result.text);
  for (const problem of result.problems.slice(0, 120)) {
    items.push({ type: "link", text: `${problem.line} 行目  ${problem.text}`, line: problem.line });
  }
  for (const found of bare.slice(0, 120)) {
    const what = found.kind === "fig" ? "画像" : "表";
    items.push({ type: "link", text: `${found.line + 1} 行目  見出しの無い${what}です`, line: found.line + 1 });
  }
  if (bare.length > 0) {
    items.push({ type: "separator" });
    items.push({ type: "button", label: `見出しの無い ${bare.length} 個に見出しを付ける`, command: "tools.figure-number.auto" });
  }
  if (result.problems.length + bare.length === 0) items.push({ type: "text", text: "問題はありません" });
  host.ui.showPanel({ title: "図表番号", items });
}

host.commands.register("tools.figure-number.update", () => {
  const result = number(host.document.getText(), readOptions());
  if (result.captions.length === 0 && result.problems.length === 0) {
    host.ui.notify("図表の見出しがありません。「図表の見出しを挿入…」か「見出しの無い図と表に見出しを付ける」で付けられます");
    return;
  }
  if (result.changed) host.document.setText(result.text);
  const note = `図表 ${result.captions.length} 個の番号を${result.changed ? "更新しました" : "確認しました（変更なし）"}`;
  if (result.problems.length > 0) showProblems(result, note);
  else host.ui.notify(note);
});

host.commands.register("tools.figure-number.check", () => {
  const result = number(host.document.getText(), readOptions());
  showProblems(result, result.changed ? "番号が古くなっています。「番号と参照を更新する」で直せます" : "番号は最新です");
});

host.commands.register("tools.figure-number.caption", (values) => {
  const options = readOptions();
  const choices = KINDS.map((kind) => options.names[kind]);
  if (!values) {
    host.ui.showForm({
      title: "図表の見出しを挿入",
      submit: "挿入",
      command: "tools.figure-number.caption",
      fields: [
        { key: "kind", title: "種類", type: "select", options: [...new Set(choices)] },
        { key: "title", title: "タイトル" },
        { key: "id", title: "ID（省略可）", description: "参照に使う名前。英数字・ハイフン・アンダースコア。省略すると自動で付けます" },
      ],
    });
    return;
  }
  const kind = KINDS[choices.indexOf(values.kind)] || "fig";
  const text = host.document.getText();
  const id = (values.id || "").trim() || freshId(text, kind, new Set());
  if (!/^[\w-]+$/.test(id)) throw new Error("ID には英数字・ハイフン・アンダースコアだけを使ってください");
  if (new RegExp(`<!--\\s*${kind}:${id}\\s*-->`).test(text)) throw new Error(`ID「${id}」はすでに使われています`);
  const lines = text.split("\n");
  const at = host.document.getCaret().line - 1;
  const cr = lines[0].endsWith("\r") ? "\r" : "";
  const caption = `${options.names[kind]} 0${options.separator}${values.title.trim()} <!-- ${kind}:${id} -->${cr}`;
  // 空行ならそこへ、文字のある行ならその下に段落を分けて入れる
  const empty = lines[at].trim() === "";
  if (empty) lines[at] = caption;
  else lines.splice(at + 1, 0, cr, caption);
  const result = number(lines.join("\n"), options);
  host.document.setText(result.text);
  const added = result.captions.find((entry) => entry.kind === kind && entry.id === id);
  host.editor.revealLine(added ? added.line : at + 1);
});

host.commands.register("tools.figure-number.reference", (values) => {
  const options = readOptions();
  const text = host.document.getText();
  const captions = number(text, options).captions;
  const labelOf = (caption) => `${caption.label} ${caption.title}（${caption.kind}:${caption.id}）`;
  if (captions.length === 0) {
    host.ui.notify("参照できる図表がありません。先に図表の見出しを付けてください");
    return;
  }
  if (!values) {
    host.ui.showForm({
      title: "図表への参照を挿入",
      submit: "挿入",
      command: "tools.figure-number.reference",
      fields: [{ key: "target", title: "参照する図表", type: "select", options: [...new Set(captions.map(labelOf))] }],
    });
    return;
  }
  const caption = captions.find((entry) => labelOf(entry) === values.target);
  if (!caption) throw new Error("選んだ図表が見つかりません");
  host.document.insert(`${caption.label}<!-- @${caption.kind}:${caption.id} -->`);
});

host.commands.register("tools.figure-number.auto", () => {
  const options = readOptions();
  const text = host.document.getText();
  const bare = findBare(text);
  if (bare.length === 0) {
    host.ui.notify("見出しの無い図と表はありません");
    return;
  }
  const lines = text.split("\n");
  const cr = lines[0].endsWith("\r") ? "\r" : "";
  const taken = new Set();
  const added = bare.map((found) => ({ ...found, id: freshId(text, found.kind, taken) }));
  // 後ろから入れる（前の行の番号をずらさない）。図は下、表は上に付ける
  for (const found of [...added].reverse()) {
    const caption = `${options.names[found.kind]} 0${found.alt ? options.separator + found.alt : ""} <!-- ${found.kind}:${found.id} -->${cr}`;
    if (found.kind === "fig") lines.splice(found.end + 1, 0, cr, caption);
    else lines.splice(found.line, 0, caption, cr);
  }
  const result = number(lines.join("\n"), options);
  host.document.setText(result.text);
  showProblems(result, `${added.length} 個に見出しを付けました（「元に戻す」で戻せます）`);
});

host.commands.register("tools.figure-number.list", () => {
  const options = readOptions();
  let text = host.document.getText();
  if (!text.includes(LIST_OPEN)) {
    const lines = text.split("\n");
    const at = host.document.getCaret().line - 1;
    const cr = lines[0].endsWith("\r") ? "\r" : "";
    const block = [LIST_OPEN + cr, LIST_CLOSE + cr];
    if (lines[at].trim() === "") lines.splice(at, 1, ...block);
    else lines.splice(at + 1, 0, cr, ...block);
    text = lines.join("\n");
  }
  const result = number(text, options);
  host.document.setText(result.text);
  host.ui.notify(`図表の一覧（${result.captions.length} 件）を更新しました`);
});
