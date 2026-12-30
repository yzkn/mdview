//! Acrylic（後ろのウィンドウをぼかして透かす。Windows 11 22H2 以降）。
//!
//! Mica 風（`mica_view`）と違い、**ウィンドウを本当に透かす**。ぼかしは OS（DWM）が描き、アプリは地の色を薄く
//! 重ねるだけなので、後ろが動いても描き直しは要らない。ほかのアプリの画面は読み取らない。
//!
//! 透かすには DX12 の描画先とウィンドウの作り方を変えるので、**使うかどうかは起動時に決まる**（`prepare`）。
//! iced_wgpu にも手を入れてある（`vendor/README.md`）。使えない環境では Mica 風にする。

use std::sync::atomic::{AtomicBool, Ordering};

use iced::{Color, Element};

use super::App;
use crate::io::settings::WindowMaterial;
use crate::render::Message;

/// 透かせる形でウィンドウを作ったか
static READY: AtomicBool = AtomicBool::new(false);

/// wgpu の DX12 の描画先を選ぶ環境変数
const PRESENTATION: &str = "WGPU_DX12_PRESENTATION_SYSTEM";
/// Acrylic（`DWMSBT_TRANSIENTWINDOW`）を使える最初のビルド（Windows 11 22H2）
const FIRST_BUILD: u32 = 22621;

/// 地の色の濃さ（明るい配色・暗い配色）。**Acrylic 自体にも色が付いている**ので、Mica 風より薄くする
const TINT_LIGHT: f32 = 0.30;
const TINT_DARK: f32 = 0.40;
/// 起動直後・大きさの変更後に、透過を掛け直す間
const SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

/// 起動時に、Acrylic を使えるようにする。**ウィンドウと別のスレッドを作る前に呼ぶ**（環境変数を書くため）
pub fn prepare(material: WindowMaterial) -> bool {
    let ready = material == WindowMaterial::Acrylic && !switched_off() && supported();
    if ready {
        std::env::set_var(PRESENTATION, "visual");
    } else {
        // 別のウィンドウ（Acrylic で動いている）から起こされると、環境変数を受け継いでいる
        std::env::remove_var(PRESENTATION);
    }
    READY.store(ready, Ordering::Relaxed);
    ready
}

/// 透かせる形で起動したか
pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

/// GUI 試験では、Mica 風と同じ指定で止める（後ろの画面が写り込み、画面を比べられない）
fn switched_off() -> bool {
    std::env::var(mdview_core::env_name("MICA")).as_deref() == Ok("off")
}

/// この環境で使えるか（OS のビルドと、描画の下回りが DX12 であること）
fn supported() -> bool {
    let dx12 = std::env::var("WGPU_BACKEND").is_ok_and(|b| b.eq_ignore_ascii_case("dx12"))
        && std::env::var_os("ICED_BACKEND").is_none();
    dx12 && win32::build() >= FIRST_BUILD
}

impl App {
    /// Acrylic で描いているか
    pub(super) fn acrylic_active(&self) -> bool {
        ready() && self.settings.window_material == WindowMaterial::Acrylic
    }

    /// ウィンドウの地。**Acrylic のときだけ透明にする**
    pub fn window_style(&self, theme: &iced::Theme) -> iced::theme::Style {
        let palette = theme.palette();
        iced::theme::Style {
            background_color: if self.acrylic_active() {
                Color::TRANSPARENT
            } else {
                palette.background
            },
            text_color: palette.text,
        }
    }

    /// ぼかした後ろの上に重ねる地の色
    pub(super) fn acrylic_tint(&self) -> Color {
        let theme = self.theme();
        Color {
            a: if theme.extended_palette().is_dark {
                TINT_DARK
            } else {
                TINT_LIGHT
            },
            ..theme.palette().background
        }
    }

    /// 設定に合わせて OS に指定する（`update` の出口で毎回呼ばれ、**変わったときだけ**指定する）。
    ///
    /// **最初から非アクティブで開くと「非アクティブになった」という知らせが来ない**ので、落ち着くまでは
    /// ここでも透過を掛け直す
    pub(super) fn refresh_acrylic(&mut self) {
        let (true, Some(hwnd)) = (ready(), self.mica.hwnd) else {
            return;
        };
        let on = self.acrylic_active();
        if self.mica.acrylic != Some(on) {
            self.mica.acrylic = Some(on);
            win32::set_material(hwnd, on);
            win32::clear_ground(hwnd);
            self.mica.acrylic_settle = Some(std::time::Instant::now() + SETTLE);
        }
        match self.mica.acrylic_settle {
            Some(until) if std::time::Instant::now() < until => self.keep_acrylic(),
            Some(_) => self.mica.acrylic_settle = None,
            None => {}
        }
    }

    /// ウィンドウの下地を透明にする。**最初は白で塗られていて、透かした中身の下に見える。**
    /// 広げると元の大きさの縁に白い線が残るので、大きさが変わるたびに呼ぶ
    pub(super) fn clear_acrylic_ground(&mut self) {
        if let (true, Some(hwnd)) = (ready(), self.mica.hwnd) {
            win32::clear_ground(hwnd);
            self.mica.acrylic_settle = Some(std::time::Instant::now() + SETTLE);
        }
    }

    /// 非アクティブになっても透過を保つ（OS は単色に戻す）
    pub(super) fn keep_acrylic(&self) {
        if let (true, Some(hwnd)) = (self.acrylic_active(), self.mica.hwnd) {
            win32::keep_active_look(hwnd);
        }
    }

    /// 設定画面の案内。**Acrylic を選んでいるのに、まだ・この環境では透けないとき**だけ出す
    pub(super) fn acrylic_note(&self) -> Element<'_, Message> {
        if !cfg!(windows)
            || self.settings.window_material != WindowMaterial::Acrylic
            || self.acrylic_active()
        {
            return iced::widget::column![].into();
        }
        super::settings_view::note(if supported() {
            "Acrylic は、アプリを再起動すると反映されます。それまでは Mica 風で表示します。"
        } else {
            "この環境では Acrylic を使えないため、Mica 風で表示します。"
        })
    }
}

#[cfg(windows)]
mod win32 {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        FillRect, GetDC, GetStockObject, ReleaseDC, BLACK_BRUSH,
    };
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetClientRect, GetForegroundWindow, WM_NCACTIVATE,
    };

    /// OS のビルド番号（分からなければ 0）
    pub fn build() -> u32 {
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: 大きさを入れた構造体を渡す
        unsafe { RtlGetVersion(&mut info) };
        info.dwBuildNumber
    }

    pub fn set_material(hwnd: isize, acrylic: bool) {
        let kind = if acrylic {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_NONE
        };
        // SAFETY: 自分のウィンドウに 4 バイトの値を渡す
        unsafe {
            DwmSetWindowAttribute(
                hwnd as HWND,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&raw const kind).cast(),
                size_of_val(&kind) as u32,
            )
        };
    }

    /// 下地を GDI の黒で塗る（アルファも 0 になるので、透明になる）
    pub fn clear_ground(hwnd: isize) {
        let hwnd = hwnd as HWND;
        let mut rect = RECT::default();
        // SAFETY: 自分のウィンドウの DC に塗って、すぐ返す
        unsafe {
            let dc = GetDC(hwnd);
            if dc.is_null() {
                return;
            }
            GetClientRect(hwnd, &mut rect);
            FillRect(dc, &rect, GetStockObject(BLACK_BRUSH));
            ReleaseDC(hwnd, dc);
        }
    }

    /// 非アクティブなら、枠を「アクティブ」として描かせる。**`SendMessage` では送らない**
    /// （winit が受け取って、フォーカスを得たと取り違える。OS の既定の処理だけを直接呼ぶ）
    pub fn keep_active_look(hwnd: isize) {
        // SAFETY: 自分のウィンドウの既定の処理を呼ぶだけ
        unsafe {
            if GetForegroundWindow() != hwnd as HWND {
                DefWindowProcW(hwnd as HWND, WM_NCACTIVATE, 1, 0);
            }
        }
    }
}

#[cfg(not(windows))]
mod win32 {
    pub fn build() -> u32 {
        0
    }
    pub fn set_material(_hwnd: isize, _acrylic: bool) {}
    pub fn clear_ground(_hwnd: isize) {}
    pub fn keep_active_look(_hwnd: isize) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 使えない環境で選んでも透明にしない（Mica 風で描き、ウィンドウの地は不透明のまま）
    #[test]
    fn acrylic_falls_back_to_mica_until_the_window_is_ready() {
        let mut app = App::new().0;
        app.settings.window_material = WindowMaterial::Acrylic;
        assert!(!ready(), "試験ではウィンドウを作らない");
        assert!(!app.acrylic_active());
        assert_eq!(app.mica_active(), cfg!(windows));
        let theme = app.theme();
        assert_eq!(
            app.window_style(&theme).background_color,
            theme.palette().background
        );
    }

    /// Acrylic 以外では描画先を変えない（受け継いだ環境変数も消す）
    #[test]
    fn other_materials_keep_the_opaque_surface() {
        std::env::set_var(PRESENTATION, "visual");
        assert!(!prepare(WindowMaterial::Mica));
        assert!(std::env::var_os(PRESENTATION).is_none());
    }
}
