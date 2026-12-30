; mdview の Windows インストーラ（B-3 / B-4）。
;
; **利用者ごとに入れる。** %LOCALAPPDATA% へ置くので管理者権限が要らず、
; UAC も出ない。共用 PC で全利用者へ配る運用は採らない（§27.3）。
;
; **署名しない**（§27.4）。初回起動時に SmartScreen が出るため、
; 外し方を Release の説明文に入れる。
;
; 組み立て:
;   iscc /DMyAppVersion=2.0.0 /DMySourceExe=..\..\target\release\mdview.exe mdview.iss

#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
; **数字だけの版数。** `2.0.0-alpha.1` のような表記はリソースに入れられない
#ifndef MyFileVersion
  #define MyFileVersion "0.0.0.0"
#endif
#ifndef MySourceExe
  #define MySourceExe "..\..\target\release\mdview.exe"
#endif
; 端末用の入口（v2.1.3）。**mdview.com として本体の隣に入れる**
#ifndef MyConsoleExe
  #define MyConsoleExe "..\..\target\release\mdview-console.exe"
#endif
#ifndef MyOutputDir
  #define MyOutputDir "..\..\dist"
#endif

; **名前と AppId は別名で組む版のために差し替えられる**（build-installer.ps1 の -AppName / -AppId）。
; 別名の版は AppId を変える。同じだと、mdview と別名の版が上書きし合う
#ifndef MyAppName
  #define MyAppName "mdview"
#endif
#ifndef MyAppId
  #define MyAppId "{{8E4C1F26-9A3B-4D57-9E2A-6B1F0C5D7A84}"
#endif
#define MyAppExe MyAppName + ".exe"
; 添える文書のフォルダ（任意）。中身を {app}\docs へ入れ、スタートメニューに置く

[Setup]
; **AppId は変えない。** 変えると上書き更新ではなく二重に入る
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
VersionInfoVersion={#MyFileVersion}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; 置き場を選ばせる（既定のままでよい人はそのまま進める）
DisableDirPage=no
; **管理者権限を要らなくする**
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#MyOutputDir}
OutputBaseFilename={#MyAppName}-{#MyAppVersion}-windows-x86_64-setup
SetupIconFile=..\..\assets\icons\mdview.ico
UninstallDisplayIcon={app}\{#MyAppExe}
UninstallDisplayName={#MyAppName} {#MyAppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; 古い版が入っていれば先に消す
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
japanese.AssociateMd=.md / .markdown の「プログラムから開く」に {#MyAppName} を足す
english.AssociateMd=Add {#MyAppName} to the "Open with" list for .md / .markdown
japanese.ContextMenu=.md / .markdown の右クリックのメニューに「{#MyAppName} で開く」を足す
english.ContextMenu=Add "Open with {#MyAppName}" to the right-click menu for .md / .markdown
japanese.ContextMenuVerb={#MyAppName} で開く
english.ContextMenuVerb=Open with {#MyAppName}
japanese.LaunchAfter={#MyAppName} を起動する
english.LaunchAfter=Launch {#MyAppName}

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
; **関連付けは選択制。** 既定では付けない（他の道具を使っている人の邪魔をしない）
Name: "associate"; Description: "{cm:AssociateMd}"; Flags: unchecked
; 右クリックのメニュー（v2.2.0）。**既定で付ける。** 既定のアプリは変えないので、他の道具の邪魔をしない
Name: "contextmenu"; Description: "{cm:ContextMenu}"

[Files]
Source: "{#MySourceExe}"; DestDir: "{app}"; DestName: "{#MyAppExe}"; Flags: ignoreversion
; **端末から `mdview -v` と打つと、こちらが起きる**（.com は .exe より先に選ばれる）。
; 本体は GUI のアプリなので端末は終わりを待たないが、こちらはコンソールのアプリなので待つ
Source: "{#MyConsoleExe}"; DestDir: "{app}"; DestName: "{#MyAppName}.com"; Flags: ignoreversion
Source: "..\..\assets\icons\mdview-doc.ico"; DestDir: "{app}"; DestName: "{#MyAppName}-doc.ico"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
#ifdef MyDocsDir
Source: "{#MyDocsDir}\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs
#endif

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"; Tasks: desktopicon
#ifdef MyDocsDir
#ifdef MyDocsEntry
; 文書の入口をアプリ自身で開く（Markdown なので）
Name: "{autoprograms}\{#MyAppName} の使い方"; Filename: "{app}\{#MyAppExe}"; Parameters: """{app}\docs\{#MyDocsEntry}"""; WorkingDir: "{app}\docs"
#endif
#endif

[Registry]
; **HKCU へ書く。** 利用者ごとに入れるので、他の利用者へ影響しない
Root: HKCU; Subkey: "Software\Classes\{#MyAppName}.Document"; ValueType: string; ValueName: ""; ValueData: "Markdown 文書"; Flags: uninsdeletekey; Tasks: associate
Root: HKCU; Subkey: "Software\Classes\{#MyAppName}.Document\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppName}-doc.ico"; Flags: uninsdeletekey; Tasks: associate
Root: HKCU; Subkey: "Software\Classes\{#MyAppName}.Document\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" ""%1"""; Flags: uninsdeletekey; Tasks: associate

; 拡張子ごと。**既定の値は書き換えない。**
;
; 書き換えても効かず、しかも壊す。Windows 8 以降は `UserChoice`（利用者が
; 自分で選んだ関連付け）が優先されるため書いても無視され、消すときに
; `uninsdeletevalue` で**元から入っていた値まで消してしまう**。
; 実機で確かめたところ、`.md` にはすでに別の道具の関連付けと `UserChoice`
; が入っていた。
;
; 代わりに `OpenWithProgids` へ**足す**。「プログラムから開く」の一覧に出て、
; 既定にするかどうかは利用者が「設定 > アプリ > 既定のアプリ」で決める。
Root: HKCU; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppName}.Document"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
Root: HKCU; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppName}.Document"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate

; 「プログラムから開く」の一覧へ出す
; **親のキーごと消す。** 下の 2 つだけに付けると、消したあとに空の shell\open が残る
Root: HKCU; Subkey: "Software\Classes\Applications\{#MyAppExe}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\{#MyAppExe}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\{#MyAppExe}\SupportedTypes"; ValueType: string; ValueName: ".md"; ValueData: ""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\{#MyAppExe}\SupportedTypes"; ValueType: string; ValueName: ".markdown"; ValueData: ""; Flags: uninsdeletekey

; 「Windows のサインイン時に開始する」（v5.2.0）はアプリが書く。**ここでは書かず、アンインストールのときに消すだけ**
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#MyAppName}"; Flags: uninsdeletevalue dontcreatekey

; 右クリックのメニューの「mdview で開く」（v2.2.0）。
;
; **`SystemFileAssociations` に書く。** 拡張子の既定のアプリ（`UserChoice`）が何であっても出る。
; `.md` の ProgID の下に書くと、既定のアプリが別の道具のときに出ない。
; Windows 11 では「その他のオプションを確認」（Shift + F10）の中に出る
; （最初のメニューへ出すには、パッケージ化して IExplorerCommand を実装する必要がある）
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.md\shell\{#MyAppName}"; ValueType: string; ValueName: "MUIVerb"; ValueData: "{cm:ContextMenuVerb}"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.md\shell\{#MyAppName}"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#MyAppExe}"",0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.md\shell\{#MyAppName}\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" ""%1"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.markdown\shell\{#MyAppName}"; ValueType: string; ValueName: "MUIVerb"; ValueData: "{cm:ContextMenuVerb}"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.markdown\shell\{#MyAppName}"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#MyAppExe}"",0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.markdown\shell\{#MyAppName}\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" ""%1"""; Tasks: contextmenu

[Run]
Filename: "{app}\{#MyAppExe}"; Description: "{cm:LaunchAfter}"; Flags: nowait postinstall skipifsilent

[Code]
// **関連付けを変えたことをエクスプローラーへ知らせる。**
// 知らせないと、アイコンが次のログオンまで古いままになる
procedure SHChangeNotify(wEventId: Integer; uFlags: Cardinal;
  dwItem1, dwItem2: Cardinal);
  external 'SHChangeNotify@shell32.dll stdcall';

procedure RefreshShellIcons();
begin
  // SHCNE_ASSOCCHANGED / SHCNF_IDLIST
  SHChangeNotify($08000000, $0000, 0, 0);
end;

// **常駐しているプロセスを止める**（v5.2.0）。動いていると、実行ファイルを置き換えることも消すこともできない。
// 窓の名前は src/resident.rs と同じ。WM_CLOSE で、書きかけのメモを退避してから終わる
procedure StopResident();
var
  Wnd: HWND;
  I: Integer;
begin
  Wnd := FindWindowByClassName('{#MyAppName}-resident');
  if Wnd = 0 then
    Exit;
  PostMessage(Wnd, $0010, 0, 0);
  for I := 1 to 50 do
  begin
    if FindWindowByClassName('{#MyAppName}-resident') = 0 then
      Break;
    Sleep(100);
  end;
  // 窓が消えてからプロセスが終わるまで、少し待つ
  Sleep(300);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopResident();
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopResident();
  Result := True;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    RefreshShellIcons();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RefreshShellIcons();
end;
