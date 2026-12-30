//! 印刷（v5.2.0 R-13）。
//!
//! **PDF に出力した紙面をそのまま印刷する**（要件定義書 R-13「紙面は PDF の出力と同じ」）。
//!
//! - Windows: 作った PDF を OS の PDF の描画（Windows.Data.Pdf）で読み、Direct2D の印刷の口へ 1 ページずつ渡す。
//!   字は字のまま（絵にせず）送るので、プリンターの解像度で出て、送る量も小さい。**一時ファイルは作らない**
//! - ほかの OS: 一時的な PDF を既定のアプリで開き、そこから印刷してもらう（OPEN-503）

use std::path::{Path, PathBuf};

#[cfg(windows)]
pub use win::{choose, print};

/// 一時的な PDF を置くフォルダー（Windows 以外）
fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("{}-print", mdview_core::APP_NAME))
}

/// 開いて印刷してもらう PDF を書く（Windows 以外）
pub fn write_temporary(title: &str, pdf: &[u8]) -> Result<PathBuf, String> {
    write_in(&folder(), title, pdf).map_err(|error| format!("印刷用の PDF を作れません: {error}"))
}

fn write_in(dir: &Path, title: &str, pdf: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let name: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(60)
        .collect();
    // 同じ名前は番号で分ける（前に開いた分を書き換えない）
    for number in 0..1000 {
        let path = dir.join(format!("{name}-{}-{number}.pdf", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // ほかの利用者に読ませない（共用の一時フォルダー）
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&path) {
            Ok(mut file) => {
                file.write_all(pdf)?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// 前に残った印刷用の PDF を消す（起動時）。**開いたばかりのものは残す**（ほかのウィンドウで印刷の途中かもしれない）
pub fn clean() {
    clean_in(&folder(), std::time::Duration::from_secs(600));
}

fn clean_in(dir: &Path, age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|passed| passed >= age);
        if old && path.extension().is_some_and(|ext| ext == "pdf") {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// ページを紙に置く位置と倍率。
///
/// 大きさが同じなら**そのまま**（PDF と 1 対 1）。違えば、印刷できる範囲に比を保って収め、中央に置く
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    scale: f32,
    x: f32,
    y: f32,
}

/// 紙（単位は 1/96 インチ）
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Paper {
    width: f32,
    height: f32,
    /// 印刷できる範囲（左・上・幅・高さ）
    area: [f32; 4],
}

#[cfg(any(windows, test))]
fn place(page: (f32, f32), paper: Paper) -> Placement {
    let same = |a: f32, b: f32| (a - b).abs() < 4.0;
    if same(page.0, paper.width) && same(page.1, paper.height) {
        return Placement {
            scale: 1.0,
            x: 0.0,
            y: 0.0,
        };
    }
    let [left, top, width, height] = paper.area;
    let scale = (width / page.0.max(1.0)).min(height / page.1.max(1.0));
    Placement {
        scale,
        x: left + (width - page.0 * scale) / 2.0,
        y: top + (height - page.1 * scale) / 2.0,
    }
}

#[cfg(windows)]
mod win {
    use super::{place, Paper};
    use mdview_core::export::ExportWatch;
    use windows::core::{Interface, HSTRING, PCWSTR};
    use windows::Data::Pdf::PdfDocument;
    use windows::Foundation::Numerics::Matrix3x2;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    use windows::Win32::Foundation::{GlobalFree, HGLOBAL, HMODULE, HWND};
    use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F;
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateDevice, D2D1_COLOR_SPACE_SRGB, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
        D2D1_PRINT_CONTROL_PROPERTIES, D2D1_PRINT_FONT_SUBSET_MODE_DEFAULT,
    };
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
    };
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::Graphics::Gdi::{
        CreateICW, DeleteDC, GetDeviceCaps, DEVMODEW, DMORIENT_LANDSCAPE, DM_ORIENTATION, HORZRES,
        LOGPIXELSX, LOGPIXELSY, PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH,
        VERTRES,
    };
    use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
    use windows::Win32::Graphics::Printing::PrintTicket::{
        kPTJobScope, PTCloseProvider, PTConvertDevModeToPrintTicket, PTOpenProvider,
    };
    use windows::Win32::Storage::Xps::Printing::{
        IPrintDocumentPackageTargetFactory, PrintDocumentPackageTargetFactory,
    };
    use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IStream, CLSCTX_INPROC_SERVER, COINIT,
        COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, STREAM_SEEK_SET,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::WinRT::Pdf::PdfCreateRenderer;
    use windows::Win32::UI::Controls::Dialogs::{
        PrintDlgExW, PrintDlgW, DEVNAMES, PD_NOCURRENTPAGE, PD_NOPAGENUMS, PD_NOSELECTION,
        PD_RESULT_PRINT, PD_RETURNDEFAULT, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW, PRINTDLGW,
        START_PAGE_GENERAL,
    };

    /// 印刷の画面で選んだもの
    #[derive(Debug, Clone, PartialEq)]
    pub struct Printer {
        pub name: String,
        /// プリンターの設定（`DEVMODE`。部数・両面・用紙など）
        mode: Vec<u8>,
    }

    /// COM を使う間だけ初期化する
    struct Com;

    impl Com {
        fn enter(kind: COINIT) -> Result<Self, String> {
            unsafe { CoInitializeEx(None, kind) }.ok().map_err(reason)?;
            Ok(Self)
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }

    fn reason(error: windows::core::Error) -> String {
        format!("印刷できません: {}", error.message())
    }

    /// OS の印刷の画面で、プリンター・部数・両面を選んでもらう。取り消したら `None`。
    /// `owner` は親のウィンドウ。`landscape` なら、初めの用紙の向きを横にする（スライド）
    pub fn choose(owner: isize, landscape: bool) -> Result<Option<Printer>, String> {
        let _com = Com::enter(COINIT_APARTMENTTHREADED)?;
        unsafe {
            // 既定のプリンターの設定。無ければ空のまま画面に任せる
            let mut first = PRINTDLGW {
                lStructSize: std::mem::size_of::<PRINTDLGW>() as u32,
                Flags: PD_RETURNDEFAULT,
                ..Default::default()
            };
            let _ = PrintDlgW(&mut first);
            if landscape && !first.hDevMode.is_invalid() {
                let mode = GlobalLock(first.hDevMode).cast::<DEVMODEW>();
                if !mode.is_null() {
                    (*mode).Anonymous1.Anonymous1.dmOrientation = DMORIENT_LANDSCAPE as i16;
                    (*mode).dmFields |= DM_ORIENTATION;
                    let _ = GlobalUnlock(first.hDevMode);
                }
            }
            let mut dialog = PRINTDLGEXW {
                lStructSize: std::mem::size_of::<PRINTDLGEXW>() as u32,
                hwndOwner: HWND(owner as *mut _),
                hDevMode: first.hDevMode,
                hDevNames: first.hDevNames,
                // 範囲はこのアプリで選ぶ
                Flags: PD_NOPAGENUMS
                    | PD_NOSELECTION
                    | PD_NOCURRENTPAGE
                    | PD_USEDEVMODECOPIESANDCOLLATE,
                nCopies: 1,
                nStartPage: START_PAGE_GENERAL,
                ..Default::default()
            };
            let shown = PrintDlgExW(&mut dialog).map_err(reason);
            let chosen = (shown.is_ok() && dialog.dwResultAction == PD_RESULT_PRINT)
                .then(|| read(dialog.hDevNames, dialog.hDevMode))
                .flatten();
            for handle in [dialog.hDevMode, dialog.hDevNames] {
                if !handle.is_invalid() {
                    let _ = GlobalFree(handle);
                }
            }
            shown?;
            Ok(chosen)
        }
    }

    /// 選んだプリンターの名前と設定を写す
    unsafe fn read(names: HGLOBAL, mode: HGLOBAL) -> Option<Printer> {
        let block = GlobalLock(names).cast::<u16>();
        if block.is_null() {
            return None;
        }
        let offset = (*block.cast::<DEVNAMES>()).wDeviceOffset as usize;
        let name = PCWSTR(block.add(offset)).to_string().ok();
        let _ = GlobalUnlock(names);
        let mut bytes = Vec::new();
        let data = GlobalLock(mode).cast::<u8>();
        if !data.is_null() {
            bytes = std::slice::from_raw_parts(data, GlobalSize(mode)).to_vec();
            let _ = GlobalUnlock(mode);
        }
        Some(Printer {
            name: name?,
            mode: bytes,
        })
    }

    /// `DEVMODE` は 4 バイト境界に置いて渡す
    fn aligned(mode: &[u8]) -> Vec<u32> {
        let mut out = vec![0_u32; mode.len().div_ceil(4)];
        for (index, byte) in mode.iter().enumerate() {
            out[index / 4] |= u32::from(*byte) << (8 * (index % 4));
        }
        out
    }

    /// 選んだ設定での紙の大きさと、印刷できる範囲
    fn paper_of(printer: &Printer) -> Result<Paper, String> {
        let mode = aligned(&printer.mode);
        unsafe {
            let dc = CreateICW(
                PCWSTR::null(),
                &HSTRING::from(printer.name.as_str()),
                PCWSTR::null(),
                (!mode.is_empty()).then(|| mode.as_ptr().cast::<DEVMODEW>()),
            );
            if dc.is_invalid() {
                return Err(format!("プリンター「{}」を使えません", printer.name));
            }
            let cap = |index| GetDeviceCaps(dc, index) as f32;
            let across = 96.0 / cap(LOGPIXELSX).max(1.0);
            let down = 96.0 / cap(LOGPIXELSY).max(1.0);
            let paper = Paper {
                width: cap(PHYSICALWIDTH) * across,
                height: cap(PHYSICALHEIGHT) * down,
                area: [
                    cap(PHYSICALOFFSETX) * across,
                    cap(PHYSICALOFFSETY) * down,
                    cap(HORZRES) * across,
                    cap(VERTRES) * down,
                ],
            };
            let _ = DeleteDC(dc);
            Ok(paper)
        }
    }

    /// 設定を、印刷の口が受け取る形（PrintTicket）に直す
    fn ticket_of(printer: &Printer) -> windows::core::Result<IStream> {
        let mode = aligned(&printer.mode);
        unsafe {
            let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            let provider = PTOpenProvider(&HSTRING::from(printer.name.as_str()), 1)?;
            let converted = PTConvertDevModeToPrintTicket(
                provider,
                printer.mode.len() as u32,
                mode.as_ptr().cast(),
                kPTJobScope,
                &stream,
            );
            let _ = PTCloseProvider(provider);
            converted?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            Ok(stream)
        }
    }

    /// PDF をプリンターへ送る。`watch` でページごとに取り消しを見る
    pub fn print(
        printer: &Printer,
        job: &str,
        pdf: &[u8],
        watch: &dyn ExportWatch,
    ) -> Result<(), String> {
        send(printer, job, pdf, None, watch)
    }

    /// `output` を渡すと、プリンターの代わりにそこへ書く（試験）
    fn send(
        printer: &Printer,
        job: &str,
        pdf: &[u8],
        output: Option<&IStream>,
        watch: &dyn ExportWatch,
    ) -> Result<(), String> {
        let _com = Com::enter(COINIT_MULTITHREADED)?;
        let paper = paper_of(printer)?;
        let finished = unsafe { draw(printer, job, pdf, output, paper, watch) }.map_err(reason)?;
        if finished {
            Ok(())
        } else {
            Err("印刷を取り消しました".to_owned())
        }
    }

    /// 描いて送る。取り消したら `false`
    unsafe fn draw(
        printer: &Printer,
        job: &str,
        pdf: &[u8],
        output: Option<&IStream>,
        paper: Paper,
        watch: &dyn ExportWatch,
    ) -> windows::core::Result<bool> {
        let memory = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&memory.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(pdf)?;
        writer.StoreAsync()?.get()?;
        writer.DetachStream()?;
        let document = PdfDocument::LoadFromStreamAsync(&memory)?.get()?;

        // **画面とは別のソフトウェアの描画を使う**（GPU のドライバーに左右されない。描くのは命令の記録だけ）
        let mut device = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let dxgi: IDXGIDevice = device.ok_or_else(windows::core::Error::empty)?.cast()?;
        let device = D2D1CreateDevice(&dxgi, None)?;
        let context = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let renderer = PdfCreateRenderer(&dxgi)?;

        let factory: IPrintDocumentPackageTargetFactory = CoCreateInstance(
            &PrintDocumentPackageTargetFactory,
            None,
            CLSCTX_INPROC_SERVER,
        )?;
        let target = factory.CreateDocumentPackageTargetForPrintJob(
            &HSTRING::from(printer.name.as_str()),
            &HSTRING::from(job),
            output,
            &ticket_of(printer)?,
        )?;
        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let control = device.CreatePrintControl(
            &imaging,
            &target,
            Some(&D2D1_PRINT_CONTROL_PROPERTIES {
                fontSubset: D2D1_PRINT_FONT_SUBSET_MODE_DEFAULT,
                rasterDPI: 300.0,
                colorSpace: D2D1_COLOR_SPACE_SRGB,
            }),
        )?;

        let pages = document.PageCount()?;
        watch.total(pages as usize);
        for index in 0..pages {
            if watch.cancelled() {
                let _ = target.Cancel();
                return Ok(false);
            }
            let page = document.GetPage(index)?;
            let size = page.Size()?;
            let at = place((size.Width, size.Height), paper);
            let list = context.CreateCommandList()?;
            context.SetTarget(&list);
            context.BeginDraw();
            context.SetTransform(&Matrix3x2 {
                M11: at.scale,
                M12: 0.0,
                M21: 0.0,
                M22: at.scale,
                M31: at.x,
                M32: at.y,
            });
            renderer.RenderPageToDeviceContext(&page, &context, None)?;
            context.EndDraw(None, None)?;
            context.SetTarget(None);
            list.Close()?;
            let sheet = D2D_SIZE_F {
                width: paper.width,
                height: paper.height,
            };
            control.AddPage(&list, sheet, None, None, None)?;
            watch.done(index as usize + 1);
        }
        control.Close()?;
        Ok(true)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mdview_core::export::Silent;
        use windows::Win32::System::Com::STGM_CREATE;
        use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;

        /// **本物のプリンターへは送らない**: 「Microsoft Print to PDF」に、出力先のファイルを指定して送る。
        /// このプリンターの無い環境では通らないので、手で走らせる（`-- --ignored print`）。
        /// 環境変数 `MDVIEW_PRINT_TEST_PDF` に PDF を渡すと、それを印刷する
        #[test]
        #[ignore = "Microsoft Print to PDF が要る"]
        fn a_document_is_printed_to_a_file() {
            let source = std::env::var_os("MDVIEW_PRINT_TEST_PDF").expect("印刷する PDF");
            let pdf = std::fs::read(&source).expect("読める");
            let out = std::path::PathBuf::from(&source).with_extension("printed.pdf");
            let printer = Printer {
                name: "Microsoft Print to PDF".to_owned(),
                mode: default_mode("Microsoft Print to PDF"),
            };
            let started = std::time::Instant::now();
            {
                let _com = Com::enter(COINIT_MULTITHREADED).unwrap();
                let stream = unsafe {
                    SHCreateStreamOnFileEx(
                        &HSTRING::from(out.as_os_str()),
                        // STGM_CREATE | STGM_READWRITE
                        STGM_CREATE.0 | 2,
                        0x80,
                        true,
                        None,
                    )
                }
                .expect("出力先を作れる");
                send(&printer, "試験", &pdf, Some(&stream), &Silent).expect("印刷できる");
            }
            eprintln!("送り終わり {:?}", started.elapsed());
            for _ in 0..100 {
                eprintln!(
                    "{:?} {:?}",
                    started.elapsed(),
                    std::fs::metadata(&out).map(|m| m.len())
                );
                std::thread::sleep(std::time::Duration::from_millis(100));
                if started.elapsed().as_secs() > 8 {
                    break;
                }
            }
        }

        fn default_mode(name: &str) -> Vec<u8> {
            use windows::Win32::Foundation::HANDLE;
            use windows::Win32::Graphics::Gdi::DEVMODEW;
            use windows::Win32::Graphics::Printing::{
                ClosePrinter, DocumentPropertiesW, OpenPrinterW,
            };
            unsafe {
                let name = HSTRING::from(name);
                let mut handle = HANDLE::default();
                OpenPrinterW(&name, &mut handle, None).expect("プリンターがある");
                let size = DocumentPropertiesW(None, handle, &name, None, None, 0);
                let mut mode = vec![0_u32; size as usize / 4 + 1];
                // DM_OUT_BUFFER
                DocumentPropertiesW(
                    None,
                    handle,
                    &name,
                    Some(mode.as_mut_ptr().cast::<DEVMODEW>()),
                    None,
                    2,
                );
                let _ = ClosePrinter(handle);
                mode.iter()
                    .flat_map(|word| word.to_le_bytes())
                    .take(size as usize)
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: Paper = Paper {
        width: 793.7,
        height: 1122.5,
        area: [16.0, 16.0, 761.7, 1090.5],
    };

    /// 同じ大きさの紙なら 1 対 1（PDF と紙面が一致する）
    #[test]
    fn a_page_of_the_same_size_is_not_scaled() {
        let at = place((793.0, 1122.0), A4);
        assert_eq!((at.scale, at.x, at.y), (1.0, 0.0, 0.0));
    }

    /// 違う大きさなら、印刷できる範囲に収めて中央に置く
    #[test]
    fn other_sizes_fit_the_printable_area() {
        let at = place((1280.0, 720.0), A4);
        assert!((at.scale - 761.7 / 1280.0).abs() < 1e-4);
        assert!((at.x - 16.0).abs() < 0.01);
        let bottom = at.y + 720.0 * at.scale;
        assert!((at.y - 16.0 - (1106.5 - bottom)).abs() < 0.01, "上下の中央");
    }

    /// 一時ファイルは名前がぶつからず、古いものだけを消す
    #[test]
    fn temporary_files_are_numbered_and_cleaned() {
        let dir = std::env::temp_dir().join(format!("mdview-print-test-{}", std::process::id()));
        let first = write_in(&dir, "a/b", b"%PDF").unwrap();
        let second = write_in(&dir, "a/b", b"%PDF").unwrap();
        assert_ne!(first, second);
        clean_in(&dir, std::time::Duration::from_secs(600));
        assert!(first.exists() && second.exists(), "新しいものは残す");
        clean_in(&dir, std::time::Duration::ZERO);
        assert!(!first.exists() && !second.exists());
        std::fs::remove_dir(&dir).unwrap();
    }
}
