//! 常駐とクイックメモ（v5.2.0 R-12。Windows だけ）。
//!
//! 窓は 1 ファイルごとに別のプロセスなので、通知領域とホットキーを受け持つプロセスを**1 つだけ**動かす
//! （`mdview --resident`）。このプロセスは iced も GPU も使わず、Win32 のメッセージを待つだけにする。
//!
//! **クイックメモは OS のテキスト入力（EDIT）で作り、このプロセスの中に置く**（OPEN-502）。アプリの窓を起こすと
//! 描けるまでに約 0.6 秒かかり（v2.2.2 の計測）、隠して待たせると待機中のメモリが 30 MB に収まらない。
//!
//! 設定はアプリの設定画面で変える。アプリは変えたあとに `sync` を呼び、起こす・止める・読み直させる。

/// 起動の引数
#[cfg(windows)]
pub const FLAG: &str = "--resident";

/// `sync` の答え: 常駐している
pub const RUNNING: u32 = 1;
/// クイックメモのホットキーを登録できなかった
pub const MEMO_FAILED: u32 = 2;
/// ウィンドウを前に出すホットキーを登録できなかった
pub const SHOW_FAILED: u32 = 4;

/// ホットキー（`Ctrl+Alt+M` の書き方）を、修飾キーの印と仮想キーに直す。
///
/// **修飾キーを 1 つ以上求める**（ほかのアプリの文字の入力を奪わない）。`Shift` だけも認めない
#[cfg(any(windows, test))]
pub fn parse_hotkey(text: &str) -> Option<(u32, u32)> {
    const ALT: u32 = 1;
    const CTRL: u32 = 2;
    const SHIFT: u32 = 4;
    const WIN: u32 = 8;
    let mut modifiers = 0;
    let mut key = None;
    for part in text.split('+') {
        let part = part.trim().to_ascii_uppercase();
        let modifier = match part.as_str() {
            "CTRL" | "CONTROL" => CTRL,
            "ALT" => ALT,
            "SHIFT" => SHIFT,
            "WIN" => WIN,
            _ => {
                if key.replace(virtual_key(&part)?).is_some() {
                    return None;
                }
                continue;
            }
        };
        if key.is_some() || modifiers & modifier != 0 {
            return None;
        }
        modifiers |= modifier;
    }
    (modifiers & (ALT | CTRL | WIN) != 0)
        .then_some(modifiers)
        .zip(key)
}

#[cfg(any(windows, test))]
fn virtual_key(name: &str) -> Option<u32> {
    let bytes = name.as_bytes();
    if let [one] = bytes {
        return one.is_ascii_alphanumeric().then_some(u32::from(*one));
    }
    if let Some(number) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&number).then_some(0x70 + number - 1);
    }
    Some(match name {
        "SPACE" => 0x20,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "INSERT" => 0x2D,
        "DELETE" => 0x2E,
        _ => return None,
    })
}

#[cfg(windows)]
pub use win::{run, sync};

#[cfg(windows)]
mod win {
    use std::cell::{Cell, RefCell};
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HWND, LPARAM, LRESULT, POINT,
        RECT, WPARAM,
    };
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateFontW, CreateSolidBrush, DeleteObject, MonitorFromRect, SetBkColor, SetTextColor,
        HBRUSH, HDC, HFONT, MONITOR_DEFAULTTONULL,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::HiDpi::{
        GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, RegisterHotKey, SetFocus, UnregisterHotKey, MOD_NOREPEAT, VK_CONTROL,
        VK_ESCAPE, VK_MENU, VK_RETURN,
    };
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    use super::{parse_hotkey, FLAG, MEMO_FAILED, RUNNING, SHOW_FAILED};
    use crate::io::settings::{Settings, ThemePreference};
    use crate::io::{memo, recover};
    use mdview_core::APP_NAME;

    /// 通知領域のアイコンから
    const TRAY: u32 = WM_APP + 1;
    /// アプリから: 設定を読み直し、`RUNNING` などの印を返す
    const RELOAD: u32 = WM_APP + 2;
    /// 退避の時刻
    const DRAFT_TIMER: usize = 1;
    const HOTKEY_MEMO: i32 = 1;
    const HOTKEY_SHOW: i32 = 2;

    const MENU_MEMO: usize = 1;
    const MENU_NEW: usize = 2;
    const MENU_QUIT: usize = 3;
    /// 最近使ったファイル（ここからの番号）
    const MENU_RECENT: usize = 100;

    // テキスト入力（EDIT）への指示。windows-sys では別の機能（Win32_UI_Controls）にあるので、ここに書く
    const EM_SETSEL: u32 = 0x00B1;
    const EM_SETLIMITTEXT: u32 = 0x00C5;

    /// 1 つのスレッドだけで使う。**Win32 の呼び出しの間は借りたままにしない**（呼び出しの中から窓の手続きに戻る）
    struct State {
        main: Cell<HWND>,
        memo: Cell<HWND>,
        edit: Cell<HWND>,
        hint: Cell<HWND>,
        font: Cell<HFONT>,
        small: Cell<HFONT>,
        brush: Cell<HBRUSH>,
        dark: Cell<bool>,
        /// メモを出す前に使っていたウィンドウ（隠したら戻す）
        before: Cell<HWND>,
        taskbar_created: Cell<u32>,
        failed: Cell<u32>,
        recent: RefCell<Vec<PathBuf>>,
    }

    thread_local! {
        static STATE: State = const { State {
            main: Cell::new(null_mut()),
            memo: Cell::new(null_mut()),
            edit: Cell::new(null_mut()),
            hint: Cell::new(null_mut()),
            font: Cell::new(null_mut()),
            small: Cell::new(null_mut()),
            brush: Cell::new(null_mut()),
            dark: Cell::new(false),
            before: Cell::new(null_mut()),
            taskbar_created: Cell::new(0),
            failed: Cell::new(0),
            recent: RefCell::new(Vec::new()),
        } };
    }

    fn get<T>(read: impl FnOnce(&State) -> T) -> T {
        STATE.with(read)
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// 受け持ちの窓の名前。**インストーラーもこの名前で探して止める**（packaging/windows/mdview.iss）
    fn class_name() -> String {
        format!("{APP_NAME}-resident")
    }

    fn find() -> HWND {
        unsafe { FindWindowW(wide(&class_name()).as_ptr(), null()) }
    }

    // --- アプリから呼ぶ ---

    /// 設定に合わせて、常駐を起こす・止める・読み直させる。返すのは `RUNNING` などの印。
    /// **待つことがあるので、画面のスレッドでは呼ばない**
    pub fn sync(resident: bool, at_sign_in: bool) -> Result<u32, String> {
        sign_in(resident && at_sign_in)
            .map_err(|code| format!("サインイン時の開始を設定できません（エラー {code}）"))?;
        let running = find();
        if !resident {
            if !running.is_null() {
                unsafe { PostMessageW(running, WM_CLOSE, 0, 0) };
            }
            return Ok(0);
        }
        if running.is_null() {
            let exe = std::env::current_exe().map_err(|error| error.to_string())?;
            std::process::Command::new(exe)
                .arg(FLAG)
                .spawn()
                .map_err(|error| format!("常駐を開始できません: {error}"))?;
        }
        for _ in 0..60 {
            let window = find();
            if !window.is_null() {
                let mut answer = 0_usize;
                let sent = unsafe {
                    SendMessageTimeoutW(window, RELOAD, 0, 0, SMTO_ABORTIFHUNG, 3000, &mut answer)
                };
                if sent != 0 {
                    return Ok(answer as u32);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Err("常駐を開始できません".to_owned())
    }

    /// サインイン時に開始するものの一覧（利用者ごと）
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn sign_in(on: bool) -> Result<(), u32> {
        let command = std::env::current_exe()
            .map(|exe| format!("\"{}\" {FLAG}", exe.display()))
            .map_err(|_| ERROR_FILE_NOT_FOUND)?;
        register(RUN_KEY, on.then_some(command.as_str()))
    }

    /// `command` があれば書き、無ければ消す
    fn register(key: &str, command: Option<&str>) -> Result<(), u32> {
        let (key, name) = (wide(key), wide(APP_NAME));
        let code = unsafe {
            match command {
                Some(command) => {
                    let value = wide(command);
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        key.as_ptr(),
                        name.as_ptr(),
                        REG_SZ,
                        value.as_ptr().cast(),
                        (value.len() * 2) as u32,
                    )
                }
                None => RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()),
            }
        };
        // 消すものが無いのは失敗ではない
        if code == 0 || (command.is_none() && code == ERROR_FILE_NOT_FOUND) {
            Ok(())
        } else {
            Err(code)
        }
    }

    // --- 常駐するプロセス ---

    /// 常駐する（`--resident`）。止められるまで戻らない
    pub fn run() -> i32 {
        unsafe {
            // **1 つだけ動かす。** 2 つ目は何もせずに終わる（握ったまま、終わるときに OS が離す）
            let name = wide(&format!("Local\\{}", class_name()));
            let mutex = CreateMutexW(null(), 0, name.as_ptr());
            if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
                return 0;
            }
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

            let instance = GetModuleHandleW(null());
            let class = wide(&class_name());
            let memo_class = wide(&format!("{}-memo", class_name()));
            let base = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                hInstance: instance,
                hIcon: icon(SM_CXICON),
                hIconSm: icon(SM_CXSMICON),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..std::mem::zeroed()
            };
            RegisterClassExW(&WNDCLASSEXW {
                lpfnWndProc: Some(main_proc),
                lpszClassName: class.as_ptr(),
                ..base
            });
            RegisterClassExW(&WNDCLASSEXW {
                lpfnWndProc: Some(memo_proc),
                lpszClassName: memo_class.as_ptr(),
                ..base
            });
            // エクスプローラーが作り直されたら、アイコンを出し直す
            get(|s| {
                s.taskbar_created
                    .set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()))
            });
            // 画面には出さない。**メッセージ専用の窓にはしない**（終了の知らせと TaskbarCreated が届かない）
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                wide(APP_NAME).as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if window.is_null() {
                return 1;
            }
            get(|s| s.main.set(window));
            add_tray_icon();
            reload();

            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                if memo_key(&message) {
                    continue;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            0
        }
    }

    unsafe fn icon(metric: SYSTEM_METRICS_INDEX) -> HICON {
        let size = GetSystemMetrics(metric);
        // 実行ファイルに埋めたアイコン（build.rs の 1 番）
        let own = LoadImageW(
            GetModuleHandleW(null()),
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            size,
            size,
            LR_SHARED,
        );
        if own.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            own
        }
    }

    unsafe fn tray_data() -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = get(|s| s.main.get());
        data.uID = 1;
        data
    }

    unsafe fn add_tray_icon() {
        let mut data = tray_data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = icon(SM_CXSMICON);
        for (slot, unit) in data.szTip.iter_mut().zip(wide(APP_NAME)) {
            *slot = unit;
        }
        Shell_NotifyIconW(NIM_ADD, &data);
    }

    /// 設定を読み直して、ホットキーを登録し直す
    unsafe fn reload() -> u32 {
        let settings = load_settings();
        let window = get(|s| s.main.get());
        let mut flags = RUNNING;
        for (id, text, failed) in [
            (HOTKEY_MEMO, &settings.aid.hotkey_memo.0, MEMO_FAILED),
            (HOTKEY_SHOW, &settings.aid.hotkey_show.0, SHOW_FAILED),
        ] {
            UnregisterHotKey(window, id);
            if text.trim().is_empty() {
                continue;
            }
            let registered = parse_hotkey(text).is_some_and(|(modifiers, key)| {
                RegisterHotKey(window, id, modifiers | MOD_NOREPEAT, key) != 0
            });
            if !registered {
                flags |= failed;
            }
        }
        get(|s| s.failed.set(flags));
        flags
    }

    fn load_settings() -> Settings {
        let _lock = Settings::lock();
        Settings::load()
    }

    unsafe extern "system" fn main_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            TRAY => match lparam as u32 {
                WM_LBUTTONUP => open_memo(),
                WM_RBUTTONUP | WM_CONTEXTMENU => tray_menu(window),
                _ => {}
            },
            RELOAD => return reload() as LRESULT,
            WM_HOTKEY => match wparam as i32 {
                HOTKEY_MEMO => open_memo(),
                HOTKEY_SHOW => show_last_window(),
                _ => {}
            },
            // インストーラーとサインアウト。**止めずに、書きかけを残して終わる**
            WM_QUERYENDSESSION => return 1,
            WM_ENDSESSION => {
                if wparam != 0 {
                    keep_draft();
                    Shell_NotifyIconW(NIM_DELETE, &tray_data());
                }
            }
            WM_CLOSE => quit(window),
            WM_DESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &tray_data());
                PostQuitMessage(0);
            }
            _ if message != 0 && message == get(|s| s.taskbar_created.get()) => add_tray_icon(),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        0
    }

    /// 書きかけを残して終わる。**壊す前に退避する**（メモの窓は、持ち主の `WM_DESTROY` より先に壊れる。
    /// そこで読むと空になり、退避したものまで消してしまう）
    unsafe fn quit(window: HWND) {
        keep_draft();
        DestroyWindow(window);
    }

    unsafe fn tray_menu(window: HWND) {
        let recent = load_settings().recent;
        let menu = CreatePopupMenu();
        let files = CreatePopupMenu();
        let add = |menu, flags, id: usize, label: &str| {
            AppendMenuW(menu, flags, id, wide(label).as_ptr());
        };
        add(menu, MF_STRING, MENU_MEMO, "クイックメモ");
        add(menu, MF_STRING, MENU_NEW, "新しいウィンドウ");
        for (index, path) in recent.iter().enumerate() {
            // `&` はアクセスキーの印なので重ねる
            let label = path.display().to_string().replace('&', "&&");
            add(files, MF_STRING, MENU_RECENT + index, &label);
        }
        let enabled = if recent.is_empty() { MF_GRAYED } else { 0 };
        add(
            menu,
            MF_POPUP | enabled,
            files as usize,
            "最近使ったファイル",
        );
        add(menu, MF_SEPARATOR, 0, "");
        add(menu, MF_STRING, MENU_QUIT, "常駐を終了");
        get(|s| *s.recent.borrow_mut() = recent);

        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // 前に出しておかないと、外を押してもメニューが閉じない
        SetForegroundWindow(window);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            0,
            window,
            null(),
        ) as usize;
        PostMessageW(window, WM_NULL, 0, 0);
        // 下の階層も一緒に消える
        DestroyMenu(menu);
        match chosen {
            0 => {}
            MENU_MEMO => open_memo(),
            MENU_NEW => open_window(None),
            MENU_QUIT => quit(window),
            index => {
                let path = get(|s| s.recent.borrow().get(index - MENU_RECENT).cloned());
                if let Some(path) = path {
                    open_window(Some(&path));
                }
            }
        }
    }

    unsafe fn open_window(path: Option<&Path>) {
        // 起こした窓が前に出られるようにする
        AllowSetForegroundWindow(ASFW_ANY);
        if let Err(error) = crate::app::spawn_window(path) {
            report(&format!("ウィンドウを開けません: {error}"));
        }
    }

    unsafe fn report(text: &str) {
        let owner = get(|s| s.memo.get());
        MessageBoxW(
            owner,
            wide(text).as_ptr(),
            wide(APP_NAME).as_ptr(),
            MB_OK | MB_ICONWARNING | MB_TOPMOST,
        );
    }

    /// 最後に使ったアプリの窓を前に出す。無ければ新しく開く
    unsafe fn show_last_window() {
        struct Search {
            pids: Vec<u32>,
            found: HWND,
        }
        // 上にある窓から順に来る（最後に使ったものが先）
        unsafe extern "system" fn visit(window: HWND, lparam: LPARAM) -> i32 {
            let search = &mut *(lparam as *mut Search);
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
                && GetWindowTextLengthW(window) > 0
                && search.pids.contains(&pid)
            {
                search.found = window;
                return 0;
            }
            1
        }
        let mut search = Search {
            pids: crate::ipc::registered(),
            found: null_mut(),
        };
        EnumWindows(Some(visit), &mut search as *mut Search as LPARAM);
        if search.found.is_null() {
            open_window(None);
            return;
        }
        if IsIconic(search.found) != 0 {
            ShowWindow(search.found, SW_RESTORE);
        }
        SetForegroundWindow(search.found);
    }

    // --- クイックメモ ---

    /// 位置と大きさを覚えるファイル
    fn place_file() -> Option<PathBuf> {
        crate::io::settings::settings_path().map(|path| path.with_file_name("memo-window.txt"))
    }

    fn read_place() -> Option<[i32; 4]> {
        let text = std::fs::read_to_string(place_file()?).ok()?;
        let mut numbers = text.split_whitespace().map(|n| n.parse::<i32>().ok());
        let place = [
            numbers.next()??,
            numbers.next()??,
            numbers.next()??,
            numbers.next()??,
        ];
        let [x, y, width, height] = place;
        if !(100..20_000).contains(&width) || !(80..20_000).contains(&height) {
            return None;
        }
        let rect = RECT {
            left: x,
            top: y,
            right: x.checked_add(width)?,
            bottom: y.checked_add(height)?,
        };
        // 画面の外（モニターを外した）なら使わない
        let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) };
        (!monitor.is_null()).then_some(place)
    }

    unsafe fn write_place() {
        let window = get(|s| s.memo.get());
        let mut rect: RECT = std::mem::zeroed();
        if window.is_null() || IsIconic(window) != 0 || GetWindowRect(window, &mut rect) == 0 {
            return;
        }
        if let Some(path) = place_file() {
            let text = format!(
                "{} {} {} {}\n",
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top
            );
            let _ = std::fs::write(path, text);
        }
    }

    unsafe fn open_memo() {
        let front = GetForegroundWindow();
        let memo = match get(|s| s.memo.get()) {
            window if window.is_null() => create_memo(),
            window => window,
        };
        if memo.is_null() {
            return;
        }
        if front != memo {
            get(|s| s.before.set(front));
        }
        if IsWindowVisible(memo) == 0 {
            apply_theme(memo);
        }
        ShowWindow(memo, SW_SHOWNORMAL);
        SetForegroundWindow(memo);
        SetFocus(get(|s| s.edit.get()));
    }

    unsafe fn create_memo() -> HWND {
        let class = wide(&format!("{}-memo", class_name()));
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME;
        let scale = |value: i32| value * GetDpiForSystem() as i32 / 96;
        let place = read_place();
        let [x, y, width, height] =
            place.unwrap_or([CW_USEDEFAULT, CW_USEDEFAULT, scale(440), scale(280)]);
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            wide("クイックメモ").as_ptr(),
            style,
            x,
            y,
            width,
            height,
            // 隠した窓を持ち主にすると、タスクバーに出ない
            get(|s| s.main.get()),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            return window;
        }
        let child = |class: &str, text: &str, style: u32| {
            CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                window,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        let edit = child(
            "EDIT",
            "",
            WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32,
        );
        let hint = child("STATIC", "Ctrl + Enter: 保存　　Esc: 隠す", 0);
        // 既定の上限（約 30,000 字）を外す
        SendMessageW(edit, EM_SETLIMITTEXT, 0, 0);
        // 前の内容（異常終了したときの分も）を戻す
        if let Some(draft) = recover::load_in(&memo::draft_dir()) {
            let text = draft.text.replace("\r\n", "\n").replace('\n', "\r\n");
            SetWindowTextW(edit, wide(&text).as_ptr());
            let end = GetWindowTextLengthW(edit);
            SendMessageW(edit, EM_SETSEL, end as usize, end as LPARAM);
        }
        get(|s| {
            s.memo.set(window);
            s.edit.set(edit);
            s.hint.set(hint);
        });
        set_fonts(window);
        arrange(window);
        window
    }

    unsafe fn set_fonts(window: HWND) {
        let dpi = GetDpiForWindow(window).max(96) as i32;
        let make = |points: i32| {
            CreateFontW(
                -points * dpi / 72,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1, // DEFAULT_CHARSET
                0,
                0,
                5, // CLEARTYPE_QUALITY
                0,
                wide("Yu Gothic UI").as_ptr(),
            )
        };
        let (font, small) = (make(11), make(9));
        let (edit, hint) = get(|s| (s.edit.get(), s.hint.get()));
        SendMessageW(edit, WM_SETFONT, font as usize, 1);
        SendMessageW(hint, WM_SETFONT, small as usize, 1);
        for old in get(|s| [s.font.replace(font), s.small.replace(small)]) {
            if !old.is_null() {
                DeleteObject(old);
            }
        }
    }

    unsafe fn arrange(window: HWND) {
        let mut rect: RECT = std::mem::zeroed();
        GetClientRect(window, &mut rect);
        let scale = |value: i32| value * GetDpiForWindow(window).max(96) as i32 / 96;
        let (edit, hint) = get(|s| (s.edit.get(), s.hint.get()));
        let (gap, bar) = (scale(8), scale(22));
        let width = (rect.right - gap).max(0);
        MoveWindow(edit, gap, gap, width, (rect.bottom - gap - bar).max(0), 1);
        MoveWindow(hint, gap, rect.bottom - bar + scale(2), width, bar, 1);
    }

    fn colors() -> (u32, u32) {
        // COLORREF は 0x00BBGGRR
        if get(|s| s.dark.get()) {
            (0x001E_1E1E, 0x00E6_E6E6)
        } else {
            (0x00FF_FFFF, 0x0020_2020)
        }
    }

    /// 配色を設定に合わせる（出すたび。明るい・暗いだけ）
    unsafe fn apply_theme(window: HWND) {
        let dark = match load_settings().theme {
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
            _ => matches!(dark_light::detect(), Ok(dark_light::Mode::Dark)),
        };
        get(|s| s.dark.set(dark));
        let value = i32::from(dark);
        // DWMWA_USE_IMMERSIVE_DARK_MODE
        DwmSetWindowAttribute(window, 20, (&value as *const i32).cast(), 4);
        let old = get(|s| s.brush.replace(CreateSolidBrush(colors().0)));
        if !old.is_null() {
            DeleteObject(old);
        }
    }

    unsafe fn memo_text() -> String {
        let edit = get(|s| s.edit.get());
        if edit.is_null() {
            return String::new();
        }
        let mut buffer = vec![0_u16; GetWindowTextLengthW(edit) as usize + 1];
        let length = GetWindowTextW(edit, buffer.as_mut_ptr(), buffer.len() as i32);
        String::from_utf16_lossy(&buffer[..length.max(0) as usize]).replace("\r\n", "\n")
    }

    /// 書きかけを退避する。空なら退避したものを消す
    unsafe fn keep_draft() {
        let memo = get(|s| s.memo.get());
        if memo.is_null() {
            return;
        }
        KillTimer(memo, DRAFT_TIMER);
        let text = memo_text();
        let dir = memo::draft_dir();
        let _ = if text.is_empty() {
            recover::clear_in(&dir)
        } else {
            recover::save_in(&dir, None, &text)
        };
    }

    unsafe fn hide_memo() {
        keep_draft();
        write_place();
        let (memo, before) = get(|s| (s.memo.get(), s.before.replace(null_mut())));
        ShowWindow(memo, SW_HIDE);
        if !before.is_null() && IsWindow(before) != 0 {
            SetForegroundWindow(before);
        }
    }

    /// 保存して、内容を消して隠す。**保存できなければ、内容を残して知らせる**
    unsafe fn save_memo() {
        let text = memo_text();
        if text.trim().is_empty() {
            hide_memo();
            return;
        }
        keep_draft();
        let Some(folder) = memo_folder() else {
            return;
        };
        let now = chrono::Local::now().format("%Y-%m-%d %H%M%S").to_string();
        match memo::save_new(&folder, &text, &now) {
            Ok(_) => {
                SetWindowTextW(get(|s| s.edit.get()), wide("").as_ptr());
                hide_memo();
            }
            Err(error) => report(&error),
        }
    }

    /// 保存先。決めていなければ（無くなっていても）選んでもらい、設定に書く
    unsafe fn memo_folder() -> Option<PathBuf> {
        let known = load_settings().aid.memo_folder.path();
        if let Some(folder) = known.filter(|folder| folder.is_dir()) {
            return Some(folder);
        }
        let memo = get(|s| s.memo.get());
        let chosen = rfd::FileDialog::new()
            .set_title("クイックメモの保存先のフォルダーを選択")
            .set_parent(&Parent(memo))
            .pick_folder();
        SetForegroundWindow(memo);
        SetFocus(get(|s| s.edit.get()));
        let folder = chosen?;
        // 読んでから書くまで、ほかのウィンドウに書かせない
        let _lock = Settings::lock();
        let mut settings = Settings::load();
        settings.aid.memo_folder = crate::io::aid_settings::Folder::new(&folder);
        if let Err(error) = settings.save() {
            report(&format!("保存先を設定に記録できません: {error}"));
        }
        Some(folder)
    }

    /// フォルダーを選ぶ画面の親
    struct Parent(HWND);

    impl raw_window_handle::HasWindowHandle for Parent {
        fn window_handle(
            &self,
        ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
            let hwnd = std::num::NonZeroIsize::new(self.0 as isize)
                .ok_or(raw_window_handle::HandleError::Unavailable)?;
            let raw = raw_window_handle::Win32WindowHandle::new(hwnd);
            // 窓はこのプロセスが終わるまで消えない（隠すだけ）
            Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw.into()) })
        }
    }

    impl raw_window_handle::HasDisplayHandle for Parent {
        fn display_handle(
            &self,
        ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
            Ok(raw_window_handle::DisplayHandle::windows())
        }
    }

    /// メモの打鍵。受け持ったら `true`（文字として入れない）
    unsafe fn memo_key(message: &MSG) -> bool {
        if message.message != WM_KEYDOWN || message.hwnd != get(|s| s.edit.get()) {
            return false;
        }
        let ctrl = GetKeyState(i32::from(VK_CONTROL)) < 0 && GetKeyState(i32::from(VK_MENU)) >= 0;
        match message.wParam as u16 {
            VK_ESCAPE => hide_memo(),
            VK_RETURN if ctrl => save_memo(),
            key if ctrl && key == u16::from(b'S') => save_memo(),
            key if ctrl && key == u16::from(b'A') => {
                SendMessageW(message.hwnd, EM_SETSEL, 0, -1);
            }
            _ => return false,
        }
        true
    }

    unsafe extern "system" fn memo_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_SIZE => arrange(window),
            WM_EXITSIZEMOVE => write_place(),
            WM_DPICHANGED => {
                let rect = &*(lparam as *const RECT);
                MoveWindow(
                    window,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    1,
                );
                set_fonts(window);
                arrange(window);
            }
            WM_COMMAND if (wparam >> 16) as u32 == EN_CHANGE => {
                // 続けて打っている間は書かない（1 秒たったら書く）
                SetTimer(window, DRAFT_TIMER, 1000, None);
            }
            WM_TIMER => keep_draft(),
            WM_ACTIVATE => {
                if (wparam & 0xffff) as u32 != WA_INACTIVE {
                    SetFocus(get(|s| s.edit.get()));
                }
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
                let (ground, text) = colors();
                SetBkColor(wparam as HDC, ground);
                SetTextColor(wparam as HDC, text);
                return get(|s| s.brush.get()) as LRESULT;
            }
            WM_ERASEBKGND => {
                let mut rect: RECT = std::mem::zeroed();
                GetClientRect(window, &mut rect);
                windows_sys::Win32::Graphics::Gdi::FillRect(
                    wparam as HDC,
                    &rect,
                    get(|s| s.brush.get()),
                );
                return 1;
            }
            WM_CLOSE => hide_memo(),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        0
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 書いて消せる。無いものを消しても失敗にしない。**本物のサインイン時の一覧は触らない**
        #[test]
        fn the_sign_in_entry_is_written_and_removed() {
            let key = format!(r"Software\{APP_NAME}-test-{}", std::process::id());
            register(&key, Some("\"C:\\a b\\x.exe\" --resident")).unwrap();
            register(&key, None).unwrap();
            register(&key, None).unwrap();
            unsafe {
                windows_sys::Win32::System::Registry::RegDeleteKeyW(
                    HKEY_CURRENT_USER,
                    wide(&key).as_ptr(),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_are_parsed() {
        assert_eq!(parse_hotkey("Ctrl+Alt+M"), Some((3, 0x4D)));
        assert_eq!(parse_hotkey("win + shift + f12"), Some((12, 0x7B)));
        assert_eq!(parse_hotkey("Ctrl+Space"), Some((2, 0x20)));
        for wrong in [
            "",
            "M",
            "Shift+M",
            "Ctrl",
            "Ctrl+",
            "Ctrl+M+N",
            "Ctrl+Ctrl+M",
            "M+Ctrl",
            "Ctrl+F25",
            "Ctrl+あ",
        ] {
            assert_eq!(parse_hotkey(wrong), None, "{wrong}");
        }
    }
}
