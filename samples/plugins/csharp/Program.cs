// 見本のプラグイン（C#）。アプリとは標準入出力で 1 行 1 件の JSON をやりとりする。
// やりとりの決まりは doc/プラグインの作り方.md の「別のプロセスのプラグイン」。
//
// 組み方: このフォルダで `dotnet build -c Release`（plugin.json は bin/Release/net8.0/SamplePlugin.dll を起こす）

using System.Globalization;
using System.Text;
using System.Text.Json.Nodes;

// **標準出力は UTF-8（BOM 無し）で書く**。アプリは 1 行ずつ JSON として読む
Console.InputEncoding = new UTF8Encoding(false);
Console.OutputEncoding = new UTF8Encoding(false);

string? line;
while ((line = Console.ReadLine()) != null)
{
    if (string.IsNullOrWhiteSpace(line))
    {
        continue;
    }
    JsonNode request;
    try
    {
        request = JsonNode.Parse(line)!;
    }
    catch (Exception)
    {
        continue;
    }
    var id = request["id"]?.GetValue<long>() ?? 0;
    JsonObject reply;
    try
    {
        var result = Handle(request["method"]?.GetValue<string>() ?? "", request["params"] ?? new JsonObject());
        reply = new JsonObject { ["id"] = id, ["result"] = result };
    }
    catch (Exception error)
    {
        reply = new JsonObject { ["id"] = id, ["error"] = error.Message };
    }
    Console.WriteLine(reply.ToJsonString());
    Console.Out.Flush();
}

static JsonNode Handle(string method, JsonNode parameters)
{
    switch (method)
    {
        case "run":
            return Run(parameters["command"]?.GetValue<string>() ?? "", parameters["document"]);
        case "render":
            return new JsonObject { ["svg"] = Box(parameters["code"]?.GetValue<string>() ?? "") };
        default:
            throw new InvalidOperationException($"知らない頼みです: {method}");
    }
}

static JsonNode Run(string command, JsonNode? document)
{
    if (document is null)
    {
        throw new InvalidOperationException("文書を読む許可（document.read）がありません");
    }
    var text = document["text"]?.GetValue<string>() ?? "";
    var selection = document["selection"]?.GetValue<string>() ?? "";
    var effects = new JsonArray();
    switch (command)
    {
        case "sample.csharp.title":
            if (selection.Length == 0)
            {
                effects.Add(Notify("頭を大文字にする所を選んでください"));
                break;
            }
            Log($"選択 {selection.Length} 字を変換します");
            var titled = CultureInfo.InvariantCulture.TextInfo.ToTitleCase(selection.ToLowerInvariant());
            effects.Add(new JsonObject { ["type"] = "replaceSelection", ["text"] = titled });
            break;
        case "sample.csharp.stats":
            var headings = text.Split('\n').Count(row => row.StartsWith('#'));
            effects.Add(Notify($"見出しは {headings} 個です（C# で数えました）"));
            break;
        default:
            throw new InvalidOperationException($"知らない操作です: {command}");
    }
    return new JsonObject { ["effects"] = effects };
}

static JsonObject Notify(string text) => new() { ["type"] = "notify", ["text"] = text };

// 答えの前にログを出せる（プラグイン › スクリプトのログを見る）
static void Log(string text)
{
    Console.WriteLine(new JsonObject { ["method"] = "log", ["params"] = new JsonObject { ["text"] = text } }.ToJsonString());
}

// ```csbox のブロックを、枠で囲んだ文字にする
static string Box(string code)
{
    var lines = code.Replace("\r", "").Split('\n');
    var width = Math.Max(120, lines.Max(row => row.Length) * 14 + 40);
    var height = lines.Length * 22 + 28;
    var body = new StringBuilder();
    for (var index = 0; index < lines.Length; index++)
    {
        var escaped = lines[index].Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;");
        body.Append($"<text x=\"20\" y=\"{30 + index * 22}\" font-size=\"15\" fill=\"#222\">{escaped}</text>");
    }
    return $"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\">"
        + $"<rect x=\"2\" y=\"2\" width=\"{width - 4}\" height=\"{height - 4}\" rx=\"8\" fill=\"#fff8e6\" stroke=\"#d69e2e\" stroke-width=\"2\"/>"
        + body + "</svg>";
}
