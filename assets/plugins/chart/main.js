// データからグラフ。```chart のブロックを SVG で描く（外部の部品は使わない）。
//
// 単位の違う値を 2 つの軸で重ねる描き方は入れていない（目盛りの取り方で見え方が変わり、読み違えるため）。
// グラフを 2 つに分けて書く。

const HELP = [
  "```chart のブロックに、設定の行とデータ（CSV・タブ区切り・Markdown の表）を書きます。",
  "type: bar\ntitle: 月別の売上\nunit: 万円\n月, 売上, 費用, 目標\n4月, 120, 80, 130\n5月, 150, 90, 130",
  "type（種類）: bar（棒）・stacked（積み上げ）・hbar（横棒）・line（折れ線）・area（面）・scatter（散布図）",
  "title: 題名　unit: 単位　line: 目標（棒グラフで、その系列だけを折れ線にする）",
  "values: on（値を書く）・off（書かない）　min: 0・max: 200（縦の軸の範囲）　width: 720・height: 360（大きさ）",
  "1 行目は見出し、1 列目は項目の名前です。散布図だけは、1 列目が横の値、2 列目からが縦の値です。空の欄は「値なし」です。",
  "系列は 8 つまで。単位の違う値は、グラフを分けて書いてください。",
];

// 色は系列の順に固定（色覚の違いでも隣どうしを見分けられる並び）
const SERIES = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"];
const INK = "#191919";
const INK2 = "#666666";
const GRID = "#e7e7e7";
const AXIS = "#c2c2c2";
const SURFACE = "#ffffff";
const TYPES = {
  bar: "bar", 棒: "bar", stacked: "stacked", 積み上げ: "stacked", hbar: "hbar", 横棒: "hbar",
  line: "line", 折れ線: "line", area: "area", 面: "area", scatter: "scatter", 散布図: "scatter",
};
const OPTIONS = ["type", "title", "unit", "line", "values", "min", "max", "width", "height"];

const escapeXml = (text) =>
  String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const round = (value) => Math.round(value * 100) / 100;
/** 字の幅の目安（全角 1・半角 0.56） */
const textWidth = (text, size) => [...String(text)].reduce((sum, c) => sum + (c.charCodeAt(0) > 0x2e7f ? 1 : 0.56), 0) * size;
const clip = (text, size, limit) => {
  let out = String(text);
  if (textWidth(out, size) <= limit) return out;
  while (out.length > 1 && textWidth(out + "…", size) > limit) out = [...out].slice(0, -1).join("");
  return out + "…";
};

function splitCsv(line) {
  if (/^\s*\|/.test(line)) return line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((cell) => cell.trim());
  if (line.includes("\t")) return line.split("\t").map((cell) => cell.trim());
  const cells = [];
  let cell = "";
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quoted) {
      if (c === '"' && line[i + 1] === '"') {
        cell += '"';
        i++;
      } else if (c === '"') {
        quoted = false;
      } else {
        cell += c;
      }
    } else if (c === '"' && cell.trim() === "") {
      cell = "";
      quoted = true;
    } else if (c === ",") {
      cells.push(cell.trim());
      cell = "";
    } else {
      cell += c;
    }
  }
  cells.push(cell.trim());
  return cells;
}

const readNumber = (cell) => {
  const text = String(cell || "").replace(/\*\*/g, "").replace(/[,\s¥￥$€]/g, "").replace(/^[△▲−]/, "-");
  const match = text.match(/^([-+]?\d*\.?\d+)([^\d]*)$/);
  return match ? Number(match[1]) : null;
};

/** ブロックを読む */
function readChart(code) {
  const options = {};
  const rows = [];
  for (const raw of code.split("\n")) {
    const line = raw.replace(/\r$/, "");
    if (line.trim() === "" || line.trim().startsWith("#")) continue;
    const option = rows.length === 0 && line.match(/^\s*([a-z]+)\s*:\s*(.*)$/);
    if (option && OPTIONS.includes(option[1])) {
      options[option[1]] = option[2].trim();
      continue;
    }
    if (/^\s*\|?[\s:|-]+\|?\s*$/.test(line) && line.includes("-")) continue; // 表の区切りの行
    rows.push(splitCsv(line));
  }
  const type = TYPES[options.type || "bar"];
  if (!type) throw new Error(`type「${options.type}」はありません（bar・stacked・hbar・line・area・scatter）`);
  if (rows.length < 2) throw new Error("見出しの行と、データの行が 1 行以上要ります");
  const [head, ...body] = rows;
  const series = head.slice(1).map((name, index) => ({
    name,
    color: SERIES[index],
    values: body.map((row) => readNumber(row[index + 1])),
  }));
  if (series.length === 0) throw new Error("値の列がありません（1 列目は項目の名前です）");
  if (series.length > SERIES.length) throw new Error(`系列は ${SERIES.length} 個までです。グラフを分けるか、まとめてください`);
  if (series.every((entry) => entry.values.every((value) => value === null))) throw new Error("数の値がありません");
  const asLine = (options.line || "").split(/[,、]/).map((name) => name.trim()).filter(Boolean);
  for (const name of asLine) {
    const found = series.find((entry) => entry.name === name);
    if (!found) throw new Error(`line の系列「${name}」がありません`);
    found.line = true;
  }
  const size = (key, fallback) => {
    const value = Number(options[key]);
    return options[key] && Number.isFinite(value) ? Math.min(2000, Math.max(200, value)) : fallback;
  };
  const limit = (key) => (options[key] === undefined ? null : readNumber(options[key]));
  return {
    type, series,
    labels: body.map((row) => row[0]),
    axis: head[0],
    title: options.title || "",
    unit: options.unit || "",
    values: options.values,
    min: limit("min"),
    max: limit("max"),
    width: size("width", 720),
    height: size("height", type === "hbar" ? 0 : 360),
  };
}

/** きりのよい目盛り */
function ticksOf(low, high, count) {
  if (low === high) {
    if (low === 0) high = 1;
    else if (low > 0) low = 0;
    else high = 0;
  }
  const raw = (high - low) / count;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((n) => n * power).find((n) => n >= raw * 0.999);
  const ticks = [];
  for (let n = Math.floor(low / step + 1e-9); n <= Math.ceil(high / step - 1e-9); n++) ticks.push(Number((n * step).toPrecision(12)));
  return ticks;
}

const formatValue = (value) => {
  const [whole, fraction] = String(Number(Math.abs(value).toPrecision(10))).split(".");
  return (value < 0 ? "-" : "") + whole.replace(/\B(?=(\d{3})+$)/g, ",") + (fraction ? "." + fraction : "");
};

const label = (x, y, text, { anchor = "start", size = 12, color = INK2, weight = "" } = {}) =>
  `<text x="${round(x)}" y="${round(y)}" text-anchor="${anchor}" font-size="${size}" fill="${color}"${weight ? ` font-weight="${weight}"` : ""}>${escapeXml(text)}</text>`;
const line = (x1, y1, x2, y2, color) =>
  `<line x1="${round(x1)}" y1="${round(y1)}" x2="${round(x2)}" y2="${round(y2)}" stroke="${color}" stroke-width="1"/>`;

/** 値の端だけを丸めた棒 */
function bar(x, y, width, height, side, color) {
  if (width <= 0 || height <= 0) return "";
  const r = Math.min(4, width / 2, height / 2);
  const [l, t, right, b] = [round(x), round(y), round(x + width), round(y + height)];
  const paths = {
    top: `M${l},${b}V${t + r}Q${l},${t} ${l + r},${t}H${right - r}Q${right},${t} ${right},${t + r}V${b}Z`,
    bottom: `M${l},${t}V${b - r}Q${l},${b} ${l + r},${b}H${right - r}Q${right},${b} ${right},${b - r}V${t}Z`,
    right: `M${l},${t}H${right - r}Q${right},${t} ${right},${t + r}V${b - r}Q${right},${b} ${right - r},${b}H${l}Z`,
    left: `M${right},${t}H${l + r}Q${l},${t} ${l},${t + r}V${b - r}Q${l},${b} ${l + r},${b}H${right}Z`,
    none: `M${l},${t}H${right}V${b}H${l}Z`,
  };
  return `<path d="${paths[side]}" fill="${color}"/>`;
}

function draw(chart) {
  const { type, series, labels } = chart;
  const out = [];
  const horizontal = type === "hbar";
  const pad = 16;
  let top = pad;
  if (chart.title) {
    out.push(label(pad, top + 14, clip(chart.title, 16, chart.width - pad * 2), { size: 16, color: INK, weight: "bold" }));
    top += 28;
  }
  // 凡例（系列が 2 つ以上のとき）
  if (series.length > 1) {
    let x = pad;
    let y = top + 10;
    for (const entry of series) {
      const name = clip(entry.name, 12, chart.width - pad * 2 - 20);
      const wide = 18 + textWidth(name, 12) + 16;
      if (x + wide > chart.width - pad && x > pad) {
        x = pad;
        y += 20;
      }
      const stroke = type === "line" || entry.line;
      out.push(
        stroke
          ? `<line x1="${round(x)}" y1="${y - 4}" x2="${round(x + 12)}" y2="${y - 4}" stroke="${entry.color}" stroke-width="2"/>`
          : `<rect x="${round(x)}" y="${y - 10}" width="12" height="12" rx="3" fill="${entry.color}"/>`
      );
      out.push(label(x + 18, y, name));
      x += wide;
    }
    top = y + 14;
  }

  // 縦の軸の範囲
  const bars = type === "bar" || type === "stacked" || horizontal;
  const lows = [];
  const highs = [];
  labels.forEach((_, index) => {
    let plus = 0;
    let minus = 0;
    for (const entry of series) {
      const value = entry.values[index];
      if (value === null) continue;
      if (type === "stacked" && !entry.line) {
        if (value >= 0) plus += value;
        else minus += value;
      } else {
        lows.push(value);
        highs.push(value);
      }
    }
    lows.push(...(type === "stacked" ? [minus] : []));
    highs.push(...(type === "stacked" ? [plus] : []));
  });
  let low = Math.min(...lows);
  let high = Math.max(...highs);
  // 棒と面は 0 から始める（長さで読むため）。範囲の指定で 0 を外すこともさせない
  if (bars || type === "area") {
    low = Math.min(0, low, chart.min ?? 0);
    high = Math.max(0, high, chart.max ?? 0);
  } else {
    if (chart.min !== null) low = Math.min(low, chart.min);
    if (chart.max !== null) high = Math.max(high, chart.max);
  }
  const ticks = ticksOf(low, high, horizontal ? 6 : 5);
  low = ticks[0];
  high = ticks[ticks.length - 1];

  if (horizontal) {
    const thick = Math.max(8, Math.min(20, 26 - series.length * 3));
    const group = series.length * (thick + 2) + 12;
    const name = Math.min(chart.width * 0.35, Math.max(...labels.map((text) => textWidth(text, 12))) + 10);
    const left = pad + name;
    const right = chart.width - pad - 56;
    const bottom = top + labels.length * group + 4;
    const px = (value) => left + ((value - low) / (high - low)) * (right - left);
    for (const tick of ticks) {
      out.push(line(px(tick), top, px(tick), bottom, tick === 0 ? AXIS : GRID));
      out.push(label(px(tick), bottom + 16, formatValue(tick), { anchor: "middle", size: 11 }));
    }
    labels.forEach((text, index) => {
      const y = top + 6 + index * group;
      out.push(label(left - 8, y + (group - 12) / 2 + 4, clip(text, 12, name - 10), { anchor: "end", color: INK }));
      series.forEach((entry, at) => {
        const value = entry.values[index];
        if (value === null) return;
        const from = Math.min(px(0), px(value));
        const size = Math.abs(px(value) - px(0));
        out.push(bar(from, y + at * (thick + 2), size, thick, value >= 0 ? "right" : "left", entry.color));
        if (chart.values !== "off") {
          out.push(label(value >= 0 ? px(value) + 5 : px(0) + 5, y + at * (thick + 2) + thick / 2 + 4, formatValue(value), { size: 11 }));
        }
      });
    });
    if (chart.unit) out.push(label(right, bottom + 32, `単位: ${chart.unit}`, { anchor: "end", size: 11 }));
    return wrap(chart.width, bottom + (chart.unit ? 44 : 28), out);
  }

  const height = Math.max(chart.height, top + 140);
  if (chart.unit) {
    out.push(label(pad, top + 10, `（${chart.unit}）`, { size: 11 }));
    top += 18;
  }
  top += 8;
  const left = pad + Math.max(...ticks.map((tick) => textWidth(formatValue(tick), 11))) + 8;
  const right = chart.width - pad;
  const scatter = type === "scatter";
  const bottom = height - 28 - (scatter ? 18 : 0);
  const py = (value) => bottom - ((value - low) / (high - low)) * (bottom - top);
  for (const tick of ticks) {
    out.push(line(left, py(tick), right, py(tick), tick === 0 || tick === low ? AXIS : GRID));
    out.push(label(left - 6, py(tick) + 4, formatValue(tick), { anchor: "end", size: 11 }));
  }

  if (scatter) {
    const xs = labels.map(readNumber);
    const known = xs.filter((value) => value !== null);
    if (known.length === 0) throw new Error("散布図の 1 列目は数で書きます");
    const marks = ticksOf(Math.min(...known), Math.max(...known), 6);
    const px = (value) => left + 8 + ((value - marks[0]) / (marks[marks.length - 1] - marks[0])) * (right - left - 24);
    for (const mark of marks) out.push(label(px(mark), bottom + 16, formatValue(mark), { anchor: "middle", size: 11 }));
    out.push(label((left + right) / 2, bottom + 34, chart.axis, { anchor: "middle", size: 11 }));
    for (const entry of series) {
      entry.values.forEach((value, index) => {
        if (value === null || xs[index] === null) return;
        out.push(`<circle cx="${round(px(xs[index]))}" cy="${round(py(value))}" r="5" fill="${entry.color}" stroke="${SURFACE}" stroke-width="2"/>`);
      });
    }
    return wrap(chart.width, height, out);
  }

  const step = (right - left) / labels.length;
  const middle = (index) => left + step * (index + 0.5);
  // 項目の名前。入りきらなければ間引く
  const widest = Math.max(...labels.map((text) => textWidth(text, 11)));
  const every = Math.max(1, Math.ceil(Math.min(widest + 8, 96) / step));
  labels.forEach((text, index) => {
    if (index % every === 0) out.push(label(middle(index), bottom + 16, clip(text, 11, Math.max(step * every - 4, 20)), { anchor: "middle", size: 11 }));
  });

  const solid = type === "bar" || type === "stacked" ? series.filter((entry) => !entry.line) : [];
  const strokes = series.filter((entry) => !solid.includes(entry));
  if (type === "bar" && solid.length > 0) {
    const wide = Math.min(48, (step * 0.72 - 2 * (solid.length - 1)) / solid.length);
    const group = wide * solid.length + 2 * (solid.length - 1);
    labels.forEach((_, index) => {
      solid.forEach((entry, at) => {
        const value = entry.values[index];
        if (value === null) return;
        const x = middle(index) - group / 2 + at * (wide + 2);
        out.push(bar(x, Math.min(py(0), py(value)), wide, Math.abs(py(value) - py(0)), value >= 0 ? "top" : "bottom", entry.color));
        const text = formatValue(value);
        // 値は、指定したときか、系列が 1 つで字が収まるときに書く
        if (chart.values === "on" || (chart.values !== "off" && solid.length === 1 && textWidth(text, 11) < step - 4)) {
          out.push(label(x + wide / 2, value >= 0 ? py(value) - 5 : py(value) + 14, text, { anchor: "middle", size: 11 }));
        }
      });
    });
  } else if (type === "stacked") {
    const wide = Math.min(56, step * 0.64);
    labels.forEach((_, index) => {
      const base = { up: 0, down: 0 };
      const parts = solid.filter((entry) => entry.values[index]);
      for (const entry of parts) {
        const value = entry.values[index];
        const side = value > 0 ? "up" : "down";
        const from = base[side];
        base[side] += value;
        const last = parts.filter((other) => other.values[index] > 0 === value > 0).pop() === entry;
        const y = Math.min(py(from), py(base[side]));
        const size = Math.abs(py(value) - py(0));
        // 区切りのすき間（2 px）を空ける。値の端だけを丸める
        const gap = from === 0 ? 0 : Math.min(2, size / 2);
        out.push(bar(middle(index) - wide / 2, value > 0 ? y : y + gap, wide, size - gap, last ? (value > 0 ? "top" : "bottom") : "none", entry.color));
      }
      if (chart.values !== "off" && base.up > 0 && base.down === 0 && textWidth(formatValue(base.up), 11) < step - 4) {
        out.push(label(middle(index), py(base.up) - 5, formatValue(base.up), { anchor: "middle", size: 11 }));
      }
    });
  }

  for (const entry of strokes) {
    // 値の無い所で線を切る
    let run = [];
    const runs = [];
    entry.values.forEach((value, index) => {
      if (value === null) {
        if (run.length) runs.push(run);
        run = [];
      } else {
        run.push([round(middle(index)), round(py(value)), value]);
      }
    });
    if (run.length) runs.push(run);
    for (const points of runs) {
      const path = points.map(([x, y], index) => `${index ? "L" : "M"}${x},${y}`).join("");
      if (type === "area") {
        const zero = round(py(0));
        out.push(`<path d="${path}L${points[points.length - 1][0]},${zero}L${points[0][0]},${zero}Z" fill="${entry.color}" fill-opacity="0.18"/>`);
      }
      out.push(`<path d="${path}" fill="none" stroke="${entry.color}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>`);
      if (points.length === 1 || labels.length <= 24) {
        for (const [x, y] of points) out.push(`<circle cx="${x}" cy="${y}" r="4" fill="${entry.color}" stroke="${SURFACE}" stroke-width="1.5"/>`);
      }
      if (chart.values === "on") {
        for (const [x, y, value] of points) out.push(label(x, y - 8, formatValue(value), { anchor: "middle", size: 11 }));
      }
    }
  }
  return wrap(chart.width, height, out);
}

const wrap = (width, height, parts) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${round(width)}" height="${round(height)}" viewBox="0 0 ${round(width)} ${round(height)}">` +
  `<rect width="100%" height="100%" fill="${SURFACE}"/>${parts.join("")}</svg>`;

host.preview.registerCodeBlock("chart", (code) => draw(readChart(code)));

host.commands.register("tools.chart.help", () => {
  host.ui.showPanel({ title: "グラフの書き方", items: HELP.map((text) => ({ type: "text", text })) });
});

const CHOICES = { 棒: "bar", 積み上げ棒: "stacked", 横棒: "hbar", 折れ線: "line", 面: "area", 散布図: "scatter" };

host.commands.register("tools.chart.insert", (values) => {
  const text = host.document.getText();
  const lines = text.split("\n");
  const at = host.document.getCaret().line - 1;
  const isTable = (index) => index >= 0 && index < lines.length && /\|/.test(lines[index]);
  if (!isTable(at)) {
    host.ui.notify("表の中にキャレットを置いてから実行してください。書き方は「グラフの書き方を表示」で見られます");
    return;
  }
  let start = at;
  let end = at;
  while (isTable(start - 1)) start--;
  while (isTable(end + 1)) end++;
  if (!values) {
    host.ui.showForm({
      title: "表からグラフを作成",
      submit: "作成",
      command: "tools.chart.insert",
      fields: [
        { key: "type", title: "種類", type: "select", options: Object.keys(CHOICES) },
        { key: "title", title: "題名" },
        { key: "unit", title: "単位" },
      ],
    });
    return;
  }
  const cr = lines[start].endsWith("\r") ? "\r" : "";
  const quote = (cell) => (/[",]/.test(cell) ? `"${cell.replace(/"/g, '""')}"` : cell);
  const rows = lines
    .slice(start, end + 1)
    .filter((row) => !/^\s*\|?[\s:|-]+\|?\s*$/.test(row))
    .map((row) => splitCsv(row.trim().startsWith("|") ? row : `|${row}`).map((cell) => quote(cell.replace(/\*\*/g, ""))).join(", "));
  const block = [`type: ${CHOICES[values.type]}`];
  if (values.title.trim()) block.push(`title: ${values.title.trim()}`);
  if (values.unit.trim()) block.push(`unit: ${values.unit.trim()}`);
  block.push(...rows);
  readChart(block.join("\n")); // 描けない表なら、入れる前に理由を出す
  lines.splice(end + 1, 0, ...["", "```chart", ...block, "```"].map((row) => row + cr));
  host.document.setText(lines.join("\n"));
  host.editor.revealLine(end + 3);
});
