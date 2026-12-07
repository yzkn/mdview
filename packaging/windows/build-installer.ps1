#Requires -Version 5.1
<#
.SYNOPSIS
    mdview の Windows インストーラを組む（B-3）。

.DESCRIPTION
    版数は Cargo.toml から取る。**2 か所に書くと必ず食い違う。**

    先に次が要る。
      - アイコン: cargo run --example make-icons
      - 実行ファイル: cargo build --release

    Inno Setup（ISCC.exe）が無ければ、入れ方を示して止まる。

.EXAMPLE
    pwsh -File packaging\windows\build-installer.ps1
#>
[CmdletBinding()]
param(
    # 既定は手元のリリースビルド
    [string]$SourceExe,
    [string]$OutputDir,
    # 端末用の入口（mdview.com として入れる。v2.1.3）。既定は SourceExe の隣
    [string]$ConsoleExe,
    # --- 別名で組む版のための差し替え（既定は mdview のまま） ---
    # アプリの名前（入れる実行ファイル・インストーラ・関連付けの名前になる）
    [string]$AppName,
    # AppId（{{GUID} の形）。**別名の版は必ず変える**（同じだと mdview と上書きし合う）
    [string]$AppId,
    # 版数（Cargo.toml の版数に印を足すとき）。数字 4 つのリソース用の版数は Cargo.toml から作る
    # **$Version とは名付けない**（PowerShell は大文字小文字を区別しないので、下の $version に上書きされる）
    [string]$DisplayVersion,
    # 添える文書のフォルダと、スタートメニューから開く文書（フォルダ内の相対パス）
    [string]$DocsDir,
    [string]$DocsEntry
)

$ErrorActionPreference = 'Stop'

$repo = Resolve-Path (Join-Path $PSScriptRoot '..\..')
if (-not $SourceExe) { $SourceExe = Join-Path $repo 'target\release\mdview.exe' }
if (-not $OutputDir) { $OutputDir = Join-Path $repo 'dist' }

# **ISCC へは絶対パスで渡す。**
#
# `.iss` の中の相対パスは、**スクリプトの置き場**（packaging\windows）を
# 基準に解かれる。呼び出し側の作業フォルダ基準ではない。相対のまま渡すと
# `packaging\windows\target\...` を探して「ファイルが無い」で落ちる
# （組み立ての試験で踏んだ。2026-10-05）。
#
# ここで直すのは、`Test-Path` は通ってしまうからである——PowerShell は
# 作業フォルダ基準で解くので、**落ちるのは ISCC まで進んでから**になる。
function Resolve-Full([string]$path) {
    if ([System.IO.Path]::IsPathRooted($path)) {
        return [System.IO.Path]::GetFullPath($path)
    }
    # **出力先はまだ無いことがある**ので Resolve-Path は使えない
    return [System.IO.Path]::GetFullPath((Join-Path (Get-Location).Path $path))
}

$SourceExe = Resolve-Full $SourceExe
$OutputDir = Resolve-Full $OutputDir
if (-not $ConsoleExe) { $ConsoleExe = Join-Path (Split-Path $SourceExe -Parent) 'mdview-console.exe' }
$ConsoleExe = Resolve-Full $ConsoleExe

function Fail([string]$message) {
    Write-Host "失敗: $message" -ForegroundColor Red
    exit 1
}

# --- 版数を取る（Cargo.toml が唯一の出どころ） ---
$cargo = Get-Content (Join-Path $repo 'Cargo.toml') -Encoding UTF8
$line = $cargo | Where-Object { $_ -match '^version\s*=' } | Select-Object -First 1
if (-not $line) { Fail 'Cargo.toml から version を取れない' }
$version = ($line -split '"')[1]
# **差し替えるのは Cargo.toml の版数から始まるもの（頭に「0.」を足して繰り下げたものも）だけ**（数字の部分を Cargo.toml とずらさない）
if ($DisplayVersion) {
    if (-not ($DisplayVersion.StartsWith($version) -or $DisplayVersion.StartsWith("0.$version"))) { Fail "-DisplayVersion（$DisplayVersion）が Cargo.toml の版数（$version）か 0.$version で始まらない" }
    $version = $DisplayVersion
}
if (-not $AppName) { $AppName = 'mdview' }
if ($AppName -ne 'mdview' -and -not $AppId) { Fail '-AppName を変えるときは -AppId も渡す（同じ AppId だと mdview と上書きし合う）' }
if ($DocsDir) {
    $DocsDir = Resolve-Full $DocsDir
    if (-not (Test-Path $DocsDir -PathType Container)) { Fail "文書のフォルダが無い: $DocsDir" }
    if ($DocsEntry -and -not (Test-Path (Join-Path $DocsDir $DocsEntry))) { Fail "文書の入口が無い: $DocsEntry" }
}

# `2.0.0-alpha.1` から数字だけを 4 つ取り出す（リソースに入れるため）
$numbers = [regex]::Matches($version, '\d+') | ForEach-Object { $_.Value }
while ($numbers.Count -lt 4) { $numbers += '0' }
$fileVersion = ($numbers[0..3]) -join '.'

Write-Host "版数: $version（リソース: $fileVersion）"

# --- 材料がそろっているか ---
if (-not (Test-Path $SourceExe)) {
    Fail "実行ファイルが無い: $SourceExe`n  cargo build --release を先に実行する"
}
# **端末用の入口も要る。** 無いと、端末で `mdview -v` と打ったときに待たれない
if (-not (Test-Path $ConsoleExe)) {
    Fail "端末用の入口が無い: $ConsoleExe`n  cargo build --release で mdview.exe と一緒に出来る"
}
$icon = Join-Path $repo 'assets\icons\mdview.ico'
if (-not (Test-Path $icon)) {
    Fail "アイコンが無い: $icon`n  cargo run --example make-icons を先に実行する"
}

# --- Inno Setup を探す ---
$iscc = Get-Command 'iscc.exe' -ErrorAction SilentlyContinue
if ($iscc) {
    $isccPath = $iscc.Source
} else {
    # **利用者ごとの置き場も見る。** winget は既定でそちらへ入れる。
    # **版の数字で決め打ちしない**（2026-10-13）。`Inno Setup 6` だけを見ていたため、
    # 7 が出て Chocolatey の版が上がると見つからなくなる。いちばん新しい版を使う
    $roots = @(${env:ProgramFiles(x86)}, $env:ProgramFiles, (Join-Path $env:LOCALAPPDATA 'Programs')) |
        Where-Object { $_ }
    $isccPath = $roots |
        ForEach-Object { Get-ChildItem -Path (Join-Path $_ 'Inno Setup *\ISCC.exe') -ErrorAction SilentlyContinue } |
        Sort-Object { [int]($_.Directory.Name -replace '\D', '') } -Descending |
        Select-Object -First 1 -ExpandProperty FullName
}
if (-not $isccPath) {
    Fail @"
Inno Setup が見つからない。次のいずれかで入れる。
  winget install --id JRSoftware.InnoSetup --silent
  choco install innosetup -y
"@
}

New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

$script = Join-Path $PSScriptRoot 'mdview.iss'
$defines = @(
    "/DMyAppVersion=$version",
    "/DMyFileVersion=$fileVersion",
    "/DMySourceExe=$SourceExe",
    "/DMyConsoleExe=$ConsoleExe",
    "/DMyOutputDir=$OutputDir",
    "/DMyAppName=$AppName"
)
if ($AppId) { $defines += "/DMyAppId=$AppId" }
if ($DocsDir) { $defines += "/DMyDocsDir=$DocsDir" }
if ($DocsDir -and $DocsEntry) { $defines += "/DMyDocsEntry=$DocsEntry" }
& $isccPath @defines $script

if ($LASTEXITCODE -ne 0) { Fail "ISCC が終了コード $LASTEXITCODE で失敗した" }

$setup = Join-Path $OutputDir "$AppName-$version-windows-x86_64-setup.exe"
if (-not (Test-Path $setup)) { Fail "出来たはずの $setup が無い" }

$size = [math]::Round((Get-Item $setup).Length / 1MB, 1)
Write-Host "作った: $setup（$size MB）" -ForegroundColor Green
