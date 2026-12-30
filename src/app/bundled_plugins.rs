//! 付属のプラグイン（`assets/plugins`）。実行ファイルに埋め、メニューから置き場へ書き出す。
//!
//! **置いただけでは動かない**（どれも `enabledByDefault: false`）。使うものだけを「有効・無効の切り替え」で有効にする。
//! アプリを新しくして付属のものの版が上がったら、同じメニューで置き換える。手で書き換えてあったファイルは `.bak` に残す。

use std::path::Path;

/// 付属のプラグイン 1 つ（フォルダの名前・ファイルの名前と中身）
pub struct Bundled {
    pub folder: &'static str,
    pub files: &'static [(&'static str, &'static str)],
}

macro_rules! bundled {
    ($($folder:literal : [$($file:literal),+ $(,)?]),+ $(,)?) => {
        &[$(Bundled {
            folder: $folder,
            files: &[$((
                $file,
                include_str!(concat!("../../assets/plugins/", $folder, "/", $file)),
            )),+],
        }),+]
    };
}

/// 付属のものすべて
pub const ALL: &[Bundled] = bundled! {
    "chart": ["plugin.json", "main.js"],
    "diagrams": ["plugin.json", "diagrams.py"],
    "doc-template": ["plugin.json", "main.js"],
    "figure-number": ["plugin.json", "main.js"],
    "git-tools": ["plugin.json", "git_tools.py"],
    "office": ["plugin.json", "office.py"],
    "proofread": ["plugin.json", "main.js"],
    "redact": ["plugin.json", "main.js"],
    "table-calc": ["plugin.json", "main.js"],
    "tasks": ["plugin.json", "tasks.py"],
};

/// 定義に書いた版
fn version(manifest: &[u8]) -> Option<String> {
    mdview_core::plugin::parse_manifest(manifest)
        .ok()
        .map(|manifest| manifest.version)
}

impl Bundled {
    /// 置き場に無いか、版が違うか
    fn outdated(&self, dir: &Path) -> bool {
        let bundled = self
            .files
            .iter()
            .find(|(name, _)| *name == mdview_core::plugin::MANIFEST)
            .and_then(|(_, text)| version(text.as_bytes()));
        let placed = std::fs::read(dir.join(self.folder).join(mdview_core::plugin::MANIFEST))
            .ok()
            .and_then(|bytes| version(&bytes));
        placed != bundled
    }
}

/// 置き場に足りない・版の違う付属のプラグインの数
pub fn pending(dir: &Path) -> usize {
    ALL.iter().filter(|plugin| plugin.outdated(dir)).count()
}

/// 足りないもの・版の違うものを書き出す。**中身の違う元のファイルは `.bak` に残す**。書き出した数を返す
pub fn install(dir: &Path) -> std::io::Result<usize> {
    let mut count = 0;
    for plugin in ALL.iter().filter(|plugin| plugin.outdated(dir)) {
        let folder = dir.join(plugin.folder);
        std::fs::create_dir_all(&folder)?;
        // **定義は最後に書く**（途中で失敗したとき、版が揃ったように見せない）
        let (manifest, others): (Vec<_>, Vec<_>) = plugin
            .files
            .iter()
            .partition(|(name, _)| *name == mdview_core::plugin::MANIFEST);
        for (name, text) in others.into_iter().chain(manifest) {
            let path = folder.join(name);
            if let Ok(old) = std::fs::read(&path) {
                if old == text.as_bytes() {
                    continue;
                }
                std::fs::copy(&path, folder.join(format!("{name}.bak")))?;
            }
            std::fs::write(&path, text)?;
        }
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `assets/plugins` にあるものがすべて載っていて、書き出し・置き換え・バックアップができる
    #[test]
    fn bundled_plugins_are_written_and_updated() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("plugins");
        for entry in std::fs::read_dir(&source).unwrap().flatten() {
            if !entry.path().is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let plugin = ALL
                .iter()
                .find(|plugin| plugin.folder == name)
                .unwrap_or_else(|| panic!("{name} が一覧にない"));
            let files = std::fs::read_dir(entry.path())
                .unwrap()
                .flatten()
                .filter(|file| file.path().is_file())
                .count();
            assert_eq!(files, plugin.files.len(), "{name} のファイルの数");
        }

        let dir = std::env::temp_dir().join(format!(
            "{}-bundled-plugins-{}",
            mdview_core::APP_NAME,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(pending(&dir), ALL.len());
        assert_eq!(install(&dir).unwrap(), ALL.len());
        assert_eq!(pending(&dir), 0);
        assert_eq!(install(&dir).unwrap(), 0, "揃っていれば何もしない");
        // 古い版・手で書き換えたもの
        let manifest = dir.join("chart").join("plugin.json");
        std::fs::write(&manifest, r#"{"id":"x","name":"X","version":"0.0.1"}"#).unwrap();
        std::fs::write(dir.join("chart").join("main.js"), "// mine").unwrap();
        assert_eq!(pending(&dir), 1);
        assert_eq!(install(&dir).unwrap(), 1);
        assert_eq!(
            std::fs::read_to_string(dir.join("chart").join("main.js.bak")).unwrap(),
            "// mine"
        );
        assert_eq!(pending(&dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    use crate::app::plugin_script::{Effect, Host, Job, Outcome, Snapshot, Work};
    use mdview_core::plugin as def;
    use serde_json::{json, Value};

    fn catalog() -> def::Catalog {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("plugins");
        let off = def::load_dir(&dir).off;
        assert_eq!(off.len(), ALL.len(), "置いただけでは、どれも動かない");
        def::load_dir_switched(
            &dir,
            &def::Switches {
                enabled: off.iter().map(|(m, _)| m.id.clone()).collect(),
                disabled: Vec::new(),
            },
        )
    }

    /// 付属のプラグインと話す（処理系は使い回す）
    struct Bench {
        catalog: def::Catalog,
        host: Host,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                catalog: catalog(),
                host: Host::start().unwrap(),
            }
        }

        fn submit(
            &self,
            id: &str,
            work: Work,
            args: Option<Value>,
            settings: Value,
            snapshot: Snapshot,
        ) -> Outcome {
            let plugin = self
                .catalog
                .plugins
                .iter()
                .find(|p| p.manifest.id == id)
                .unwrap();
            let info = crate::app::plugins::read_script(plugin).unwrap();
            let settings = def::field::resolve(&plugin.settings, settings.as_object());
            let (reply, answer) = std::sync::mpsc::channel();
            self.host
                .submit(Job {
                    key: info.key,
                    source: info.source,
                    file_name: info.file_name,
                    permissions: info.permissions,
                    work,
                    snapshot,
                    args: args.map(|args| args.to_string()),
                    settings: Value::Object(settings).to_string(),
                    process: info.process,
                    reply: Box::new(move |outcome| {
                        let _ = reply.send(outcome);
                    }),
                })
                .unwrap();
            answer.recv().unwrap()
        }

        /// `<プラグイン>.<操作>` を動かす。失敗は試験の失敗
        fn run(
            &self,
            command: &str,
            args: Option<Value>,
            settings: Value,
            text: &str,
            line: usize,
        ) -> Vec<Effect> {
            let id = format!("tools.{}", command.split('.').next().unwrap());
            let outcome = self.submit(
                &id,
                Work::Command(format!("tools.{command}")),
                args,
                settings,
                Snapshot {
                    text: text.to_owned(),
                    line,
                    column: 1,
                    ..Snapshot::default()
                },
            );
            assert_eq!(outcome.error, None, "{command}: {outcome:?}");
            outcome.effects
        }
    }

    fn set_text(effects: &[Effect]) -> &str {
        effects
            .iter()
            .find_map(|effect| match effect {
                Effect::SetText(text) => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("setText が無い: {effects:?}"))
    }

    /// パネルに並んだ字
    fn panel_lines(effects: &[Effect]) -> Vec<String> {
        let json = effects
            .iter()
            .find_map(|effect| match effect {
                Effect::Panel(json) => Some(json),
                _ => None,
            })
            .unwrap_or_else(|| panic!("パネルが無い: {effects:?}"));
        let panel: Value = serde_json::from_str(json).unwrap();
        panel["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                let shown = item["text"].as_str().or(item["label"].as_str());
                shown.unwrap_or("").to_owned()
            })
            .collect()
    }

    fn has(lines: &[String], part: &str) -> bool {
        lines.iter().any(|line| line.contains(part))
    }

    /// 全部を有効にしても、読み込みの問題も打鍵・言語の重なりも無い（見本のプラグインと一緒でも）
    #[test]
    fn bundled_plugins_load_without_problems() {
        let catalog = catalog();
        assert_eq!(catalog.plugins.len(), ALL.len());
        let keymap = crate::app::keymap::Keymap::new(&std::collections::BTreeMap::new());
        let plugins = crate::app::plugins::Plugins::from_catalog(catalog, None);
        assert_eq!(plugins.problems(&keymap), Vec::<String>::new());
    }

    #[test]
    fn proofread_finds_and_fixes() {
        let bench = Bench::new();
        let text = "---\ntitle: サーバ\n---\n# サーバの設定\n\nサーバーを起動します。ユーザビリティは`サーバ`で見れる。\nＡＢＣ を設定することができます。サーバ を見ます。\n\n```\nサーバ\n```\n";
        let lines = panel_lines(&bench.run("proofread.check", None, json!({}), text, 1));
        assert!(has(&lines, "4 行目  「サーバ」→「サーバー」"), "{lines:?}");
        assert!(
            !has(&lines, "2 行目") && !has(&lines, "10 行目"),
            "{lines:?}"
        );
        assert!(
            has(&lines, "ら抜き言葉") && has(&lines, "全角の英数字"),
            "{lines:?}"
        );
        assert!(has(&lines, "「だ・である」調"), "{lines:?}");
        assert!(!has(&lines, "ユーザ」"), "別の語を指摘しない: {lines:?}");
        assert_eq!(
            lines.iter().filter(|l| l.starts_with("4 行目")).count(),
            1,
            "辞書と表記ゆれで二重に指摘しない: {lines:?}"
        );
        let fixed = bench.run("proofread.fix", None, json!({}), text, 1);
        assert_eq!(
            set_text(&fixed),
            "---\ntitle: サーバ\n---\n# サーバーの設定\n\nサーバーを起動します。ユーザビリティは`サーバ`で見られる。\nABC を設定できます。サーバー を見ます。\n\n```\nサーバ\n```\n"
        );
        // 前後を見る正規表現・語の除外・空白の決まり
        let text = "上出来です。それは出来ます。Rust は速い。\n";
        let fixed = bench.run(
            "proofread.fix",
            None,
            json!({ "spacing": "空けない" }),
            text,
            1,
        );
        assert_eq!(
            set_text(&fixed),
            "上出来です。それはできます。Rustは速い。\n"
        );
        let lines = panel_lines(&bench.run(
            "proofread.check",
            None,
            json!({ "ignore": "出来ます" }),
            text,
            1,
        ));
        assert!(has(&lines, "指摘はありません"), "{lines:?}");
    }

    #[test]
    fn figure_numbers_follow_the_order() {
        let bench = Bench::new();
        let text = "図 9<!-- @fig:b --> と<!-- @fig:none -->を参照。\r\n\r\n![全体](a.png)\r\n\r\n図 5 構成 <!-- fig:b -->\r\n\r\n| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n";
        let effects = bench.run("figure-number.update", None, json!({}), text, 1);
        assert_eq!(
            set_text(&effects),
            "図 1<!-- @fig:b --> と図 ?<!-- @fig:none -->を参照。\r\n\r\n![全体](a.png)\r\n\r\n図 1 構成 <!-- fig:b -->\r\n\r\n| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n"
        );
        let lines = panel_lines(&effects);
        assert!(has(&lines, "参照先がありません: fig:none"), "{lines:?}");
        assert!(has(&lines, "7 行目  見出しの無い表です"), "{lines:?}");
        let auto = bench.run("figure-number.auto", None, json!({}), text, 1);
        assert!(
            set_text(&auto).contains("\r\n\r\n表 1 <!-- tbl:tbl1 -->\r\n\r\n| a | b |"),
            "{auto:?}"
        );
        // 章ごとの番号・一覧
        let text = "# T\n## 一\n図 <!-- fig:a -->\n## 二\n**図 1-1 甲** <!-- fig:b -->\n\n";
        let list = bench.run(
            "figure-number.list",
            None,
            json!({ "numbering": "章ごと（図 2-1）" }),
            text,
            6,
        );
        let out = set_text(&list);
        assert!(out.contains("**図 2-1 甲** <!-- fig:b -->"), "{out}");
        assert!(
            out.contains("<!-- figure-list -->\n- 図 1-1 図\n- 図 2-1 甲\n<!-- /figure-list -->"),
            "{out}"
        );
        // フォームから
        let form = bench.run("figure-number.caption", None, json!({}), "a\n", 1);
        assert!(matches!(form.as_slice(), [Effect::Form(_)]), "{form:?}");
        let added = bench.run(
            "figure-number.caption",
            Some(json!({ "kind": "表", "title": "一覧", "id": "" })),
            json!({}),
            "a\n",
            1,
        );
        assert_eq!(set_text(&added), "a\n\n表 1 一覧 <!-- tbl:tbl1 -->\n");
        assert!(matches!(added.last(), Some(Effect::Reveal(to)) if to.line == 3));
        let reference = bench.run(
            "figure-number.reference",
            Some(json!({ "target": "表 1 一覧（tbl:tbl1）" })),
            json!({}),
            set_text(&added),
            1,
        );
        assert_eq!(
            reference,
            vec![Effect::Insert("表 1<!-- @tbl:tbl1 -->".to_owned())]
        );
    }

    #[test]
    fn redact_masks_and_restores() {
        let bench = Bench::new();
        // 値はどれも架空のもの（カードは検査用に公開されている番号）
        let text = "連絡先は user@corp.test と 03-0000-0000、user@corp.test。\n\
                    見本 a@example.com、版 1.2.3.4567、192.168.10.5\n\
                    password = hunter2222\nカード 4111 1111 1111 1111\n〒000-0000 東京都見本区見本1-1\n見本商事\n";
        let words = json!({ "words": "見本商事 => A社" });
        let lines = panel_lines(&bench.run("redact.check", None, words.clone(), text, 1));
        assert!(
            has(&lines, "メール 2 件") && has(&lines, "電話 1 件"),
            "{lines:?}"
        );
        assert!(
            has(&lines, "IP 1 件") && has(&lines, "カード 1 件"),
            "{lines:?}"
        );
        assert!(
            !has(&lines, "hunter2222"),
            "秘密はパネルに出さない: {lines:?}"
        );
        let masked = bench.run("redact.mask", None, words, text, 1);
        let masked = set_text(&masked);
        assert_eq!(
            masked,
            "連絡先は [メール1] と [電話1]、[メール1]。\n\
             見本 a@example.com、版 1.2.3.4567、[IP1]\n\
             password = [秘密1]\nカード [カード1]\n[住所1] [住所2]\nA社\n"
        );
        let restored = bench.run("redact.restore", None, json!({}), masked, 1);
        assert_eq!(set_text(&restored), text.replace("見本商事", "A社"));
        // 種類を選んだマスク・伏せ字
        let only = bench.run(
            "redact.mask",
            Some(json!({ "key": "ip" })),
            json!({ "style": "伏せ字（●●●●）" }),
            text,
            1,
        );
        assert_eq!(set_text(&only), text.replace("192.168.10.5", "●●●●"));
    }

    #[test]
    fn tables_are_calculated() {
        let bench = Bench::new();
        let text = "| 品目 | 単価 | 数量 | 金額 |\n|---|---:|---:|---:|\n| りんご | 1,200 | 3 | |\n| みかん | 80 | 10 | 1 |\n\n<!-- calc\n金額 = 単価 * 数量\n小計: 金額 = sum, 数量 = sum\n消費税: 金額 = floor(小計 * 0.1)\n合計: 金額 = 小計 + 消費税\n-->\n";
        let first = bench.run("table-calc.update", None, json!({}), text, 1);
        let out = set_text(&first).to_owned();
        assert_eq!(
            out,
            "| 品目   |  単価 | 数量 |  金額 |\n| ------ | ----: | ---: | ----: |\n| りんご | 1,200 |    3 | 3,600 |\n| みかん |    80 |   10 |   800 |\n| 小計   |       |   13 | 4,400 |\n| 消費税 |       |      |   440 |\n| 合計   |       |      | 4,840 |\n\n<!-- calc\n金額 = 単価 * 数量\n小計: 金額 = sum, 数量 = sum\n消費税: 金額 = floor(小計 * 0.1)\n合計: 金額 = 小計 + 消費税\n-->\n"
        );
        // もう一度でも変わらない
        let again = bench.run("table-calc.update", None, json!({}), &out, 1);
        assert!(matches!(again.as_slice(), [Effect::Notify(_)]), "{again:?}");
        // 書き損じは、表を変えずに行を示す
        let bad = text.replace("単価 * 数量", "単価 * 個数列");
        let effects = bench.run("table-calc.update", None, json!({}), &bad, 1);
        assert!(has(&panel_lines(&effects), "列「個数列」がありません"));
        assert!(!effects.iter().any(|e| matches!(e, Effect::SetText(_))));
        // フォームから集計と列を足す
        let plain = "| 名 | 点 |\n|---|---|\n| a | 1.5 |\n| b | 2.25 |\n";
        let form = bench.run("table-calc.total", None, json!({}), plain, 3);
        assert!(matches!(form.as_slice(), [Effect::Form(json)] if json.contains("\"点\"")));
        let total = bench.run(
            "table-calc.total",
            Some(json!({ "kind": "平均", "label": "", "columns": "点" })),
            json!({}),
            plain,
            3,
        );
        assert!(set_text(&total).contains("| 平均 | 1.88 |"), "{total:?}");
    }

    #[test]
    fn charts_become_pixels() {
        let bench = Bench::new();
        let draw = |code: &str| {
            bench.submit(
                "tools.chart",
                Work::Render {
                    language: "chart".to_owned(),
                    code: code.to_owned(),
                },
                None,
                json!({}),
                Snapshot::default(),
            )
        };
        let data = "title: 月別 <売上>\nunit: 万円\n月, 売上, 費用, 目標\n4月, \"1,200\", 80, 130\n5月, -150, 90, 130\n6月, , 85, 130\n";
        for kind in ["bar", "stacked", "hbar", "line", "area", "折れ線"] {
            let line = if kind == "bar" { "line: 目標\n" } else { "" };
            let outcome = draw(&format!("type: {kind}\n{line}{data}"));
            let svg = outcome
                .value
                .unwrap_or_else(|| panic!("{kind}: {:?}", outcome.error));
            assert!(
                svg.contains("月別 &lt;売上&gt;") && !svg.contains("NaN"),
                "{kind}: {svg}"
            );
            mdview_core::embed::diagram::rasterize(&svg).expect("画素にできる SVG");
        }
        let scatter = draw("type: scatter\n気温, 売上\n20, 5\n25.5, 8\n31, 14")
            .value
            .unwrap();
        assert_eq!(scatter.matches("<circle").count(), 3);
        mdview_core::embed::diagram::rasterize(&scatter).unwrap();
        // Markdown の表・1 つだけの値・全部 0
        for code in [
            "| a | b |\n|---|---|\n| x | 1 |",
            "a,b\nx,0\ny,0",
            "type: line\na,b\nx,5",
        ] {
            let outcome = draw(code);
            let svg = outcome
                .value
                .unwrap_or_else(|| panic!("{:?}", outcome.error));
            assert!(!svg.contains("NaN") && !svg.contains("Infinity"), "{svg}");
        }
        assert!(draw("type: pie\na,b\n1,2").error.unwrap().contains("pie"));
        // 表からブロックを作る
        let table = "| 月 | 売上 |\n|---|---|\n| 4月 | 10 |\n";
        let form = bench.run("chart.insert", None, json!({}), table, 1);
        assert!(matches!(form.as_slice(), [Effect::Form(_)]), "{form:?}");
    }

    #[test]
    fn templates_are_inserted_and_checked() {
        let bench = Bench::new();
        let form = bench.run(
            "doc-template.insert",
            None,
            json!({ "author": "甲" }),
            "",
            1,
        );
        let [Effect::Form(form)] = form.as_slice() else {
            panic!("{form:?}");
        };
        let form: Value = serde_json::from_str(form).unwrap();
        let date = form["fields"][3]["default"].as_str().unwrap();
        assert_eq!(date.len(), 10, "{date}");
        let made = bench.run(
            "doc-template.insert",
            Some(json!({ "name": "議事録", "title": "定例 $1", "author": "甲", "date": "2026-12-17" })),
            json!({}),
            "",
            1,
        );
        let text = set_text(&made).to_owned();
        assert!(
            text.starts_with("<!-- template: 議事録 -->\n\n# 定例 $1\n"),
            "{text}"
        );
        let broken = text.replace("## 決定事項", "## 決まったこと");
        let lines = panel_lines(&bench.run("doc-template.check", None, json!({}), &broken, 1));
        assert!(has(&lines, "必須の章「決定事項」がありません"), "{lines:?}");
        assert!(
            has(&lines, "書いていない項目") && has(&lines, "「場所」が空"),
            "{lines:?}"
        );
        // 自作のテンプレート
        let own = json!({ "custom": "=== 覚書\n# {{title}}\n\n## 要点\n" });
        let done = "<!-- template: 覚書 -->\n# a\n\n## 1. 要点\n\n済んだ\n";
        let lines = panel_lines(&bench.run("doc-template.check", None, own, done, 1));
        assert!(has(&lines, "書き残しもありません"), "{lines:?}");
    }

    /// 別のプロセスで動くもの。**Python が無いパソコンでは飛ばす**
    #[test]
    fn python_plugins_answer() {
        let python = if cfg!(windows) { "python" } else { "python3" };
        let ready = std::process::Command::new(python)
            .args(["-c", "import sys; sys.exit(sys.version_info < (3, 9))"])
            .status()
            .is_ok_and(|status| status.success());
        if !ready {
            eprintln!("Python 3.9 以降が無いので、Python のプラグインの試験を飛ばす");
            return;
        }
        let bench = Bench::new();
        let tasks = "- [ ] 送る @総務 due:2000-01-02\n- [x] 済\n- [ ] 期限なし\n";
        let lines = panel_lines(&bench.run("tasks.document", None, json!({}), tasks, 1));
        assert!(
            has(&lines, "残り 2 件・完了 1 件・期限切れ 1 件"),
            "{lines:?}"
        );
        assert!(has(&lines, "@総務  送る"), "{lines:?}");
        let form = bench.run("tasks.insert", None, json!({}), tasks, 1);
        assert!(matches!(form.as_slice(), [Effect::Form(_)]), "{form:?}");

        let form = bench.run(
            "office.export-xlsx",
            None,
            json!({}),
            "| a |\n|---|\n| 1 |\n",
            1,
        );
        assert!(matches!(form.as_slice(), [Effect::Form(_)]), "{form:?}");
        // 表を Excel に書き、読み戻す
        let file = std::env::temp_dir().join(format!(
            "{}-office-{}.xlsx",
            mdview_core::APP_NAME,
            std::process::id()
        ));
        let target = file.display().to_string();
        bench.run(
            "office.export-xlsx",
            Some(json!({ "which": "すべての表", "target": target, "overwrite": true })),
            json!({}),
            "# 表\n\n| 品目 | 数 |\n|---|---|\n| り\\|ん | 1,200 |\n| 番号 | 0012 |\n",
            1,
        );
        let back = bench.run(
            "office.import",
            Some(json!({ "source": target, "sheet": "", "place": "キャレットの位置に挿入" })),
            json!({}),
            "",
            1,
        );
        let _ = std::fs::remove_file(&file);
        assert_eq!(
            back.first(),
            Some(&Effect::Insert(
                "| 品目 | 数 |\n| --- | ---: |\n| り\\|ん | 1200 |\n| 番号 | 0012 |\n".to_owned()
            ))
        );

        let lines = panel_lines(&bench.run("diagrams.status", None, json!({}), "", 1));
        assert!(
            has(&lines, "Graphviz") && has(&lines, "PlantUML"),
            "{lines:?}"
        );
        // 保存していない文書では、理由を返す（プロセスは落ちない）
        for _ in 0..2 {
            let outcome = bench.submit(
                "tools.git-tools",
                Work::Command("tools.git-tools.history".to_owned()),
                None,
                json!({}),
                Snapshot::default(),
            );
            assert_eq!(
                outcome.error.as_deref(),
                Some("文書を保存してから実行してください")
            );
        }
    }
}
