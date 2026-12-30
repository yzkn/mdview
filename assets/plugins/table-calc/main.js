// 表の計算。表のすぐ下に、HTML のコメントで式を書く（ほかの Markdown の表示では見えない）:
//
//   <!-- calc
//   金額 = 単価 * 数量          … 列の式（データの行ごとに計算する）
//   小計: 金額 = sum            … 集計の行（1 列目が「小計」の行。無ければ足す）
//   合計: 金額 = 小計 + 消費税  … ほかの集計の行の、同じ列の値を使える
//   -->
//
// 列は見出しの名前か、A・B・C… で指す。空白や記号を含む名前は [単価 (円)] と書く。

const HELP = [
  "表のすぐ下に、次のようなコメントを書きます。",
  "<!-- calc\n金額 = 単価 * 数量\n小計: 金額 = sum\n消費税: 金額 = floor(小計 * 0.1)\n合計: 金額 = 小計 + 消費税\n-->",
  "「列 = 式」は、データの行ごとに計算します。「行の名前: 列 = 式, 列 = 式」は、集計の行を作ります。",
  "集計: sum（合計）・avg（平均）・min・max・count（個数）・median（中央値）。ほかの列は sum(数量) のように書きます。",
  "関数: round(値, 桁)・floor・ceil・abs・if(条件, 値, 値)。演算子: + - * / % ^ と比較（> >= < <= == !=）。",
  "列は見出しの名前か A・B・C で指します。空白や記号を含む名前は [単価 (円)] のように囲みます。",
];

// ---- 表を読む・書く

const splitRow = (line) => {
  const cells = [];
  let cell = "";
  const body = line.trim().replace(/^\|/, "");
  for (let i = 0; i < body.length; i++) {
    if (body[i] === "\\" && i + 1 < body.length) {
      cell += body[i] + body[++i];
    } else if (body[i] === "|") {
      cells.push(cell.trim());
      cell = "";
    } else {
      cell += body[i];
    }
  }
  if (cell.trim() !== "") cells.push(cell.trim());
  return cells;
};

const isRule = (line) => /\|/.test(line) && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(line);

const width = (text) => [...text].reduce((sum, c) => sum + (/[ᄀ-ᅟ⺀-꓏가-힣豈-﫿︰-﹯＀-｠￠-￦\u{1f300}-\u{1faff}]/u.test(c) ? 2 : 1), 0);

/** 文書の表をすべて読む。{ start, end, indent, head, aligns, rows, calc: { start, end, source } | null } */
function readTables(lines) {
  const tables = [];
  let fence = null;
  for (let i = 0; i < lines.length; i++) {
    const mark = lines[i].match(/^\s*(`{3,}|~{3,})/);
    if (fence) {
      if (mark && mark[1][0] === fence[0] && mark[1].length >= fence.length) fence = null;
      continue;
    }
    if (mark) {
      fence = mark[1];
      continue;
    }
    if (!/\|/.test(lines[i]) || i + 1 >= lines.length || !isRule(lines[i + 1])) continue;
    const head = splitRow(lines[i]);
    const aligns = splitRow(lines[i + 1]);
    let end = i + 1;
    const rows = [];
    while (end + 1 < lines.length && /\|/.test(lines[end + 1]) && !/^\s*<!--/.test(lines[end + 1])) {
      end++;
      const cells = splitRow(lines[end]);
      while (cells.length < head.length) cells.push("");
      rows.push(cells.slice(0, head.length));
    }
    const table = { start: i, end, indent: lines[i].match(/^\s*/)[0], head, aligns, rows, calc: null };
    // すぐ下（空行を挟んでよい）の calc のコメント
    let at = end + 1;
    while (at < lines.length && lines[at].trim() === "") at++;
    if (at < lines.length && /^\s*<!--\s*calc\b/.test(lines[at])) {
      let close = at;
      while (close < lines.length && !lines[close].includes("-->")) close++;
      if (close < lines.length) {
        const source = lines.slice(at, close + 1).join("\n").replace(/^\s*<!--\s*calc\b[:：]?/, "").replace(/-->[\s\S]*$/, "");
        table.calc = { start: at, end: close, source };
      }
    }
    tables.push(table);
    i = end;
  }
  return tables;
}

function writeTable(table) {
  const all = [table.head, ...table.rows];
  const widths = table.head.map((_, column) => Math.max(3, ...all.map((row) => width(row[column] || ""))));
  const right = table.aligns.map((align) => /^-+:$/.test(align));
  const center = table.aligns.map((align) => /^:-+:$/.test(align));
  const line = (row) =>
    table.indent +
    "| " +
    row
      .map((cell, column) => {
        const space = widths[column] - width(cell);
        if (right[column]) return " ".repeat(space) + cell;
        if (center[column]) return " ".repeat(space >> 1) + cell + " ".repeat(space - (space >> 1));
        return cell + " ".repeat(space);
      })
      .join(" | ") +
    " |";
  const rule = table.head.map((_, column) => {
    const align = table.aligns[column] || "---";
    const left = align.startsWith(":") ? ":" : "";
    const end = align.endsWith(":") ? ":" : "";
    return left + "-".repeat(widths[column] - left.length - end.length) + end;
  });
  return [line(table.head), table.indent + "| " + rule.join(" | ") + " |", ...table.rows.map(line)];
}

// ---- 数

/** 「¥1,200」「15%」「△30 円」を読む。数でなければ null */
function readNumber(cell) {
  const text = cell.replace(/\*\*|__/g, "").replace(/[０-９．，－]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0)).trim();
  const match = text.match(/^([¥$€￥]?\s*)([-−△▲+]?)\s*([¥$€￥]?)\s*(\d[\d,]*(?:\.\d+)?|\.\d+)(\s*[^\d\s,.][^\d,.]*)?$/);
  if (!match) return null;
  let value = Number(match[4].replace(/,/g, ""));
  if (/[-−△▲]/.test(match[2])) value = -value;
  const suffix = match[5] || "";
  if (suffix.trim() === "%") value /= 100;
  return { value, prefix: match[1] || match[3], suffix, comma: match[4].includes(",") };
}

function formatNumber(value, style, options) {
  const percent = style.suffix.trim() === "%";
  const digits = Math.max(0, Math.min(10, Math.trunc(options.digits)));
  // 2 進の端数（1.005 など）で丸めがずれないよう、桁を寄せてから丸める
  const scaled = percent ? value * 100 : value;
  const fixed = Math.abs(Number(Math.round(Number(`${Number(Math.abs(scaled).toPrecision(15))}e${digits}`)) + `e-${digits}`));
  let [whole, fraction] = fixed.toFixed(digits).split(".");
  fraction = (fraction || "").replace(/0+$/, "");
  if (style.comma) whole = whole.replace(/\B(?=(\d{3})+$)/g, ",");
  const sign = scaled < 0 && fixed !== 0 ? "-" : "";
  return `${sign}${style.prefix}${whole}${fraction ? "." + fraction : ""}${style.suffix}`;
}

// ---- 式

function tokenize(source) {
  const tokens = [];
  const text = source.replace(/×/g, "*").replace(/÷/g, "/").replace(/（/g, "(").replace(/）/g, ")").replace(/、/g, ",");
  const re = /\s*(?:(\d+(?:\.\d+)?)|\[([^\]]+)\]|(>=|<=|==|!=|[-+*/%^(),<>])|([^\s\d\-+*/%^(),<>=![\]][^\s\-+*/%^(),<>=![\]]*))/y;
  while (re.lastIndex < text.length) {
    if (/^\s*$/.test(text.slice(re.lastIndex))) break;
    const from = re.lastIndex;
    const match = re.exec(text);
    if (!match) throw new Error(`式「${source.trim()}」の「${text.slice(from).trim()}」を読めません`);
    if (match[1] !== undefined) tokens.push({ type: "number", value: Number(match[1]) });
    else if (match[2] !== undefined) tokens.push({ type: "name", value: match[2].trim(), quoted: true });
    else if (match[3] !== undefined) tokens.push({ type: "op", value: match[3] });
    else tokens.push({ type: "name", value: match[4] });
  }
  return tokens;
}

const LEVELS = [["==", "!=", "<", "<=", ">", ">="], ["+", "-"], ["*", "/", "%"]];
const OPS = {
  "+": (a, b) => a + b,
  "-": (a, b) => a - b,
  "*": (a, b) => a * b,
  "/": (a, b) => {
    if (b === 0) throw new Error("0 で割っています");
    return a / b;
  },
  "%": (a, b) => {
    if (b === 0) throw new Error("0 で割っています");
    return a % b;
  },
  "==": (a, b) => Number(a === b),
  "!=": (a, b) => Number(a !== b),
  "<": (a, b) => Number(a < b),
  "<=": (a, b) => Number(a <= b),
  ">": (a, b) => Number(a > b),
  ">=": (a, b) => Number(a >= b),
};
const FUNCTIONS = {
  round: (value, digits = 0) => {
    const moved = Number(`${Number(Math.abs(value).toPrecision(15))}e${digits}`);
    return Math.sign(value) * Number(`${Math.round(moved)}e${-digits}`);
  },
  floor: (value) => Math.floor(Number(value.toPrecision(15))),
  ceil: (value) => Math.ceil(Number(value.toPrecision(15))),
  abs: Math.abs,
  if: (test, yes, no) => (test ? yes : no),
  min: Math.min,
  max: Math.max,
};
const AGGREGATES = {
  sum: (list) => list.reduce((a, b) => a + b, 0),
  avg: (list) => AGGREGATES.sum(list) / list.length,
  min: (list) => Math.min(...list),
  max: (list) => Math.max(...list),
  count: (list) => list.length,
  median: (list) => {
    const sorted = [...list].sort((a, b) => a - b);
    const half = sorted.length >> 1;
    return sorted.length % 2 ? sorted[half] : (sorted[half - 1] + sorted[half]) / 2;
  },
};
const ALIASES = { 合計: "sum", 平均: "avg", 最小: "min", 最大: "max", 個数: "count", 中央値: "median" };

/** 式を計算する。names(name) は名前の値、aggregate(関数, 列の名前) は集計の値を返す */
function evaluate(source, names, aggregate) {
  const tokens = tokenize(source);
  let at = 0;
  const peek = (value) => tokens[at] && tokens[at].type === "op" && tokens[at].value === value;
  const take = (value) => {
    if (!peek(value)) throw new Error(`式「${source.trim()}」に「${value}」が足りません`);
    at++;
  };
  const level = (n) => {
    if (n === LEVELS.length) return unary();
    let left = level(n + 1);
    while (tokens[at] && tokens[at].type === "op" && LEVELS[n].includes(tokens[at].value)) {
      const op = tokens[at++].value;
      left = OPS[op](left, level(n + 1));
    }
    return left;
  };
  const unary = () => {
    if (peek("-")) {
      at++;
      return -unary();
    }
    if (peek("+")) {
      at++;
      return unary();
    }
    const base = primary();
    if (!peek("^")) return base;
    at++;
    return base ** unary();
  };
  const primary = () => {
    const token = tokens[at++];
    if (!token) throw new Error(`式「${source.trim()}」が途中で終わっています`);
    if (token.type === "number") return token.value;
    if (token.type === "op") {
      if (token.value !== "(") throw new Error(`式「${source.trim()}」の「${token.value}」の位置が正しくありません`);
      const value = level(0);
      take(")");
      return value;
    }
    const name = token.value;
    if (!token.quoted && peek("(")) {
      // sum(列) のように列の名前を 1 つ渡したものは集計
      const inner = tokens[at + 1];
      const after = tokens[at + 2];
      if (AGGREGATES[name] && inner && inner.type === "name" && after && after.value === ")") {
        at += 3;
        return aggregate(name, inner.value);
      }
      if (!FUNCTIONS[name]) throw new Error(`関数 ${name} はありません`);
      at++;
      const args = [];
      if (!peek(")")) {
        args.push(level(0));
        while (peek(",")) {
          at++;
          args.push(level(0));
        }
      }
      take(")");
      return FUNCTIONS[name](...args);
    }
    return names(name);
  };
  const value = level(0);
  if (at < tokens.length) throw new Error(`式「${source.trim()}」の「${tokens[at].value}」から後ろを読めません`);
  if (!Number.isFinite(value)) throw new Error(`式「${source.trim()}」の結果が数になりません`);
  return value;
}

/** 外側のコンマだけで分ける */
function splitOuter(text) {
  const out = [];
  let depth = 0;
  let part = "";
  for (const c of text) {
    if ("([（".includes(c)) depth++;
    if (")]）".includes(c)) depth--;
    if ((c === "," || c === "、") && depth === 0) {
      out.push(part);
      part = "";
    } else {
      part += c;
    }
  }
  out.push(part);
  return out;
}

/** 計算のコメントを読む。{ columns: [{ target, source }], totals: [{ label, cells: [{ target, source }] }] } */
function readCalc(source) {
  const columns = [];
  const totals = [];
  const assign = (text) => {
    const match = text.match(/^\s*(?:\[([^\]]+)\]|([^=<>!]+?))\s*[=＝](?![=])\s*(.+)$/);
    if (!match) throw new Error(`「${text.trim()}」は「列 = 式」の形で書きます`);
    return { target: (match[1] || match[2]).trim(), source: match[3].trim() };
  };
  for (const raw of source.split(/[\n;]/)) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const label = line.match(/^([^=＝:：]+)[:：]\s*(.+)$/);
    if (label) totals.push({ label: label[1].trim(), cells: splitOuter(label[2]).map(assign) });
    else columns.push(assign(line));
  }
  return { columns, totals };
}

/** 表 1 つを計算する（表を書き換える） */
function calculate(table, options) {
  const plan = readCalc(table.calc.source);
  const plain = (text) => text.replace(/\*\*|__|`/g, "").trim();
  const heads = table.head.map(plain);
  const columnOf = (name) => {
    const at = heads.indexOf(name);
    if (at >= 0) return at;
    if (/^[A-Z]$/.test(name) && name.charCodeAt(0) - 65 < heads.length) return name.charCodeAt(0) - 65;
    return -1;
  };
  const needColumn = (name) => {
    const at = columnOf(name);
    if (at < 0) throw new Error(`列「${name}」がありません`);
    return at;
  };
  const labels = plan.totals.map((total) => total.label);
  const data = table.rows.filter((row) => !labels.includes(plain(row[0])));

  const styles = new Map();
  const anyComma = table.rows.some((row) => row.some((cell) => (readNumber(cell) || {}).comma));
  const styleOf = (column, sources = []) => {
    if (!styles.has(column)) {
      const own = table.rows.map((row) => readNumber(row[column])).find((number) => number && (number.prefix || number.suffix));
      const style = { prefix: own ? own.prefix : "", suffix: own ? own.suffix : "" };
      style.comma = options.thousands === "常に付ける" || (options.thousands !== "付けない" && anyComma);
      styles.set(column, style);
    }
    return styles.get(column);
  };

  for (const { target, source } of plan.columns) {
    const column = needColumn(target);
    const style = styleOf(column);
    data.forEach((row) => {
      // 使う列が空の行は、計算せずに空のままにする（見出しだけの行・書きかけの行）
      let missing = false;
      const value = (() => {
        try {
          return evaluate(
            source,
            (name) => {
              const number = readNumber(row[needColumn(name)]);
              if (number) return number.value;
              if (row[needColumn(name)].trim() === "") missing = true;
              else throw new Error(`「${row[needColumn(name)]}」（列「${name}」）は数ではありません`);
              return 0;
            },
            (name, of) => AGGREGATES[name](valuesOf(needColumn(of), name))
          );
        } catch (error) {
          if (missing) return null;
          throw error;
        }
      })();
      row[column] = missing || value === null ? "" : formatNumber(value, style, options);
    });
  }

  function valuesOf(column, name) {
    const list = data.map((row) => readNumber(row[column])).filter(Boolean).map((number) => number.value);
    if (list.length === 0 && name !== "sum" && name !== "count") throw new Error(`列「${heads[column]}」に数がありません`);
    return list;
  }

  const results = new Map();
  for (const { label, cells } of plan.totals) {
    let row = table.rows.find((candidate) => plain(candidate[0]) === label);
    if (!row) {
      row = table.head.map(() => "");
      row[0] = label;
      table.rows.push(row);
    }
    for (const { target, source } of cells) {
      const column = needColumn(target);
      const value = evaluate(
        source,
        (name) => {
          const key = `${name}\n${column}`;
          if (results.has(key)) return results.get(key);
          const aggregate = AGGREGATES[name] ? name : ALIASES[name];
          if (aggregate) return AGGREGATES[aggregate](valuesOf(column, aggregate));
          throw new Error(`「${name}」は集計の関数でも、先に計算した行の名前でもありません`);
        },
        (name, of) => AGGREGATES[name](valuesOf(needColumn(of), name))
      );
      results.set(`${label}\n${column}`, value);
      const counted = /^\s*(?:count|個数)\s*(?:\(.*\))?\s*$/.test(source);
      const cell = formatNumber(value, counted ? { ...styleOf(column), prefix: "", suffix: "" } : styleOf(column), options);
      row[column] = /^\*\*.*\*\*$/.test(row[column]) || /^\*\*.*\*\*$/.test(row[0]) ? `**${cell}**` : cell;
    }
  }
}

/** 計算のある表をすべて計算する。{ text, count, errors } */
function calculateAll(text, options) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.split(/\r?\n/);
  const errors = [];
  let count = 0;
  const tables = readTables(lines).filter((table) => table.calc);
  // 後ろから書き戻す（行が増えても、前の表の位置がずれない）
  for (const table of [...tables].reverse()) {
    const copy = { ...table, rows: table.rows.map((row) => [...row]) };
    try {
      calculate(copy, options);
      lines.splice(table.start, table.end - table.start + 1, ...writeTable(copy));
      count++;
    } catch (error) {
      errors.unshift({ line: table.calc.start + 1, text: error.message });
    }
  }
  return { text: lines.join(eol), count, errors };
}

function apply(text, note) {
  const result = calculateAll(text, host.settings.all());
  if (result.text !== host.document.getText()) host.document.setText(result.text);
  if (result.errors.length > 0) {
    host.ui.showPanel({
      title: "表の計算",
      items: [
        { type: "text", text: `${result.count} 個の表を計算しました。次の表は計算できなかったので、変えていません` },
        ...result.errors.map((error) => ({ type: "link", text: `${error.line} 行目  ${error.text}`, line: error.line })),
        { type: "button", label: "計算式の書き方", command: "tools.table-calc.help" },
      ],
    });
  } else {
    host.ui.notify(note || `${result.count} 個の表を計算しました`);
  }
}

/** キャレットのある表（式のコメントの中でもよい） */
function tableAtCaret(lines) {
  const at = host.document.getCaret().line - 1;
  const table = readTables(lines).find((entry) => at >= entry.start && at <= (entry.calc ? entry.calc.end : entry.end));
  if (!table) throw new Error("表の中にキャレットを置いてから実行してください");
  return table;
}

/** 表の下の計算のコメントに 1 行足す（無ければ作る） */
function addFormula(lines, table, formula) {
  if (table.calc) {
    const source = table.calc.source.trim();
    const body = source ? source.split(/\n/).map((line) => line.trim()) : [];
    lines.splice(table.calc.start, table.calc.end - table.calc.start + 1, "<!-- calc", ...body, formula, "-->");
  } else {
    lines.splice(table.end + 1, 0, "", "<!-- calc", formula, "-->");
  }
}

const quoteName = (name) => (/^[^\s\d\-+*/%^(),<>=![\]:：、（）×÷][^\s\-+*/%^(),<>=![\]:：、（）×÷]*$/.test(name) ? name : `[${name}]`);

host.commands.register("tools.table-calc.update", () => {
  const text = host.document.getText();
  if (!readTables(text.split(/\r?\n/)).some((table) => table.calc)) {
    host.ui.notify("計算式の付いた表がありません。表の中にキャレットを置いて「集計の行を追加…」か「計算の列を追加…」を使います");
    return;
  }
  apply(text);
});

host.commands.register("tools.table-calc.help", () => {
  host.ui.showPanel({ title: "表の計算式の書き方", items: HELP.map((text) => ({ type: "text", text })) });
});

host.commands.register("tools.table-calc.total", (values) => {
  const text = host.document.getText();
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.split(/\r?\n/);
  const table = tableAtCaret(lines);
  if (!values) {
    // 数だけの列（1 列目は行の名前なので除く）を初めの値にする
    const numeric = table.head.filter(
      (_, column) => column > 0 && table.rows.length > 0 && table.rows.every((row) => row[column] === "" || readNumber(row[column])) && table.rows.some((row) => readNumber(row[column]))
    );
    host.ui.showForm({
      title: "集計の行を追加",
      submit: "追加",
      command: "tools.table-calc.total",
      fields: [
        { key: "kind", title: "集計", type: "select", options: ["合計", "平均", "最小", "最大", "個数", "中央値"] },
        { key: "label", title: "行の名前（省略すると集計の名前）" },
        { key: "columns", title: "集計する列（コンマ区切り）", default: numeric.join(", ") },
      ],
    });
    return;
  }
  const columns = values.columns.split(/[,、]/).map((name) => name.trim()).filter(Boolean);
  if (columns.length === 0) throw new Error("集計する列を 1 つ以上書いてください");
  const label = values.label.trim() || values.kind;
  if (/[=＝:：;\n]/.test(label)) throw new Error("行の名前に = : ; は使えません");
  addFormula(lines, table, `${label}: ${columns.map((name) => `${quoteName(name)} = ${ALIASES[values.kind]}`).join(", ")}`);
  apply(lines.join(eol), `「${label}」の行を追加しました`);
});

host.commands.register("tools.table-calc.column", (values) => {
  const text = host.document.getText();
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.split(/\r?\n/);
  const table = tableAtCaret(lines);
  if (!values) {
    host.ui.showForm({
      title: "計算の列を追加",
      description: `使える列: ${table.head.map((name, column) => `${name}（${String.fromCharCode(65 + column)}）`).join("・")}`,
      submit: "追加",
      command: "tools.table-calc.column",
      fields: [
        { key: "name", title: "結果を入れる列", description: "無い名前なら、右端に列を足します" },
        { key: "formula", title: "式", description: "例: 単価 * 数量" },
      ],
    });
    return;
  }
  const name = values.name.trim();
  const formula = values.formula.trim();
  if (!name || !formula) throw new Error("列の名前と式を書いてください");
  if (/[|\]=\n]/.test(name)) throw new Error("列の名前に | ] = は使えません");
  addFormula(lines, table, `${quoteName(name)} = ${formula}`);
  if (!table.head.includes(name)) {
    const wider = {
      ...table,
      head: [...table.head, name],
      aligns: [...table.aligns, "---:"],
      rows: table.rows.map((row) => [...row, ""]),
    };
    lines.splice(table.start, table.end - table.start + 1, ...writeTable(wider));
  }
  apply(lines.join(eol), `列「${name}」を計算しました`);
});
