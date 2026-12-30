"""Word・Excel との変換。

Word は Pandoc（別に入れるもの）で変換する。Excel の読み書きは標準ライブラリだけで行う（値だけを扱い、書式やグラフは扱わない）。
既にあるファイルは、保存先の選択で確かめたもの（Word・Excel の出力）だけを置き換える。取り込みでは新しい名前を付ける。
"""

from __future__ import annotations

import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree
from xml.sax.saxutils import escape

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8", newline="\n")

NO_WINDOW = 0x08000000 if os.name == "nt" else 0
TIMEOUT = 27  # アプリは 30 秒で打ち切る
MAX_PART = 100 * 1024 * 1024  # 展開した後の 1 部分の上限（壊れた・悪意のある ZIP への備え）
MAX_ROWS = 5000


# ---- 共通

def notify(text: str) -> dict:
    return {"type": "notify", "text": text}


def outside_fences(text: str, change) -> str:
    """コードブロックの外の行だけを書き換える"""
    out, fence = [], None
    for line in text.split("\n"):
        mark = re.match(r"\s*(`{3,}|~{3,})", line)
        if fence:
            if mark and mark[1][0] == fence[0] and len(mark[1]) >= len(fence):
                fence = None
        elif mark:
            fence = mark[1]
        else:
            line = change(line)
        out.append(line)
    return "\n".join(out)


def free_path(path: Path) -> Path:
    """まだ無い名前にする（既にあるファイルを置き換えない）"""
    for n in range(1, 1000):
        candidate = path if n == 1 else path.with_name(f"{path.stem}-{n}{path.suffix}")
        if not candidate.exists():
            return candidate
    raise ValueError(f"{path.name} に使える名前がありません")


def target_path(value: str, suffix: str) -> Path:
    if not value.strip():
        raise ValueError("保存先を指定してください")
    path = Path(value.strip())
    if not path.is_absolute():
        raise ValueError("保存先はフォルダーから指定してください")
    if path.suffix.lower() != suffix:
        path = path.with_name(path.name + suffix)
    if not path.parent.is_dir():
        raise ValueError(f"フォルダー {path.parent} がありません")
    return path


# ---- Word

def pandoc(settings: dict, args: list[str], source: str | None = None, cwd: Path | None = None) -> str:
    program = (settings.get("pandoc") or "").strip() or shutil.which("pandoc")
    if not program:
        raise ValueError("Pandoc が見つかりません。Pandoc を入れるか、このプラグインの「設定…」で場所を指定してください")
    try:
        result = subprocess.run([program, *args], input=None if source is None else source.encode("utf-8"),
                                stdin=subprocess.DEVNULL if source is None else None,
                                capture_output=True, timeout=TIMEOUT, creationflags=NO_WINDOW,
                                cwd=cwd, check=False)
    except subprocess.TimeoutExpired:
        raise ValueError(f"{TIMEOUT} 秒以内に変換が終わりませんでした") from None
    except OSError as error:
        raise ValueError(f"Pandoc を起動できません（{error}）") from None
    messages = result.stderr.decode("utf-8", "replace").strip()
    if result.returncode != 0:
        raise ValueError(f"Pandoc のエラー: {messages[:400] or '理由は出力されませんでした'}")
    if messages:
        print(json.dumps({"method": "log", "params": {"text": messages}}, ensure_ascii=False), flush=True)
    return result.stdout.decode("utf-8", "replace")


PAGE_BREAK = '\n```{=openxml}\n<w:p><w:r><w:br w:type="page"/></w:r></w:p>\n```\n'


def export_docx(document: dict, args: dict | None, settings: dict) -> list[dict]:
    path = document.get("path")
    if args is None:
        default = str(Path(path).with_suffix(".docx")) if path else ""
        return [{"type": "form", "form": {
            "title": "Word に出力", "submit": "出力", "command": "tools.office.export-docx",
            "description": "Mermaid などの図は、コードのまま出力します",
            "fields": [
                {"key": "target", "title": "保存先", "type": "saveFile", "extensions": ["docx"], "default": default},
                {"key": "overwrite", "title": "同じ名前のファイルがあれば置き換える", "type": "boolean"},
            ]}}]
    target = target_path(args["target"], ".docx")
    if target.exists() and not args.get("overwrite"):
        raise ValueError(f"{target.name} はすでにあります。置き換えるときは「置き換える」をオンにしてください")
    text = document["text"]
    links = 0

    def change(line: str) -> str:
        nonlocal links
        if re.fullmatch(r"\s*<!--\s*pagebreak\s*-->\s*", line):
            return PAGE_BREAK
        if not settings.get("remoteImages"):
            line, count = re.subn(r"!\[([^\]]*)\]\((https?://[^)\s]+)[^)]*\)",
                                  lambda m: f"[{m[1] or m[2]}]({m[2]})", line)
            links += count
            line, count = re.subn(r"<img\b[^>]*\bsrc=[\"']?https?://[^>]*>", "", line, flags=re.IGNORECASE)
            links += count
        return line

    text = outside_fences(text, change)
    command = ["-f", "gfm+raw_attribute+yaml_metadata_block+tex_math_dollars+footnotes", "-t", "docx",
               "-o", str(target)]
    reference = (settings.get("reference") or "").strip()
    if reference:
        if not Path(reference).is_file():
            raise ValueError(f"設定の Word のひな形「{reference}」が見つかりません")
        if target.exists() and os.path.samefile(reference, target):
            raise ValueError("保存先が Word のひな形と同じです。別の名前にしてください")
        command += ["--reference-doc", reference]
    if settings.get("toc"):
        command += ["--toc", "-M", "toc-title=目次"]
    if settings.get("numbers"):
        command.append("--number-sections")
    folder = Path(path).parent if path else None
    if folder:
        command += ["--resource-path", str(folder)]
    pandoc(settings, command, text, folder)
    note = f"（Web 上の画像 {links} 個は取得せず、リンクにしました）" if links else ""
    return [notify(f"{target} に出力しました{note}")]


def import_docx(source: Path, document: dict, settings: dict, output: Path | None) -> tuple[str, str]:
    base = output.parent if output else Path(document["path"]).parent if document.get("path") else None
    if base is None:
        raise ValueError("Word の画像を置く場所が決まりません。先に文書を保存するか、「新しいファイルに保存」を選んでください")
    media = f"images/{re.sub(r'[^0-9A-Za-z_-]+', '-', source.stem).strip('-') or 'word'}"
    folder = base / media
    folder = free_path(folder)
    relative = folder.relative_to(base).as_posix()
    text = pandoc(settings, ["-f", "docx", "-t", "gfm-raw_html-tex_math_gfm+tex_math_dollars", "--wrap=none", f"--extract-media={relative}",
                             str(source)], cwd=base)
    return text.replace("\r\n", "\n"), f"画像は {relative} に置きました" if folder.is_dir() else ""


# ---- Excel を読む

MAIN = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
REL = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
PACKAGE = "{http://schemas.openxmlformats.org/package/2006/relationships}"
DATE_FORMATS = {*range(14, 23), *range(27, 37), *range(45, 48), *range(50, 59)}


def read_part(book: zipfile.ZipFile, name: str) -> ElementTree.Element | None:
    try:
        info = book.getinfo(name)
    except KeyError:
        return None
    if info.file_size > MAX_PART:
        raise ValueError(f"{name} が大きすぎて読めません")
    data = book.read(info)
    if b"<!DOCTYPE" in data[:4096]:  # Excel のファイルには無い。実体の展開を使う攻撃への備え
        raise ValueError(f"{name} の形式が正しくありません")
    return ElementTree.fromstring(data)


def text_of(element: ElementTree.Element) -> str:
    # ふりがな（rPh）は除く
    return "".join(node.text or "" for node in element.findall(f"{MAIN}t")) + "".join(
        node.text or "" for run in element.findall(f"{MAIN}r") for node in run.findall(f"{MAIN}t"))


def is_date_format(code: str) -> bool:
    plain = re.sub(r'"[^"]*"|\\.|\[[^\]]*\]', "", code.split(";")[0]).lower()
    return bool(re.search(r"[ymdhs]", plain)) and "general" not in plain


def show_number(raw: str, style: int, dates: set[int], percents: set[int], since1904: bool) -> str:
    number = float(raw)
    if style in dates and 0 <= number < 2958466:
        day = datetime.datetime(1904, 1, 1) if since1904 else datetime.datetime(1899, 12, 30)
        value = day + datetime.timedelta(seconds=round(number * 86400))
        if number < 1:
            return value.strftime("%H:%M")
        return value.strftime("%Y-%m-%d") if number == int(number) else value.strftime("%Y-%m-%d %H:%M")
    if style in percents:
        return f"{number * 100:.10g}%"
    return f"{number:.15g}" if abs(number) < 1e15 else raw


def column_index(reference: str) -> int:
    letters = re.match(r"[A-Z]+", reference)
    index = 0
    for letter in letters[0] if letters else "A":
        index = index * 26 + ord(letter) - 64
    return index - 1


def read_workbook(path: Path) -> list[tuple[str, list[list[str]]]]:
    try:
        book = zipfile.ZipFile(path)
    except zipfile.BadZipFile:
        raise ValueError("Excel のファイルとして読めません（.xls は .xlsx で保存し直してください）") from None
    with book:
        workbook = read_part(book, "xl/workbook.xml")
        relations = read_part(book, "xl/_rels/workbook.xml.rels")
        if workbook is None or relations is None:
            raise ValueError("Excel のファイルとして読めません")
        targets = {item.get("Id"): item.get("Target", "") for item in relations.iter(f"{PACKAGE}Relationship")}
        shared_part = read_part(book, "xl/sharedStrings.xml")
        shared = [] if shared_part is None else [text_of(item) for item in shared_part.findall(f"{MAIN}si")]
        dates, percents = set(), set()
        styles = read_part(book, "xl/styles.xml")
        if styles is not None:
            custom = {int(item.get("numFmtId", "0")): item.get("formatCode", "") for item in styles.iter(f"{MAIN}numFmt")}
            formats = styles.find(f"{MAIN}cellXfs")
            for index, item in enumerate(formats if formats is not None else []):
                number = int(item.get("numFmtId", "0"))
                code = custom.get(number, "")
                if number in DATE_FORMATS or (code and is_date_format(code)):
                    dates.add(index)
                elif number in (9, 10) or code.split(";")[0].endswith("%"):
                    percents.add(index)
        properties = workbook.find(f"{MAIN}workbookPr")
        since1904 = properties is not None and properties.get("date1904") in ("1", "true")
        sheets = []
        for sheet in workbook.iter(f"{MAIN}sheet"):
            if sheet.get("state", "visible") != "visible":
                continue
            target = targets.get(sheet.get(f"{REL}id"), "")
            name = target.lstrip("/") if target.startswith("/") else f"xl/{target}"
            part = read_part(book, name)
            if part is None:
                continue
            rows: list[list[str]] = []
            for row in part.iter(f"{MAIN}row"):
                if len(rows) >= MAX_ROWS:
                    raise ValueError(f"シート「{sheet.get('name')}」の行が多すぎます（{MAX_ROWS} 行まで）")
                cells: list[str] = []
                for cell in row.findall(f"{MAIN}c"):
                    at = column_index(cell.get("r", "")) if cell.get("r") else len(cells)
                    if at > 16384:
                        continue
                    cells += [""] * (at + 1 - len(cells))
                    kind, value = cell.get("t", "n"), cell.find(f"{MAIN}v")
                    raw = value.text or "" if value is not None else ""
                    if kind == "s" and raw:
                        cells[at] = shared[int(raw)]
                    elif kind == "inlineStr":
                        inline = cell.find(f"{MAIN}is")
                        cells[at] = text_of(inline) if inline is not None else ""
                    elif kind == "b":
                        cells[at] = "TRUE" if raw == "1" else "FALSE"
                    elif kind == "n" and raw:
                        cells[at] = show_number(raw, int(cell.get("s", "0")), dates, percents, since1904)
                    else:
                        cells[at] = raw
                rows.append(cells)
            sheets.append((sheet.get("name", ""), trim(rows)))
        return sheets


def trim(rows: list[list[str]]) -> list[list[str]]:
    """空の行と、どの行も空の列を除き、長さをそろえる"""
    rows = [row for row in rows if any(cell.strip() for cell in row)]
    size = max((len(row) for row in rows), default=0)
    rows = [row + [""] * (size - len(row)) for row in rows]
    used = [at for at in range(size) if any(row[at].strip() for row in rows)]
    return [[row[at] for at in used] for row in rows]


def markdown_table(rows: list[list[str]]) -> str:
    def cell(text: str) -> str:
        return re.sub(r"\r?\n", "<br>", text.strip()).replace("|", "\\|")

    def is_number(text: str) -> bool:
        return bool(re.fullmatch(r"-?[\d,]+(\.\d+)?%?", text.strip()))

    head, *body = rows
    aligns = []
    for at in range(len(head)):
        values = [row[at] for row in body if row[at].strip()]
        aligns.append("---:" if values and all(is_number(value) for value in values) else "---")
    lines = [head, aligns, *body]
    return "\n".join("| " + " | ".join(line if row is aligns else cell(line) for line in row) + " |" for row in lines)


# ---- 取り込み

PLACES = ["キャレットの位置に挿入", "新しいファイルに保存"]


def import_file(document: dict, args: dict | None, settings: dict) -> list[dict]:
    if args is None:
        return [{"type": "form", "form": {
            "title": "Word・Excel から取り込む", "submit": "取り込む", "command": "tools.office.import",
            "fields": [
                {"key": "source", "title": "ファイル", "type": "file", "extensions": ["docx", "xlsx", "xlsm"]},
                {"key": "sheet", "title": "シートの名前（Excel。省略するとすべてのシート）"},
                {"key": "place", "title": "取り込み先", "type": "select", "options": PLACES},
            ]}}]
    source = Path(args["source"].strip())
    if not args["source"].strip() or not source.is_file():
        raise ValueError("取り込むファイルを指定してください")
    output = free_path(source.with_suffix(".md")) if args["place"] == PLACES[1] else None
    kind = source.suffix.lower()
    note = ""
    if kind == ".docx":
        text, note = import_docx(source, document, settings, output)
    elif kind in (".xlsx", ".xlsm"):
        sheets = read_workbook(source)
        wanted = args["sheet"].strip()
        if wanted:
            names = [name for name, _ in sheets]
            sheets = [sheet for sheet in sheets if sheet[0] == wanted]
            if not sheets:
                raise ValueError(f"シート「{wanted}」がありません（あるのは {'・'.join(names)}）")
        parts = [(f"## {name}\n\n" if len(sheets) > 1 else "") + markdown_table(rows) for name, rows in sheets if rows]
        if not parts:
            raise ValueError("値のあるシートがありません")
        text = "\n\n".join(parts) + "\n"
    else:
        raise ValueError("取り込めるのは .docx・.xlsx・.xlsm です")
    if output is None:
        return [{"type": "insert", "text": text}, notify(f"{source.name} を取り込みました。{note}")]
    output.write_text(text, encoding="utf-8", newline="\n")
    return [{"type": "panel", "panel": {"title": "取り込みました", "items": [
        {"type": "link", "text": f"{output} を開く", "line": 1, "path": str(output)},
        *([{"type": "text", "text": note}] if note else [])]}}]


# ---- Excel に書く

def split_row(line: str) -> list[str]:
    body = line.strip()
    body = body[1:] if body.startswith("|") else body
    cells = [cell.strip().replace("\\|", "|") for cell in re.split(r"(?<!\\)\|", body)]
    return cells[:-1] if cells and cells[-1] == "" else cells


def read_tables(text: str) -> list[tuple[str, int, list[list[str]]]]:
    """文書の表（直前の見出し・行・中身）"""
    tables, heading, fence = [], "", None
    lines = text.split("\n")
    at = 0
    while at < len(lines):
        line = lines[at]
        mark = re.match(r"\s*(`{3,}|~{3,})", line)
        if fence:
            if mark and mark[1][0] == fence[0] and len(mark[1]) >= len(fence):
                fence = None
        elif mark:
            fence = mark[1]
        elif re.match(r"#{1,6}\s", line):
            heading = re.sub(r"^#+\s*|[*`]|\s#+\s*$", "", line).strip()
        elif "|" in line and at + 1 < len(lines) and "|" in lines[at + 1] and re.fullmatch(
                r"\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*", lines[at + 1]):
            start, rows = at, [split_row(line)]
            at += 2
            while at < len(lines) and "|" in lines[at] and not lines[at].lstrip().startswith("<!--"):
                rows.append(split_row(lines[at]))
                at += 1
            tables.append((heading, start + 1, rows))
            continue
        at += 1
    return tables


def plain(cell: str) -> str:
    cell = re.sub(r"<br\s*/?>", "\n", cell)
    cell = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", cell)
    return re.sub(r"<!--.*?-->|\*\*|__|`", "", cell).strip()


def letters(index: int) -> str:
    out = ""
    index += 1
    while index:
        index, rest = divmod(index - 1, 26)
        out = chr(65 + rest) + out
    return out


def sheet_xml(rows: list[list[str]]) -> str:
    out = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<worksheet xmlns='
           '"http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>']
    for y, row in enumerate(rows, 1):
        out.append(f'<row r="{y}">')
        for x, raw in enumerate(row):
            text, place = plain(raw), f"{letters(x)}{y}"
            number = text.replace(",", "")
            # 頭が 0 の番号（電話番号・社員番号）と 15 桁を超えるものは、文字のまま入れる
            if y > 1 and re.fullmatch(r"-?(0|[1-9]\d{0,14})(\.\d+)?", number):
                style = "" if "," not in text else ' s="3"' if "." in number else ' s="2"'
                out.append(f'<c r="{place}"{style}><v>{number}</v></c>')
            elif text:
                style = ' s="1"' if y == 1 else ""
                safe = escape(re.sub(r"[\x00-\x08\x0b\x0c\x0e-\x1f]", "", text))
                out.append(f'<c r="{place}" t="inlineStr"{style}><is><t xml:space="preserve">{safe}</t></is></c>')
        out.append("</row>")
    out.append("</sheetData></worksheet>")
    return "".join(out)


def write_workbook(path: Path, sheets: list[tuple[str, list[list[str]]]]) -> None:
    head = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
    office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    kinds = "application/vnd.openxmlformats-officedocument.spreadsheetml"
    numbers = range(1, len(sheets) + 1)
    parts = {
        "[Content_Types].xml": head + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        f'<Override PartName="/xl/workbook.xml" ContentType="{kinds}.sheet.main+xml"/>'
        f'<Override PartName="/xl/styles.xml" ContentType="{kinds}.styles+xml"/>'
        + "".join(f'<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{kinds}.worksheet+xml"/>'
                  for n in numbers) + "</Types>",
        "_rels/.rels": head + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        f'<Relationship Id="rId1" Type="{office}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": head + f'<workbook xmlns="{main}" xmlns:r="{office}"><sheets>'
        + "".join(f'<sheet name="{escape(name, {chr(34): "&quot;"})}" sheetId="{n}" r:id="rId{n}"/>'
                  for n, (name, _) in zip(numbers, sheets)) + "</sheets></workbook>",
        "xl/_rels/workbook.xml.rels": head
        + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        + "".join(f'<Relationship Id="rId{n}" Type="{office}/worksheet" Target="worksheets/sheet{n}.xml"/>'
                  for n in numbers)
        + f'<Relationship Id="rId{len(sheets) + 1}" Type="{office}/styles" Target="styles.xml"/></Relationships>',
        "xl/styles.xml": head + f'<styleSheet xmlns="{main}">'
        '<fonts count="2"><font><sz val="11"/><name val="Yu Gothic"/></font>'
        '<font><b/><sz val="11"/><name val="Yu Gothic"/></font></fonts>'
        '<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>'
        '<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>'
        '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
        '<cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'
        '<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>'
        '<xf numFmtId="3" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>'
        '<xf numFmtId="4" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>'
        '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>',
    }
    for n, (_, rows) in zip(numbers, sheets):
        parts[f"xl/worksheets/sheet{n}.xml"] = sheet_xml(rows)
    # 途中で失敗しても元のファイルを壊さないよう、書き終えてから置き換える
    temporary = path.with_name(path.name + ".tmp")
    try:
        with zipfile.ZipFile(temporary, "w", zipfile.ZIP_DEFLATED) as book:
            for name, text in parts.items():
                book.writestr(name, text)
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)


def export_xlsx(document: dict, args: dict | None) -> list[dict]:
    tables = read_tables(document["text"])
    if not tables:
        raise ValueError("文書に表がありません")
    here = (document.get("caret") or {}).get("line", 1)
    if args is None:
        path = document.get("path")
        return [{"type": "form", "form": {
            "title": "表を Excel に書き出す", "submit": "書き出す", "command": "tools.office.export-xlsx",
            "description": f"文書の表は {len(tables)} 個です。1 つの表を 1 枚のシートにします",
            "fields": [
                {"key": "which", "title": "書き出す表", "type": "select", "options": ["すべての表", "キャレットのある表"]},
                {"key": "target", "title": "保存先", "type": "saveFile", "extensions": ["xlsx"],
                 "default": str(Path(path).with_suffix(".xlsx")) if path else ""},
                {"key": "overwrite", "title": "同じ名前のファイルがあれば置き換える", "type": "boolean"},
            ]}}]
    if args["which"] == "キャレットのある表":
        tables = [table for table in tables if table[1] <= here <= table[1] + len(table[2])]
        if not tables:
            raise ValueError("表の中にキャレットを置いてから実行してください")
    target = target_path(args["target"], ".xlsx")
    if target.exists() and not args.get("overwrite"):
        raise ValueError(f"{target.name} はすでにあります。置き換えるときは「置き換える」をオンにしてください")
    sheets, taken = [], set()
    for number, (heading, _, rows) in enumerate(tables, 1):
        # シートの名前に使えない字を除き、31 字までにする
        base = re.sub(r"[\\/*?:\[\]]", " ", heading).strip(" '")[:26] or f"表{number}"
        name, n = base, 2
        while name.lower() in taken:
            name, n = f"{base} ({n})", n + 1
        taken.add(name.lower())
        sheets.append((name, rows))
    write_workbook(target, sheets)
    return [notify(f"表 {len(sheets)} 個を {target} に書き出しました")]


def handle(request: dict) -> dict:
    params = request.get("params") or {}
    command, args, settings = params.get("command"), params.get("args"), params.get("settings") or {}
    document = params.get("document") or {"text": "", "path": None}
    if command == "tools.office.export-docx":
        return {"effects": export_docx(document, args, settings)}
    if command == "tools.office.export-xlsx":
        return {"effects": export_xlsx(document, args)}
    if command == "tools.office.import":
        return {"effects": import_file(document, args, settings)}
    raise ValueError(f"知らない操作 {command}")


def main() -> None:
    for line in sys.stdin:
        if not line.strip():
            continue
        request_id = None
        try:
            request = json.loads(line)
            request_id = request.get("id")
            reply = {"id": request_id, "result": handle(request)}
        except Exception as error:  # 1 件の失敗でプロセスを落とさない
            reply = {"id": request_id, "error": str(error) or repr(error)}
        print(json.dumps(reply, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
