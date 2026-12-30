// 見本のプラグイン（配色づくり）。使える API は ../mdview-plugin.d.ts と doc/プラグインの作り方.md を参照。
// @ts-check
/// <reference path="../mdview-plugin.d.ts" />

/** `#rgb`・`#rrggbb` を [r, g, b]（0〜255）にする。読めなければ null */
function parseHex(text) {
  let hex = text.trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{3}$/.test(hex)) {
    hex = hex.split("").map((c) => c + c).join("");
  }
  if (!/^[0-9a-fA-F]{6}$/.test(hex)) {
    return null;
  }
  const value = parseInt(hex, 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

/** 相対輝度（WCAG 2.x） */
function luminance(rgb) {
  const [r, g, b] = rgb.map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** コントラスト比（1〜21） */
function contrast(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** 比の判定（WCAG 2.x の本文の基準） */
function grade(ratio) {
  if (ratio >= 7) return "AAA";
  if (ratio >= 4.5) return "AA";
  if (ratio >= 3) return "大きな文字なら AA";
  return "不足";
}

const toHex = (rgb) => "#" + rgb.map((v) => v.toString(16).padStart(2, "0")).join("");
const HEX = /#(?:[0-9a-fA-F]{6}|[0-9a-fA-F]{3})\b/g;
const escape = (text) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

// 選んだ所にある 2 色のコントラスト比（許可: document.read）
mdview.commands.register("sample.color-tools.contrast", () => {
  const colors = (mdview.document.getSelection().match(HEX) || []).map(parseHex);
  if (colors.length < 2) {
    mdview.ui.notify("「#1f2328 #ffffff」のように 2 色を選んでください");
    return;
  }
  const ratio = contrast(colors[0], colors[1]);
  mdview.ui.notify(
    `${toHex(colors[0])} と ${toHex(colors[1])}: ${ratio.toFixed(2)} : 1（${grade(ratio)}）`
  );
});

// 文書に書いた色を、白と黒の地に対する比と並べてパネルに出す（許可: document.read）
mdview.commands.register("sample.color-tools.list", () => {
  const seen = new Map();
  for (const match of mdview.document.getText().match(HEX) || []) {
    const rgb = parseHex(match);
    if (rgb !== null) {
      const hex = toHex(rgb);
      seen.set(hex, (seen.get(hex) || 0) + 1);
    }
  }
  if (seen.size === 0) {
    mdview.ui.notify("文書に #rrggbb の色がありません");
    return;
  }
  const white = [255, 255, 255];
  const black = [0, 0, 0];
  const items = [];
  for (const [hex, count] of seen) {
    const rgb = parseHex(hex);
    const onWhite = contrast(rgb, white);
    const onBlack = contrast(rgb, black);
    items.push({
      type: "text",
      text: `${hex}（${count} 回）  白の地 ${onWhite.toFixed(2)}（${grade(onWhite)}）・黒の地 ${onBlack.toFixed(2)}（${grade(onBlack)}）`,
    });
    if (items.length >= 90) {
      items.push({ type: "text", text: `ほか ${seen.size - 90} 色` });
      break;
    }
  }
  mdview.ui.showPanel({ title: `文書の色（${seen.size} 色）`, items });
});

// ```colors のブロックを色見本にする。1 行に「#rrggbb 名前」（名前は省いてよい）
mdview.preview.registerCodeBlock("colors", (code) => {
  const rows = [];
  for (const line of code.split("\n")) {
    const match = line.trim().match(/^(#?[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?)\b\s*(.*)$/);
    const rgb = match ? parseHex(match[1]) : null;
    if (rgb !== null && match !== null) {
      rows.push({ rgb, name: match[2] });
    }
  }
  if (rows.length === 0) {
    throw new Error("「#rrggbb 名前」の行がありません");
  }
  const rowHeight = 40;
  const width = 560;
  const height = rows.length * rowHeight + 16;
  const white = [255, 255, 255];
  const black = [0, 0, 0];
  const body = rows
    .map((row, index) => {
      const y = 8 + index * rowHeight;
      const hex = toHex(row.rgb);
      const onWhite = contrast(row.rgb, white);
      const onBlack = contrast(row.rgb, black);
      // 見本の上の字は、読みやすいほう（白か黒）で書く
      const ink = onBlack >= onWhite ? "#000000" : "#ffffff";
      return [
        `<rect x="8" y="${y}" width="120" height="${rowHeight - 6}" rx="4" fill="${hex}" stroke="#888888" stroke-width="0.5"/>`,
        `<text x="68" y="${y + 22}" text-anchor="middle" font-size="12" font-family="monospace" fill="${ink}">${hex}</text>`,
        `<text x="140" y="${y + 15}" font-size="14" fill="#222222">${escape(row.name || hex)}</text>`,
        `<text x="140" y="${y + 31}" font-size="11" fill="#555555">白の地 ${onWhite.toFixed(2)}（${grade(onWhite)}）・黒の地 ${onBlack.toFixed(2)}（${grade(onBlack)}）</text>`,
      ].join("");
    })
    .join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}">` +
    `<rect width="100%" height="100%" fill="#ffffff"/>${body}</svg>`;
});
