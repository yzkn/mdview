// 見本のプラグイン（言語ごとの簡易 linter）。使える API は ../mdview-plugin.d.ts と doc/プラグインの作り方.md を参照。
// @ts-check
/// <reference path="../mdview-plugin.d.ts" />
//
// 文書の Markdown と、コードブロック（```python など）を言語ごとに検査し、結果をパネルに出す。
// .py・.json などの Markdown でないファイルを開いているときは、文書全体をその言語として検査する。
// 外部のプログラムは使わない（JavaScript の処理系の中だけで動く簡易版）。本物の linter を使う見本は ../lint-external。
//
// 言語を足すには、LINTERS に「名前: { label, aliases, extensions, lint(code, context) }」を 1 つ足す。
// lint は { line, severity, rule, message } の並びを返す（line はコードの 1 始まりの行）。

const ID = "sample.lint.";
const ERROR = "誤り";
const WARN = "注意";
const INFO = "参考";
const PANEL_LIMIT = 90;

// ================================================================ 共通の道具

/** 文字の位置 → 1 始まりの行 */
function lineIndex(text) {
  const starts = [0];
  for (let i = 0; i < text.length; i++) if (text[i] === "\n") starts.push(i + 1);
  return (offset) => {
    let lo = 0;
    let hi = starts.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (starts[mid] <= offset) lo = mid;
      else hi = mid - 1;
    }
    return lo + 1;
  };
}

/** 問題を 1 件作る */
const issue = (line, severity, rule, message) => ({ line, severity, rule, message });

/** メッセージの中で別の行を指す印（run が文書の行に直す。コードブロックの中の行のままにしない） */
const at = (line) => `{{line:${line}}}`;

/**
 * 文字列とコメントを空白で伏せ（改行は残す）、括弧の対応・閉じていない文字列を調べる。
 * 伏せた文字列は、規則を正規表現で当てるときに使う（文字列の中の == などを拾わない）。
 * @param {string} code
 * @param {{ line?: string[], block?: string[][], nested?: boolean, quotes?: string[], multiline?: string[],
 *           triple?: boolean, escape?: string, wordComment?: boolean }} syntax
 */
function scan(code, syntax) {
  const out = code.split("");
  const issues = [];
  const stack = [];
  const lineOf = lineIndex(code);
  const depthAtLine = [0];
  const pairs = { ")": "(", "]": "[", "}": "{" };
  const blank = (from, to) => {
    for (let k = from; k < to; k++) if (out[k] !== "\n") out[k] = " ";
  };
  const escape = syntax.escape === undefined ? "\\" : syntax.escape;
  let i = 0;
  while (i < code.length) {
    const c = code[i];
    if (c === "\n") {
      depthAtLine.push(stack.length);
      i++;
      continue;
    }
    // 行のコメント
    const lineMark = (syntax.line || []).find((m) => code.startsWith(m, i));
    if (lineMark && (!syntax.wordComment || i === 0 || /\s/.test(code[i - 1]))) {
      const end = code.indexOf("\n", i);
      const stop = end < 0 ? code.length : end;
      blank(i, stop);
      i = stop;
      continue;
    }
    // 囲みのコメント
    const block = (syntax.block || []).find(([open]) => code.startsWith(open, i));
    if (block) {
      const [open, close] = block;
      let depth = 1;
      let j = i + open.length;
      while (j < code.length && depth > 0) {
        if (syntax.nested && code.startsWith(open, j)) {
          depth++;
          j += open.length;
        } else if (code.startsWith(close, j)) {
          depth--;
          j += close.length;
        } else {
          j++;
        }
      }
      if (depth > 0) issues.push(issue(lineOf(i), ERROR, "unclosed-comment", `コメント ${open} が閉じていません`));
      blank(i, j);
      i = j;
      continue;
    }
    // 文字列
    if ((syntax.quotes || []).includes(c)) {
      const triple = syntax.triple && code.startsWith(c + c + c, i);
      const close = triple ? c + c + c : c;
      const multiline = triple || (syntax.multiline || []).includes(c);
      let j = i + close.length;
      let closed = false;
      while (j < code.length) {
        if (escape !== "" && code[j] === escape) {
          j += 2;
          continue;
        }
        if (code.startsWith(close, j)) {
          closed = true;
          j += close.length;
          break;
        }
        if (code[j] === "\n" && !multiline) break;
        j++;
      }
      if (!closed) issues.push(issue(lineOf(i), ERROR, "unclosed-string", `文字列 ${close} が閉じていません`));
      blank(i + close.length, closed ? j - close.length : j);
      i = j;
      continue;
    }
    if (c === "(" || c === "[" || c === "{") {
      stack.push({ c, line: lineOf(i) });
    } else if (c === ")" || c === "]" || c === "}") {
      const top = stack[stack.length - 1];
      if (top && top.c === pairs[c]) {
        stack.pop();
      } else if (top) {
        issues.push(issue(lineOf(i), ERROR, "bracket", `${c} が ${at(top.line)}の ${top.c} と対応しません`));
        stack.pop();
      } else {
        issues.push(issue(lineOf(i), ERROR, "bracket", `${c} に対応する開き括弧がありません`));
      }
    }
    i++;
  }
  for (const open of stack) {
    issues.push(issue(open.line, ERROR, "bracket", `${open.c} が閉じていません`));
  }
  return { masked: out.join(""), issues, depthAtLine };
}

/** 伏せた文字列の各行に正規表現を当てる */
function eachLine(masked, rules, issues) {
  masked.split("\n").forEach((line, index) => {
    for (const [pattern, severity, rule, message] of rules) {
      if (pattern.test(line)) issues.push(issue(index + 1, severity, rule, message));
    }
  });
}

/** どの言語にも当てる規則（行末の空白・字下げのタブと空白の混在・長すぎる行） */
function common(code, issues, options) {
  const max = (options && options.maxLine) || 120;
  code.split("\n").forEach((line, index) => {
    if (/[ \t]+$/.test(line)) issues.push(issue(index + 1, INFO, "trailing-space", "行末に空白があります"));
    const indent = line.match(/^[ \t]*/)[0];
    if (indent.includes(" ") && indent.includes("\t")) {
      issues.push(issue(index + 1, WARN, "mixed-indent", "字下げにタブと空白が混ざっています"));
    }
    if ([...line].length > max) issues.push(issue(index + 1, INFO, "long-line", `${max} 字を超える行です`));
  });
}

// ================================================================ 言語ごとの検査

/** JSON（jsonc ならコメントと末尾のカンマを許す） */
function lintJson(code, context) {
  const issues = [];
  const loose = context.language === "jsonc";
  const lineOf = lineIndex(code);
  let i = 0;
  const fail = (message, rule) => {
    throw { line: lineOf(Math.min(i, code.length - 1)), message, rule: rule || "syntax" };
  };
  const skip = () => {
    for (;;) {
      while (i < code.length && /\s/.test(code[i])) i++;
      if (code.startsWith("//", i) || code.startsWith("/*", i)) {
        if (!loose) fail("JSON にコメントは書けません", "comment");
        const end = code.startsWith("//", i) ? code.indexOf("\n", i) : code.indexOf("*/", i) + 2;
        i = end <= 1 ? code.length : end;
        continue;
      }
      return;
    }
  };
  const string = () => {
    i++;
    while (i < code.length && code[i] !== '"') {
      if (code[i] === "\n") fail("文字列の中で改行しています");
      if (code[i] === "\\") {
        if (!/["\\/bfnrtu]/.test(code[i + 1] || "")) fail(`知らないエスケープ \\${code[i + 1] || ""} です`);
        i++;
      }
      i++;
    }
    if (i >= code.length) fail("文字列が閉じていません");
    i++;
  };
  const value = (depth) => {
    if (depth > 200) fail("入れ子が深すぎます");
    skip();
    const c = code[i];
    if (c === "{") {
      i++;
      const keys = new Set();
      skip();
      if (code[i] === "}") {
        i++;
        return;
      }
      for (;;) {
        skip();
        if (code[i] === "}" && loose) {
          i++;
          return;
        }
        if (code[i] === "'") fail("JSON の文字列は \" で囲みます", "quote");
        if (code[i] !== '"') fail("鍵は \" で囲んだ文字列で書きます", "key");
        const start = i;
        string();
        const key = code.slice(start + 1, i - 1);
        if (keys.has(key)) issues.push(issue(lineOf(start), WARN, "duplicate-key", `鍵 "${key}" が重なっています`));
        keys.add(key);
        skip();
        if (code[i] !== ":") fail("鍵の後に : がありません");
        i++;
        value(depth + 1);
        skip();
        if (code[i] === ",") {
          i++;
          skip();
          if (code[i] === "}" && !loose) fail("} の前に余分なカンマがあります", "trailing-comma");
          continue;
        }
        if (code[i] === "}") {
          i++;
          return;
        }
        fail(", か } がありません");
      }
    }
    if (c === "[") {
      i++;
      skip();
      if (code[i] === "]") {
        i++;
        return;
      }
      for (;;) {
        skip();
        if (code[i] === "]" && loose) {
          i++;
          return;
        }
        value(depth + 1);
        skip();
        if (code[i] === ",") {
          i++;
          skip();
          if (code[i] === "]" && !loose) fail("] の前に余分なカンマがあります", "trailing-comma");
          continue;
        }
        if (code[i] === "]") {
          i++;
          return;
        }
        fail(", か ] がありません");
      }
    }
    if (c === '"') return string();
    if (c === "'") fail("JSON の文字列は \" で囲みます", "quote");
    const literal = code.slice(i).match(/^(?:true|false|null|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?)/);
    if (literal) {
      i += literal[0].length;
      return;
    }
    if (i >= code.length) fail("値がありません");
    fail(`読めない値です（${code.slice(i, i + 10).split("\n")[0]}…）`);
  };
  try {
    value(0);
    skip();
    if (i < code.length) fail("値の後ろに余分なものがあります");
  } catch (error) {
    if (error && typeof error === "object" && "line" in error) {
      issues.push(issue(error.line, ERROR, error.rule, error.message));
    } else {
      throw error;
    }
  }
  return issues;
}

/** YAML（よくある書き損じだけ） */
function lintYaml(code) {
  const issues = [];
  common(code, issues);
  /** @type {{ indent: number, keys: Set<string> }[]} */
  let stack = [];
  let blockIndent = -1;
  code.split("\n").forEach((raw, index) => {
    const n = index + 1;
    const indent = raw.match(/^ */)[0].length;
    // | と > の中身は飛ばす
    if (blockIndent >= 0) {
      if (raw.trim() === "" || indent > blockIndent) return;
      blockIndent = -1;
    }
    if (/^\t+/.test(raw) || /^ *\t/.test(raw)) {
      issues.push(issue(n, ERROR, "tab-indent", "YAML の字下げにタブは使えません"));
      return;
    }
    const line = raw.replace(/\s+#.*$/, "");
    if (line.trim() === "" || line.trim().startsWith("#")) return;
    if (/^(---|\.\.\.)\s*$/.test(line)) {
      stack = [];
      return;
    }
    const match = line.match(/^( *)(- +)?("[^"]*"|'[^']*'|[^\s#'"\-?][^:#]*?|-[^\s][^:#]*?)\s*:(\s|$)(.*)$/);
    if (!match) {
      if (/^ *(- +)?[A-Za-z_][\w.-]*:[^\s/:]/.test(line) && !/^ *(- +)?\w+:\/\//.test(line)) {
        issues.push(issue(n, WARN, "colon-space", "「鍵:値」の : の後に空白がありません（ひと続きの文字列として読まれます）"));
      }
      return;
    }
    const keyIndent = match[1].length + (match[2] ? match[2].length : 0);
    const key = match[3].replace(/^["']|["']$/g, "");
    const rest = match[5].trim();
    while (stack.length > 0 && stack[stack.length - 1].indent > keyIndent) stack.pop();
    if (match[2]) {
      // リストの項目は新しい対応表を始める
      while (stack.length > 0 && stack[stack.length - 1].indent >= keyIndent) stack.pop();
    }
    let top = stack[stack.length - 1];
    if (!top || top.indent < keyIndent) {
      top = { indent: keyIndent, keys: new Set() };
      stack.push(top);
    }
    if (top.keys.has(key)) issues.push(issue(n, ERROR, "duplicate-key", `鍵 ${key} が同じ階層で重なっています`));
    top.keys.add(key);
    if (/^[|>][-+0-9]*$/.test(rest)) blockIndent = indent;
    if (/^(yes|no|on|off|y|n)$/i.test(rest)) {
      issues.push(issue(n, INFO, "truthy", `値 ${rest} は YAML 1.1 では真偽値として読まれます（文字列なら引用符で囲む）`));
    }
    if (/^[@`%]/.test(rest)) issues.push(issue(n, ERROR, "reserved", `値の頭の ${rest[0]} は予約された字です（引用符で囲む）`));
  });
  return issues;
}

/** TOML */
function lintToml(code) {
  const issues = [];
  common(code, issues);
  const tables = new Set();
  let keys = new Set();
  let inString = false;
  let arrayDepth = 0;
  code.split("\n").forEach((raw, index) => {
    const n = index + 1;
    if (inString) {
      if ((raw.match(/"""|'''/g) || []).length % 2 === 1) inString = false;
      return;
    }
    const line = raw.replace(/\s+#.*$/, "").trim();
    if (arrayDepth > 0) {
      arrayDepth += (line.match(/\[/g) || []).length - (line.match(/\]/g) || []).length;
      return;
    }
    if (line === "" || line.startsWith("#")) return;
    const table = line.match(/^\[\[?\s*([^\]]+?)\s*\]\]?$/);
    if (table) {
      const name = table[1];
      if (!line.startsWith("[[")) {
        if (tables.has(name)) issues.push(issue(n, ERROR, "duplicate-table", `表 [${name}] が重なっています`));
        tables.add(name);
      }
      keys = new Set();
      return;
    }
    const pair = line.match(/^("[^"]*"|'[^']*'|[A-Za-z0-9_.-]+)\s*=\s*(.*)$/);
    if (!pair) {
      issues.push(issue(n, ERROR, "syntax", "「鍵 = 値」・[表]・コメントのどれでもない行です"));
      return;
    }
    const key = pair[1].replace(/^["']|["']$/g, "");
    if (keys.has(key)) issues.push(issue(n, ERROR, "duplicate-key", `鍵 ${key} が同じ表で重なっています`));
    keys.add(key);
    const value = pair[2];
    if (value === "") issues.push(issue(n, ERROR, "empty-value", "値がありません"));
    if ((value.match(/"""|'''/g) || []).length % 2 === 1) inString = true;
    else if (/^"[^"]*$/.test(value) || /^'[^']*$/.test(value)) issues.push(issue(n, ERROR, "unclosed-string", "文字列が閉じていません"));
    if (value.startsWith("[")) {
      const depth = (value.match(/\[/g) || []).length - (value.match(/\]/g) || []).length;
      if (depth > 0) arrayDepth = depth;
    }
  });
  return issues;
}

const C_LIKE = { line: ["//"], block: [["/*", "*/"]], quotes: ['"', "'", "`"], multiline: ["`"] };

/** JavaScript・TypeScript */
function lintJavaScript(code, context) {
  const typescript = context.language === "typescript";
  const { masked, issues } = scan(code, C_LIKE);
  common(code, issues);
  eachLine(
    masked,
    [
      [/(^|[^\w$.])var\s+[\w$]/, WARN, "no-var", "var より let・const を使います"],
      [/[^=!<>]==[^=]|!=[^=]/, WARN, "eqeqeq", "== と != は型を変えて比べます（=== と !== を使う）"],
      [/(^|[^\w$.])debugger\b/, WARN, "no-debugger", "debugger が残っています"],
      [/(^|[^\w$.])eval\s*\(/, WARN, "no-eval", "eval は文字列をコードとして動かします"],
      [/\bconsole\.log\s*\(/, INFO, "no-console", "console.log が残っています"],
      [/(^|[^\w$.])with\s*\(/, WARN, "no-with", "with は使いません"],
    ],
    issues
  );
  if (typescript) {
    eachLine(masked, [[/:\s*any\b|<any>|as\s+any\b/, INFO, "no-any", "any は型の確認を止めます"]], issues);
    code.split("\n").forEach((line, index) => {
      if (/\/\/\s*@ts-ignore/.test(line)) issues.push(issue(index + 1, INFO, "ts-ignore", "@ts-ignore より @ts-expect-error を使います"));
    });
  } else if (!/^\s*(import|export)\b/m.test(masked) && !issues.some((x) => x.severity === ERROR)) {
    // 構文の確認（動かさずに組み立てるだけ）。import・export のあるモジュールは飛ばす
    try {
      new Function(code);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      const at = message.match(/line (\d+)/);
      issues.push(issue(at ? Number(at[1]) : 1, ERROR, "syntax", `構文を読めません（${message}）`));
    }
  }
  return issues;
}

/** Python */
function lintPython(code) {
  const { masked, issues, depthAtLine } = scan(code, {
    line: ["#"],
    quotes: ['"', "'"],
    triple: true,
  });
  common(code, issues, { maxLine: 100 });
  const lines = masked.split("\n");
  lines.forEach((line, index) => {
    const n = index + 1;
    const raw = code.split("\n")[index] || "";
    const indent = raw.match(/^[ \t]*/)[0];
    const continued = index > 0 && /\\\s*$/.test(lines[index - 1]);
    if (line.trim() !== "" && depthAtLine[index] === 0 && !continued) {
      if (indent.includes("\t")) issues.push(issue(n, WARN, "tab-indent", "字下げは空白 4 つにします（PEP 8）"));
      else if (indent.length % 4 !== 0) issues.push(issue(n, WARN, "indent", "字下げが 4 の倍数ではありません"));
    }
  });
  eachLine(
    masked,
    [
      [/^\s*except\s*:/, WARN, "bare-except", "except: はすべての例外（KeyboardInterrupt も）を捕まえます"],
      [/^\s*except\s+[\w.]+\s*,\s*\w+\s*:/, ERROR, "py2-except", "except X, e: は Python 3 では書けません（except X as e:）"],
      [/[=!]=\s*None\b/, WARN, "none-compare", "None とは is・is not で比べます"],
      [/[=!]=\s*(True|False)\b/, INFO, "bool-compare", "True・False と == で比べなくても書けます"],
      [/^\s*print\s+[^\s(=.,)]/, ERROR, "py2-print", "print 文は Python 3 では書けません（print(...)）"],
      [/^\s*def\s+\w+\s*\(.*=\s*(\[\s*\]|\{\s*\}|list\(\)|dict\(\)|set\(\))/, WARN, "mutable-default", "変わる値（[]・{}）を引数の既定値にすると、呼び出しをまたいで共有されます"],
      [/^\s*from\s+\S+\s+import\s+\*/, INFO, "wildcard-import", "import * はどこから来た名前か分からなくします"],
      [/\bis\s+(not\s+)?(-?\d|["'])/, WARN, "is-literal", "数や文字列とは is ではなく == で比べます"],
      [/\btype\s*\([^)]*\)\s*==/, INFO, "type-compare", "型の比較は isinstance を使います"],
      [/^\s*import\s+\w+\s*,/, INFO, "multiple-imports", "import は 1 行に 1 つにします"],
    ],
    issues
  );
  return issues;
}

/** シェル（sh・bash） */
function lintShell(code, context) {
  // ヒアドキュメントの中身は検査しない（伏せる）
  const lines = code.split("\n");
  let terminator = null;
  const visible = lines.map((line) => {
    if (terminator !== null) {
      if (line.trim() === terminator) terminator = null;
      return "";
    }
    const here = line.match(/<<-?\s*['"]?(\w+)['"]?/);
    if (here) terminator = here[1];
    return line;
  });
  const { masked, issues } = scan(visible.join("\n"), {
    line: ["#"],
    wordComment: true,
    quotes: ['"', "'", "`"],
    multiline: ['"', "'", "`"],
  });
  common(code, issues);
  if (code.includes("\r")) issues.push(issue(1, ERROR, "crlf", "改行が CRLF です（シェルは \\r を字として読み、落ちます）"));
  if (context.wholeFile && !code.startsWith("#!")) issues.push(issue(1, INFO, "shebang", "1 行目に #!/bin/sh などがありません"));
  eachLine(
    masked,
    [
      [/`/, INFO, "backtick", "`...` より $(...) を使います（入れ子にできる）"],
      [/^\s*cd\s+[^|&;]+$/, WARN, "cd-exit", "cd が失敗しても続きます（cd ... || exit）"],
      [/(^|[^[])\[\s[^\]]*\$\{?\w+/, WARN, "unquoted-test", "[ ] の中の変数は \"$var\" と囲みます（空のとき壊れる）"],
      [/(^|[^[])\[\s[^\]]*\s==\s/, WARN, "test-eq", "[ ] の比較は = です（== は bash の [[ ]]）"],
      [/\brm\s+-\w*[rR]\w*\s+[^|;&]*\$\{?\w+\}?\//, WARN, "rm-var", "rm -r \"$VAR/\" は VAR が空だと / を指します（${VAR:?} を使う）"],
      [/\becho\s+-e\b/, INFO, "echo-e", "echo -e は sh によって動きが違います（printf を使う）"],
      [/\bsudo\b/, INFO, "sudo", "スクリプトの中の sudo は、パスワードを聞いて止まることがあります"],
    ],
    issues
  );
  return issues;
}

const PS_ALIASES = new Set([
  "%", "?", "gci", "ls", "dir", "cat", "gc", "echo", "cls", "cp", "copy", "mv", "move", "rm", "del", "erase", "rd",
  "ps", "kill", "sleep", "iex", "where", "foreach", "select", "sort", "ft", "fl", "gm", "ni", "ri", "sc", "curl", "wget",
]);

/** PowerShell */
function lintPowerShell(code) {
  const { masked, issues } = scan(code, {
    line: ["#"],
    block: [["<#", "#>"]],
    quotes: ['"', "'"],
    multiline: ['"', "'"],
    escape: "`",
  });
  common(code, issues);
  masked.split("\n").forEach((line, index) => {
    const n = index + 1;
    const commands = line.match(/(^|[|;{(])\s*([A-Za-z]+|%|\?)(?=\s|$)/g) || [];
    for (const found of commands) {
      const name = found.replace(/^[|;{(]?\s*/, "").toLowerCase();
      if (PS_ALIASES.has(name)) issues.push(issue(n, WARN, "alias", `${name} は別名です（スクリプトでは正式な名前を書く）`));
    }
  });
  eachLine(
    masked,
    [
      [/\bWrite-Host\b/i, INFO, "write-host", "Write-Host の出力はパイプに流れません（Write-Output を使う）"],
      [/\bInvoke-Expression\b/i, WARN, "invoke-expression", "Invoke-Expression は文字列をコードとして動かします"],
      [/-(eq|ne)\s+\$null\b/i, WARN, "null-compare", "$null は左に書きます（$null -eq $x。配列のとき結果が変わる）"],
      [/-AsPlainText\b/i, WARN, "plain-text", "-AsPlainText はパスワードを平文で扱います"],
      [/\$global:/i, INFO, "global", "グローバル変数は避けます"],
    ],
    issues
  );
  return issues;
}

/** SQL */
function lintSql(code) {
  const { masked, issues } = scan(code, {
    line: ["--"],
    block: [["/*", "*/"]],
    quotes: ["'", '"'],
    multiline: ["'"],
    escape: "",
  });
  common(code, issues);
  const lineOf = lineIndex(masked);
  let start = 0;
  for (const statement of masked.split(";")) {
    const lead = statement.search(/\S/);
    if (lead >= 0) {
      const line = lineOf(start + lead);
      const body = statement.replace(/\s+/g, " ").trim();
      if (/^delete\s+from\b/i.test(body) && !/\bwhere\b/i.test(body)) {
        issues.push(issue(line, WARN, "delete-without-where", "WHERE の無い DELETE は、表の行をすべて消します"));
      }
      if (/^update\b/i.test(body) && !/\bwhere\b/i.test(body)) {
        issues.push(issue(line, WARN, "update-without-where", "WHERE の無い UPDATE は、表の行をすべて変えます"));
      }
    }
    start += statement.length + 1;
  }
  eachLine(
    masked,
    [
      [/\bselect\s+\*/i, INFO, "select-star", "SELECT * は列が増えると結果が変わります"],
      [/(=|<>|!=)\s*null\b/i, WARN, "null-compare", "NULL とは IS NULL・IS NOT NULL で比べます（= NULL は真にならない）"],
      [/\bnot\s+in\s*\(\s*select\b/i, INFO, "not-in-subquery", "NOT IN (SELECT ...) は NULL があると何も返しません（NOT EXISTS を使う）"],
    ],
    issues
  );
  return issues;
}

/** CSS・SCSS・Less */
function lintCss(code, context) {
  const syntax = context.language === "css"
    ? { block: [["/*", "*/"]], quotes: ['"', "'"] }
    : { line: ["//"], block: [["/*", "*/"]], quotes: ['"', "'"] };
  const { masked, issues } = scan(code, syntax);
  common(code, issues);
  const lineOf = lineIndex(masked);
  const blockPattern = /\{([^{}]*)\}/g;
  let match;
  while ((match = blockPattern.exec(masked)) !== null) {
    const body = match[1];
    const base = match.index + 1;
    if (body.trim() === "") {
      issues.push(issue(lineOf(match.index), WARN, "empty-rule", "中身の無い規則です"));
      continue;
    }
    const seen = new Map();
    let offset = 0;
    for (const part of body.split(";")) {
      const declaration = part.match(/^\s*([a-zA-Z-]+)\s*:\s*([\s\S]*)$/);
      if (declaration) {
        const at = base + offset + part.search(/\S/);
        const property = declaration[1].toLowerCase();
        const value = declaration[2];
        if (/\n\s*[a-zA-Z-]+\s*:/.test(value)) {
          issues.push(issue(lineOf(at), ERROR, "missing-semicolon", `${property} の値の後に ; がありません`));
        }
        for (const hex of value.match(/#[0-9a-zA-Z]+\b/g) || []) {
          if (!/^#([0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(hex)) {
            issues.push(issue(lineOf(at), ERROR, "color", `色 ${hex} の書き方が違います（#rgb・#rrggbb など）`));
          }
        }
        if (seen.has(property) && !property.startsWith("-")) {
          issues.push(issue(lineOf(at), INFO, "duplicate-property", `${property} が同じ規則に 2 回あります（後のものが勝つ）`));
        }
        seen.set(property, true);
      }
      offset += part.length + 1;
    }
  }
  eachLine(masked, [[/!important/, INFO, "important", "!important は後から上書きしにくくします"]], issues);
  return issues;
}

const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr", "param"]);
const OPTIONAL_CLOSE = new Set(["li", "p", "td", "th", "tr", "thead", "tbody", "tfoot", "option", "optgroup", "dt", "dd", "colgroup", "rt", "rp", "html", "head", "body"]);

/** HTML・XML・SVG */
function lintMarkup(code, context) {
  const xml = context.language !== "html";
  const issues = [];
  common(code, issues);
  // コメント・CDATA・script と style の中身は見ない
  const blank = (text) => text.replace(/[^\n]/g, " ");
  let masked = code
    .replace(/<!--[\s\S]*?-->/g, blank)
    .replace(/<!\[CDATA\[[\s\S]*?\]\]>/g, blank);
  if (!xml) masked = masked.replace(/(<(script|style)\b[^>]*>)([\s\S]*?)(<\/\2>)/gi, (_, open, _name, body, close) => open + blank(body) + close);
  if (/<!--/.test(masked)) issues.push(issue(lineIndex(masked)(masked.indexOf("<!--")), ERROR, "unclosed-comment", "コメント <!-- が閉じていません"));
  const lineOf = lineIndex(masked);
  const stack = [];
  const ids = new Map();
  const tag = /<(\/?)([A-Za-z][\w:.-]*)((?:\s+[^\s=>\/]+(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+))?)*)\s*(\/?)>/g;
  let match;
  while ((match = tag.exec(masked)) !== null) {
    const [, closing, rawName, attributes, selfClosing] = match;
    const name = xml ? rawName : rawName.toLowerCase();
    const line = lineOf(match.index);
    if (!closing) {
      const id = attributes.match(/\sid\s*=\s*["']?([^"'\s>]+)/);
      if (id) {
        if (ids.has(id[1])) issues.push(issue(line, WARN, "duplicate-id", `id="${id[1]}" が ${at(ids.get(id[1]))}と重なっています`));
        else ids.set(id[1], line);
      }
      if (!xml && name === "img" && !/\salt\s*=/.test(attributes)) {
        issues.push(issue(line, WARN, "img-alt", "img に alt がありません（読み上げで内容が伝わらない）"));
      }
      if (selfClosing || (!xml && VOID.has(name))) continue;
      stack.push({ name, line });
      continue;
    }
    if (!xml && VOID.has(name)) continue;
    // HTML では、閉じなくてよい要素（li・p など）は黙って閉じる
    while (!xml && stack.length > 0 && stack[stack.length - 1].name !== name && OPTIONAL_CLOSE.has(stack[stack.length - 1].name)) {
      stack.pop();
    }
    const top = stack[stack.length - 1];
    if (top && top.name === name) {
      stack.pop();
    } else if (top) {
      issues.push(issue(line, ERROR, "tag-mismatch", `</${rawName}> が ${at(top.line)}の <${top.name}> と対応しません`));
      if (stack.some((open) => open.name === name)) {
        while (stack.length > 0 && stack[stack.length - 1].name !== name) stack.pop();
        stack.pop();
      }
    } else {
      issues.push(issue(line, ERROR, "tag-mismatch", `</${rawName}> に対応する開きタグがありません`));
    }
  }
  for (const open of stack) {
    if (xml || !OPTIONAL_CLOSE.has(open.name)) {
      issues.push(issue(open.line, ERROR, "unclosed-tag", `<${open.name}> が閉じていません`));
    }
  }
  return issues;
}

/** Rust */
function lintRust(code) {
  // 生の文字列（r"..."・r#"..."#）と文字（'a'）は先に伏せる。'a のような寿命の印は字の囲みではない
  const pre = code
    .replace(/\br(#*)"([\s\S]*?)"\1/g, (_, _hashes, inner) => '"' + inner.replace(/[^\n]/g, " ") + '"')
    .replace(/'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'/g, (text) => "'" + " ".repeat(text.length - 2) + "'");
  const { masked, issues } = scan(pre, {
    line: ["//"],
    block: [["/*", "*/"]],
    nested: true,
    quotes: ['"'],
    multiline: ['"'],
  });
  common(code, issues, { maxLine: 100 });
  eachLine(
    masked,
    [
      [/\.unwrap\(\)/, INFO, "unwrap", "unwrap() は失敗するとパニックします（? か expect で理由を書く）"],
      [/\b(todo|unimplemented)!\s*\(/, WARN, "todo", "todo!・unimplemented! が残っています"],
      [/\bdbg!\s*\(/, WARN, "dbg", "dbg! が残っています"],
      [/\bunsafe\s*\{/, INFO, "unsafe", "unsafe の区画です（安全である理由をコメントに書く）"],
      [/\bpanic!\s*\(/, INFO, "panic", "panic! があります"],
    ],
    issues
  );
  return issues;
}

/** Go */
function lintGo(code) {
  const { masked, issues } = scan(code, { line: ["//"], block: [["/*", "*/"]], quotes: ['"', "'", "`"], multiline: ["`"] });
  common(code, issues);
  eachLine(
    masked,
    [
      [/if\s+err\s*!=\s*nil\s*\{\s*\}/, WARN, "empty-err", "err を調べて何もしていません"],
      [/^\s*_\s*=\s*\w[\w.]*\(/, INFO, "ignored-result", "戻り値を _ で捨てています（err を見落としていないか）"],
      [/\bpanic\s*\(/, INFO, "panic", "panic があります（ライブラリなら error を返す）"],
      [/\bfmt\.Print(ln|f)?\s*\(/, INFO, "fmt-print", "fmt.Print が残っています（ログは log パッケージで）"],
    ],
    issues
  );
  return issues;
}

/** C# */
function lintCSharp(code) {
  const pre = code.replace(/@"(?:[^"]|"")*"/g, (text) => '"' + text.slice(2, -1).replace(/[^\n]/g, " ") + '"');
  const { masked, issues } = scan(pre, { line: ["//"], block: [["/*", "*/"]], quotes: ['"', "'"] });
  common(code, issues);
  eachLine(
    masked,
    [
      [/\basync\s+void\b/, WARN, "async-void", "async void は例外を呼び出し元で捕まえられません（イベントの受け手のほかは Task を返す）"],
      [/catch\s*(\([^)]*\))?\s*\{\s*\}/, WARN, "empty-catch", "例外を捕まえて何もしていません"],
      [/\.(Result|Wait\(\))/, INFO, "blocking", ".Result・.Wait() はデッドロックのもとです（await を使う）"],
      [/\bGC\.Collect\s*\(/, INFO, "gc-collect", "GC.Collect は普通は呼びません"],
      [/\bthrow\s+(ex|e|exception)\s*;/, WARN, "rethrow", "throw ex; は呼び出し履歴を消します（throw; と書く）"],
    ],
    issues
  );
  return issues;
}

/** Dockerfile・Containerfile */
function lintDockerfile(code) {
  const issues = [];
  common(code, issues);
  const lines = code.split("\n");
  let cmdCount = 0;
  for (let index = 0; index < lines.length; index++) {
    const n = index + 1;
    let line = lines[index];
    // 行末の \ で続く命令をつなぐ
    while (/\\\s*$/.test(line) && index + 1 < lines.length) {
      index++;
      line = line.replace(/\\\s*$/, " ") + lines[index];
    }
    const match = line.trim().match(/^([A-Za-z]+)\s+([\s\S]*)$/);
    if (!match || line.trim().startsWith("#")) continue;
    const instruction = match[1].toUpperCase();
    const args = match[2];
    if (instruction === "FROM") {
      const image = args.split(/\s+/).find((word) => !word.startsWith("--")) || "";
      if (image !== "scratch" && !image.includes("$") && !/[:@]/.test(image.replace(/^[^/]*:\d+\//, ""))) {
        issues.push(issue(n, WARN, "from-tag", `イメージ ${image} に版（タグ）がありません`));
      } else if (/:latest\b/.test(image)) {
        issues.push(issue(n, WARN, "from-latest", "latest は中身が変わります（版を決める）"));
      }
    }
    if (instruction === "MAINTAINER") issues.push(issue(n, WARN, "maintainer", "MAINTAINER は廃止されました（LABEL を使う）"));
    if (instruction === "RUN") {
      if (/\bapt-get\s+install\b/.test(args) && !/\s-y\b|--yes\b|--assume-yes\b/.test(args)) {
        issues.push(issue(n, ERROR, "apt-yes", "apt-get install に -y がありません（確認で止まる）"));
      }
      if (/\bapt-get\s+install\b/.test(args) && !/--no-install-recommends/.test(args)) {
        issues.push(issue(n, INFO, "apt-recommends", "--no-install-recommends でイメージを小さくできます"));
      }
      if (/\bapt-get\s+update\b/.test(args) && !/\binstall\b/.test(args)) {
        issues.push(issue(n, WARN, "apt-update", "apt-get update だけの RUN は、キャッシュで古いままになります（install と同じ RUN に書く）"));
      }
      if (/^\s*cd\s/.test(args)) issues.push(issue(n, INFO, "run-cd", "RUN cd より WORKDIR を使います"));
      if (/\bsudo\b/.test(args)) issues.push(issue(n, WARN, "sudo", "ビルドの中で sudo は要りません"));
    }
    if (instruction === "ADD" && !/https?:\/\/|\.(tar|tgz|gz|bz2|xz|zip)\b/.test(args)) {
      issues.push(issue(n, INFO, "add", "ファイルを写すだけなら COPY を使います"));
    }
    if (instruction === "CMD" || instruction === "ENTRYPOINT") {
      if (instruction === "CMD") cmdCount++;
      if (!args.trim().startsWith("[")) issues.push(issue(n, INFO, "shell-form", `${instruction} は ["実行ファイル", "引数"] の形にするとシグナルが届きます`));
    }
    if (instruction === "CMD" && cmdCount === 2) issues.push(issue(n, WARN, "multiple-cmd", "CMD が 2 つあります（最後のものだけが効く）"));
  }
  return issues;
}

/** Markdown（文書そのもの。コードブロックの中は見ない） */
function lintMarkdown(text) {
  const issues = [];
  const lines = text.split("\n");
  let fence = null;
  let previousLevel = 0;
  let h1 = 0;
  let blankRun = 0;
  const headings = new Map();
  let start = 0;
  // 頭の frontmatter は飛ばす
  if (lines[0] === "---") {
    const end = lines.indexOf("---", 1);
    if (end > 0) start = end + 1;
  }
  for (let index = start; index < lines.length; index++) {
    const line = lines[index];
    const n = index + 1;
    const fenceMatch = line.match(/^ {0,3}(`{3,}|~{3,})\s*([^\s`]*)/);
    if (fence !== null) {
      if (fenceMatch && fenceMatch[1][0] === fence[0] && fenceMatch[1].length >= fence.length && line.trim() === fenceMatch[1]) fence = null;
      continue;
    }
    if (fenceMatch) {
      fence = fenceMatch[1];
      if (fenceMatch[2] === "") issues.push(issue(n, INFO, "MD040", "コードブロックに言語がありません（```python のように書く）"));
      blankRun = 0;
      continue;
    }
    if (line.trim() === "") {
      blankRun++;
      if (blankRun === 2) issues.push(issue(n, INFO, "MD012", "空行が続いています"));
      continue;
    }
    blankRun = 0;
    const trailing = line.match(/[ \t]+$/);
    if (trailing && trailing[0] !== "  ") issues.push(issue(n, INFO, "MD009", "行末に空白があります（改行にするなら空白 2 つ）"));
    if (/\t/.test(line.match(/^\s*/)[0])) issues.push(issue(n, INFO, "MD010", "字下げにタブがあります"));
    if (/^#{1,6}[^#\s]/.test(line)) issues.push(issue(n, WARN, "MD018", "# の後に空白がありません（見出しになりません）"));
    const heading = line.match(/^(#{1,6})\s+(.*?)\s*#*\s*$/);
    if (heading) {
      const level = heading[1].length;
      const title = heading[2];
      if (title === "") issues.push(issue(n, WARN, "empty-heading", "見出しの文字がありません"));
      if (previousLevel > 0 && level > previousLevel + 1) {
        issues.push(issue(n, WARN, "MD001", `見出しが ${previousLevel} から ${level} へ飛んでいます`));
      }
      if (level === 1 && ++h1 === 2) issues.push(issue(n, INFO, "MD025", "見出し 1（#）が 2 つ以上あります"));
      if (headings.has(title)) issues.push(issue(n, INFO, "MD024", `見出し「${title}」は ${at(headings.get(title))}にもあります`));
      else headings.set(title, n);
      previousLevel = level;
    }
    const code = line.replace(/`[^`]*`/g, "");
    if (/\[[^\]]*\]\(\s*\)/.test(code)) issues.push(issue(n, WARN, "MD042", "リンクの行き先が空です"));
    if (/(^|[^!])\[\s*\]\([^)]+\)/.test(code)) issues.push(issue(n, WARN, "empty-link-text", "リンクの文字が空です"));
    if (/!\[\s*\]\([^)]+\)/.test(code)) issues.push(issue(n, INFO, "MD045", "画像に説明（alt）がありません"));
  }
  if (fence !== null) issues.push(issue(lines.length, ERROR, "unclosed-fence", `コードブロック ${fence} が閉じていません`));
  return issues;
}

// ================================================================ 言語の表

/** @type {Record<string, { label: string, aliases: string[], extensions: string[], lint: (code: string, context: { language: string, wholeFile: boolean }) => any[] }>} */
const LINTERS = {
  markdown: { label: "Markdown", aliases: ["markdown", "md"], extensions: ["md", "markdown", "mdx"], lint: lintMarkdown },
  json: { label: "JSON", aliases: ["json"], extensions: ["json"], lint: lintJson },
  jsonc: { label: "JSON（コメント付き）", aliases: ["jsonc", "json5"], extensions: ["jsonc", "json5"], lint: lintJson },
  yaml: { label: "YAML", aliases: ["yaml", "yml"], extensions: ["yaml", "yml"], lint: lintYaml },
  toml: { label: "TOML", aliases: ["toml"], extensions: ["toml"], lint: lintToml },
  javascript: { label: "JavaScript", aliases: ["javascript", "js", "mjs", "cjs", "jsx"], extensions: ["js", "mjs", "cjs", "jsx"], lint: lintJavaScript },
  typescript: { label: "TypeScript", aliases: ["typescript", "ts", "tsx", "mts", "cts"], extensions: ["ts", "tsx", "mts", "cts"], lint: lintJavaScript },
  python: { label: "Python", aliases: ["python", "py", "python3"], extensions: ["py", "pyw"], lint: lintPython },
  shell: { label: "シェル", aliases: ["sh", "bash", "shell", "zsh", "ksh"], extensions: ["sh", "bash", "zsh"], lint: lintShell },
  powershell: { label: "PowerShell", aliases: ["powershell", "ps1", "pwsh", "ps"], extensions: ["ps1", "psm1", "psd1"], lint: lintPowerShell },
  sql: { label: "SQL", aliases: ["sql", "mysql", "postgresql", "postgres", "sqlite", "plsql", "tsql"], extensions: ["sql"], lint: lintSql },
  css: { label: "CSS", aliases: ["css"], extensions: ["css"], lint: lintCss },
  scss: { label: "SCSS・Less", aliases: ["scss", "less", "sass"], extensions: ["scss", "less"], lint: lintCss },
  html: { label: "HTML", aliases: ["html", "htm", "xhtml", "vue"], extensions: ["html", "htm", "vue"], lint: lintMarkup },
  xml: { label: "XML・SVG", aliases: ["xml", "svg", "xaml", "xsd", "xsl", "plist"], extensions: ["xml", "svg", "xaml", "csproj", "props", "xsd"], lint: lintMarkup },
  rust: { label: "Rust", aliases: ["rust", "rs"], extensions: ["rs"], lint: lintRust },
  go: { label: "Go", aliases: ["go", "golang"], extensions: ["go"], lint: lintGo },
  csharp: { label: "C#", aliases: ["csharp", "cs", "c#"], extensions: ["cs"], lint: lintCSharp },
  dockerfile: { label: "Dockerfile", aliases: ["dockerfile", "docker", "containerfile"], extensions: ["dockerfile", "containerfile"], lint: lintDockerfile },
};

/** コードブロックの言語の名前 → 表の名前 */
function linterFor(name) {
  const key = name.trim().toLowerCase().split(/[\s{,]/)[0];
  for (const [language, linter] of Object.entries(LINTERS)) {
    if (linter.aliases.includes(key)) return language;
  }
  return null;
}

/** ファイルの名前 → 表の名前 */
function linterForPath(path) {
  if (!path) return null;
  const file = path.replace(/^.*[\\/]/, "").toLowerCase();
  if (file === "dockerfile" || file === "containerfile" || file.startsWith("dockerfile.")) return "dockerfile";
  const extension = file.includes(".") ? file.replace(/^.*\./, "") : "";
  for (const [language, linter] of Object.entries(LINTERS)) {
    if (linter.extensions.includes(extension)) return language;
  }
  return null;
}

/** Markdown のコードブロックを抜き出す（line は中身の 1 行目の文書での行） */
function codeBlocks(text) {
  const blocks = [];
  const lines = text.split("\n");
  for (let index = 0; index < lines.length; index++) {
    const open = lines[index].match(/^( {0,3})(`{3,}|~{3,})\s*([^\s`]*)/);
    if (!open) continue;
    const fence = open[2];
    const body = [];
    let end = index + 1;
    while (end < lines.length) {
      const close = lines[end].match(/^ {0,3}(`{3,}|~{3,})\s*$/);
      if (close && close[1][0] === fence[0] && close[1].length >= fence.length) break;
      body.push(lines[end].startsWith(open[1]) ? lines[end].slice(open[1].length) : lines[end]);
      end++;
    }
    blocks.push({ info: open[3], line: index + 2, code: body.join("\n") });
    index = end;
  }
  return blocks;
}

// ================================================================ 検査して見せる

/** 1 つ検査する。line は文書での行にずらす */
function run(language, code, offset, wholeFile, label) {
  const linter = LINTERS[language];
  let found;
  try {
    found = linter.lint(code, { language, wholeFile });
  } catch (error) {
    console.error(`${linter.label} の検査で失敗: ${error}`);
    found = [issue(1, ERROR, "linter", `検査の途中で失敗しました（${error}）`)];
  }
  return found.map((x) => ({
    ...x,
    line: x.line + offset,
    message: x.message.replace(/\{\{line:(\d+)\}\}/g, (_, n) => `${Number(n) + offset} 行目`),
    where: label || linter.label,
  }));
}

/** 結果をパネルに出す（多ければ先頭だけ） */
function report(title, found, checked) {
  const order = { [ERROR]: 0, [WARN]: 1, [INFO]: 2 };
  found.sort((a, b) => a.line - b.line || order[a.severity] - order[b.severity]);
  const counts = [ERROR, WARN, INFO].map((s) => `${s} ${found.filter((x) => x.severity === s).length}`).join("・");
  if (found.length === 0) {
    mdview.ui.notify(`問題は見つかりませんでした（${checked.join("・") || "検査したものなし"}）`);
    return;
  }
  /** @type {mdview.PanelItem[]} */
  const items = [
    { type: "text", text: `${counts}（検査したもの: ${checked.join("・")}）` },
    { type: "separator" },
  ];
  for (const x of found.slice(0, PANEL_LIMIT)) {
    items.push({ type: "text", text: `${x.line} 行目  [${x.severity}] ${x.where}: ${x.message}（${x.rule}）` });
  }
  if (found.length > PANEL_LIMIT) items.push({ type: "text", text: `ほか ${found.length - PANEL_LIMIT} 件` });
  items.push({ type: "separator" }, { type: "button", label: "もう一度検査する", command: ID + "document" });
  mdview.ui.showPanel({ title: `${title}（${found.length} 件）`, items });
}

/** 文書（Markdown なら文とコードブロック、ほかの言語のファイルなら全体） */
function lintDocument(includeProse) {
  const text = mdview.document.getText();
  const language = linterForPath(mdview.document.getPath());
  if (language !== null && language !== "markdown") {
    report("検査の結果", run(language, text, 0, true), [LINTERS[language].label]);
    return;
  }
  const found = [];
  const checked = [];
  if (includeProse) {
    found.push(...run("markdown", text, 0, true));
    checked.push("Markdown");
  }
  const skipped = new Set();
  let count = 0;
  for (const block of codeBlocks(text)) {
    const blockLanguage = linterFor(block.info);
    if (blockLanguage === null) {
      if (block.info !== "") skipped.add(block.info);
      continue;
    }
    count++;
    found.push(...run(blockLanguage, block.code, block.line - 1, false, `${LINTERS[blockLanguage].label}（${block.line - 1} 行目のブロック）`));
  }
  checked.push(`コードブロック ${count} 個`);
  if (skipped.size > 0) checked.push(`検査できない言語: ${[...skipped].join("・")}`);
  report(includeProse ? "文書の検査の結果" : "コードブロックの検査の結果", found, checked);
}

mdview.commands.register(ID + "document", () => lintDocument(true));
mdview.commands.register(ID + "blocks", () => lintDocument(false));

// 選んだ所（コードブロックを含むならそのブロック、含まなければファイルの言語として）
mdview.commands.register(ID + "selection", () => {
  const selection = mdview.document.getSelection();
  if (selection === "") {
    mdview.ui.notify("検査する所を選んでください");
    return;
  }
  const blocks = codeBlocks(selection);
  if (blocks.length > 0) {
    const found = [];
    for (const block of blocks) {
      const language = linterFor(block.info);
      if (language !== null) found.push(...run(language, block.code, block.line - 1, false));
    }
    report("選んだ所の検査の結果（行は選んだ所の中の行）", found, [`コードブロック ${blocks.length} 個`]);
    return;
  }
  const language = linterForPath(mdview.document.getPath()) || "markdown";
  report("選んだ所の検査の結果（行は選んだ所の中の行）", run(language, selection, 0, false), [LINTERS[language].label]);
});

// 検査できる言語
mdview.commands.register(ID + "languages", () => {
  /** @type {mdview.PanelItem[]} */
  const items = Object.values(LINTERS).map((linter) => ({
    type: "text",
    text: `${linter.label}: \`\`\`${linter.aliases.join("・")}（ファイル .${linter.extensions.join("・.")}）`,
  }));
  items.push({ type: "separator" }, { type: "button", label: "文書を検査する", command: ID + "document" });
  mdview.ui.showPanel({ title: "検査できる言語", items });
});
