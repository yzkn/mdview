"""常駐とクイックメモ（v5.2.0 R-12。Windows だけ）を動かして確かめる。`spec_test.py` の X.k から呼ぶ。

- 設定と退避の場所は作業フォルダーに分ける。**利用者の常駐が動いていたら、触らずに飛ばす**
- キーは OS 全体へ送らず、メモの窓へだけ送る（使っている人のほかのアプリに打鍵が入らないように）
- 前面に出るか（OS が打鍵に許す）と、フォルダーを選んだ後の保存は、人が確かめる
"""

import ctypes
import os
import pathlib
import subprocess
import time
from ctypes import wintypes as w

HOTKEY = 0x0312
RELOAD = 0x8002  # src/resident.rs の RELOAD
KEYDOWN = 0x0100
VK_CONTROL, VK_RETURN, VK_ESCAPE = 0x11, 0x0D, 0x1B
OPEN_MS, IDLE_MB, IDLE_CPU = 500, 30, 0.001


class _Memory(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
        (name, ctypes.c_size_t) for name in ("peak", "working", "a", "b", "c", "d", "page", "peak_page", "private")]


def _wait(condition, timeout=5.0):
    until = time.perf_counter() + timeout
    while time.perf_counter() < until:
        if found := condition():
            return found
        time.sleep(0.005)
    return None


class Resident:
    def __init__(self, exe, work):
        self.exe = os.path.abspath(exe)
        self.user, self.kernel = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
        for name in ("FindWindowW", "FindWindowExW"):
            getattr(self.user, name).restype = w.HWND
        self.user.FindWindowExW.argtypes = [w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR]
        self.user.SendMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, ctypes.c_void_p]
        self.user.SendMessageW.restype = ctypes.c_ssize_t
        self.user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, ctypes.c_void_p]
        self.user.MoveWindow.argtypes = [w.HWND, *[ctypes.c_int] * 4, w.BOOL]
        self.user.GetWindowRect.argtypes = [w.HWND, ctypes.c_void_p]
        self.kernel.OpenProcess.restype = w.HANDLE
        # 別名で組んだ版は、窓の名前も環境変数の名前も変わる
        self.name = pathlib.Path(exe).stem
        work = pathlib.Path(work).resolve()
        self.config, self.drafts, self.memos = work / "config", work / "drafts", work / "memos"
        for folder in (self.config / "mdview", self.drafts, self.memos):
            folder.mkdir(parents=True, exist_ok=True)
        self.env = dict(os.environ)
        self.env[f"{self.name.upper()}_CONFIG_DIR"] = str(self.config)
        self.env[f"{self.name.upper()}_DRAFT_DIR"] = str(self.drafts)
        self.process = None

    def settings(self, **values):
        text = "".join(f'{key} = "{value}"\n' if isinstance(value, str) else f"{key} = {str(value).lower()}\n"
                       for key, value in values.items())
        (self.config / "mdview" / "settings.toml").write_text(text, encoding="utf-8", newline="\n")

    def main(self):
        return self.user.FindWindowW(f"{self.name}-resident", None)

    def memo(self):
        return self.user.FindWindowW(f"{self.name}-resident-memo", None)

    def edit(self):
        return self.user.FindWindowExW(self.memo(), None, "EDIT", None)

    def start(self):
        self.process = subprocess.Popen([self.exe, "--resident"], env=self.env)
        assert _wait(self.main), "常駐が始まらない"
        return self.reload()

    def kill(self):
        if self.process and self.process.poll() is None:
            self.process.kill()
            self.process.wait()

    def reload(self):
        return self.user.SendMessageW(self.main(), RELOAD, 0, None)

    def visible(self):
        return bool(self.memo() and self.user.IsWindowVisible(w.HWND(self.memo())))

    def open(self):
        """ホットキーの知らせを送り、打てるようになるまでのミリ秒を返す"""
        begin = time.perf_counter()
        self.user.PostMessageW(self.main(), HOTKEY, 1, None)
        assert _wait(self.visible), "メモが出ない"
        self.user.SendMessageW(self.edit(), 0, 0, None)
        return (time.perf_counter() - begin) * 1000

    def text(self):
        length = self.user.SendMessageW(self.edit(), 0x000E, 0, None)
        buffer = ctypes.create_unicode_buffer(length + 1)
        self.user.SendMessageW(self.edit(), 0x000D, length + 1, buffer)
        return buffer.value

    def type(self, text):
        self.user.SendMessageW(self.edit(), 0x00C2, 1, ctypes.c_wchar_p(text))  # EM_REPLACESEL

    def key(self, code, ctrl=False):
        if not ctrl:
            self.user.PostMessageW(self.edit(), KEYDOWN, code, None)
            time.sleep(0.3)
            return
        # メモのスレッドの入力の状態にだけ Ctrl を立てる
        message, state = w.MSG(), (ctypes.c_ubyte * 256)()
        self.user.PeekMessageW(ctypes.byref(message), None, 0, 0, 0)
        mine = self.kernel.GetCurrentThreadId()
        theirs = self.user.GetWindowThreadProcessId(w.HWND(self.edit()), None)
        assert self.user.AttachThreadInput(mine, theirs, True), "入力の状態をつなげない"
        try:
            time.sleep(0.1)
            self.user.GetKeyboardState(state)
            state[VK_CONTROL] = 0x80
            self.user.SetKeyboardState(state)
            self.user.PostMessageW(self.edit(), KEYDOWN, code, None)
            time.sleep(0.3)
        finally:
            state[VK_CONTROL] = 0
            self.user.SetKeyboardState(state)
            self.user.AttachThreadInput(mine, theirs, False)

    def place(self):
        rect = w.RECT()
        self.user.GetWindowRect(self.memo(), ctypes.byref(rect))
        return rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top

    def usage(self):
        """(使った CPU の秒, 常駐だけが使うメモリの MB, ワーキングセットの MB)

        **判定には常駐だけが使うメモリを使う。** ワーキングセットは、開いているほかの窓と共有している
        実行ファイルのページも数えるので、窓があるだけで約 30 MB 増える（物理メモリは増えない）
        """
        handle = w.HANDLE(self.kernel.OpenProcess(0x0410, False, self.process.pid))
        times, memory = [w.FILETIME() for _ in range(4)], _Memory()
        memory.cb = ctypes.sizeof(memory)
        self.kernel.GetProcessTimes(handle, *map(ctypes.byref, times))
        ctypes.WinDLL("psapi").GetProcessMemoryInfo(handle, ctypes.byref(memory), memory.cb)
        self.kernel.CloseHandle(handle)
        cpu = sum(t.dwLowDateTime + (t.dwHighDateTime << 32) for t in times[2:]) / 1e7
        return cpu, memory.private / 2**20, memory.working / 2**20

    def draft_files(self):
        return [path for path in (self.drafts / "memo").rglob("*") if path.is_file()]

    def saved(self):
        return sorted(path.name for path in self.memos.iterdir())


def running(exe):
    """もう常駐しているか（利用者のもの）"""
    user = ctypes.WinDLL("user32")
    user.FindWindowW.restype = w.HWND
    return bool(user.FindWindowW(f"{pathlib.Path(exe).stem}-resident", None))


def check(exe, work, idle=5.0):
    """合わなかったことの一覧を返す（空なら合格）"""
    failures = []

    def expect(name, passed, detail=""):
        print(f"      {'ok' if passed else 'NG'} {name} {detail}".rstrip())
        if not passed:
            failures.append(f"{name} {detail}".rstrip())

    it = Resident(exe, work)
    folder = str(it.memos).replace("\\", "/")
    # 登録できるものと、書き方の違うもの
    it.settings(resident=True, hotkey_memo="Ctrl+Alt+Shift+F11", hotkey_show="M", memo_folder=folder)
    try:
        expect("登録できないホットキーを知らせる", it.start() & 5 == 5)
        second = subprocess.run([it.exe, "--resident"], env=it.env, timeout=10)
        expect("2 つ目はすぐに終わる", second.returncode == 0 and it.process.poll() is None)
        time.sleep(1)
        before = it.usage()[0]
        time.sleep(idle)
        after, private, working = it.usage()
        expect("待機中の CPU", (after - before) / idle <= IDLE_CPU, f"{(after - before) / idle:.3%}")
        expect("待機中のメモリ", private <= IDLE_MB, f"{private:.1f} MB（ワーキングセット {working:.1f} MB）")

        elapsed = it.open()
        expect("メモが出るまで", elapsed <= OPEN_MS, f"{elapsed:.0f} ms")
        first = "# 会議: メモ\r\n本文"
        it.type(first)
        expect("書きかけを退避する", bool(_wait(it.draft_files, 3)))
        it.user.MoveWindow(it.memo(), 300, 200, 500, 320, True)
        it.key(VK_ESCAPE)
        expect("Esc で隠れる", not it.visible())
        it.open()
        expect("隠しても内容が残る", it.text() == first, repr(it.text()))
        it.kill()
        it.start()
        it.open()
        expect("強制終了の後に内容が戻る", it.text() == first, repr(it.text()))
        expect("位置と大きさを覚える", it.place() == (300, 200, 500, 320), str(it.place()))

        it.key(VK_RETURN, ctrl=True)
        expect("Ctrl + Enter で保存して隠れる", it.saved() == ["会議 メモ.md"] and not it.visible(), str(it.saved()))
        expect("保存したら内容と退避が消える", it.text() == "" and not it.draft_files())
        it.open()
        it.type("# 会議: メモ")
        it.key(ord("S"), ctrl=True)
        expect("同じ名前には番号を付ける", it.saved() == ["会議 メモ (2).md", "会議 メモ.md"], str(it.saved()))
        it.open()
        it.key(VK_RETURN, ctrl=True)
        expect("空なら保存しない", len(it.saved()) == 2 and not it.visible(), str(it.saved()))

        # 保存先を決めていないとき。画面を取り消しても、書いたものは残る
        it.settings(resident=True)
        it.open()
        it.type("選ぶ前")
        it.key(VK_RETURN, ctrl=True)
        dialog = _wait(lambda: it.user.FindWindowW("#32770", "クイックメモの保存先のフォルダーを選択"), 8)
        expect("保存先を選ぶ画面を出す", bool(dialog))
        if dialog:
            time.sleep(1)
            it.user.PostMessageW(dialog, 0x0010, 0, None)
            time.sleep(1)
            expect("取り消しても内容が残る", it.text() == "選ぶ前" and it.visible(), repr(it.text()))
            _, private, working = it.usage()
            expect("保存先を選ぶ画面の後のメモリ", private <= IDLE_MB, f"{private:.1f} MB（ワーキングセット {working:.1f} MB）")
        it.user.PostMessageW(it.main(), 0x0010, 0, None)
        expect("止められる", _wait(lambda: it.process.poll() is not None) and it.process.returncode == 0)
        expect("止めても書きかけが残る", any(p.read_text("utf-8-sig") == "選ぶ前" for p in it.draft_files()))
    finally:
        it.kill()
    return failures
