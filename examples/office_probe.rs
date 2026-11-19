//! Headless probe: Office IPreviewHandler COM chain without the app.

#[cfg(windows)]
mod win_impl {
    use windows::core::{w, HSTRING, Interface};
    use windows::Win32::Foundation::RECT;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::IPreviewHandler;
    use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithFile;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WS_OVERLAPPEDWINDOW,
    };

    const IPREVIEW_HANDLER_GUID: &str = "8895b1c6-b41f-4c1c-a562-0d564250836f";

    fn parse_guid_str(clsid: &str) -> Option<windows::core::GUID> {
        let hex: String = clsid.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if hex.len() == 32 {
            u128::from_str_radix(&hex, 16)
                .ok()
                .map(windows::core::GUID::from_u128)
        } else {
            None
        }
    }

    fn clsid_for(ext: &str) -> Option<windows::core::GUID> {
        let hkcr = winreg::RegKey::predef(winreg::enums::HKEY_CLASSES_ROOT);
        let direct = format!(".{ext}\\shellex\\{{{IPREVIEW_HANDLER_GUID}}}");
        if let Ok(k) = hkcr.open_subkey(&direct)
            && let Ok(clsid) = k.get_value::<String, _>("")
                && let Some(g) = parse_guid_str(&clsid) {
                    return Some(g);
                }
        if let Ok(ext_key) = hkcr.open_subkey(format!(".{ext}"))
            && let Ok(progid) = ext_key.get_value::<String, _>("") {
                let via_progid = format!("{progid}\\shellex\\{{{IPREVIEW_HANDLER_GUID}}}");
                if let Ok(k) = hkcr.open_subkey(&via_progid)
                    && let Ok(clsid) = k.get_value::<String, _>("")
                        && let Some(g) = parse_guid_str(&clsid) {
                            return Some(g);
                        }
            }
        let assoc = format!("SystemFileAssociations\\.{ext}\\shellex\\{{{IPREVIEW_HANDLER_GUID}}}");
        if let Ok(k) = hkcr.open_subkey(&assoc)
            && let Ok(clsid) = k.get_value::<String, _>("")
                && let Some(g) = parse_guid_str(&clsid) {
                    return Some(g);
                }
        None
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().collect();
        let path = args.get(1).cloned().unwrap_or_else(|| "README.md".to_string());
        let ext = std::path::Path::new(&path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        println!("step0: file={} ext={}", path, ext);

        let sta = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        println!("step1: CoInitializeEx(STA) = {:?}", sta);
        struct ComCleanup(bool);
        impl Drop for ComCleanup {
            fn drop(&mut self) {
                if self.0 {
                    unsafe { CoUninitialize() };
                }
            }
        }
        let _com = ComCleanup(sta.is_ok());

        let Some(clsid) = clsid_for(&ext) else {
            println!("step2: FAIL no CLSID");
            return;
        };
        println!("step2: CLSID = {:?}", clsid);

        let handler: IPreviewHandler = match unsafe {
            CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER)
        } {
            Ok(h) => {
                println!("step3: CoCreateInstance OK");
                h
            }
            Err(e) => {
                println!("step3: FAIL CoCreateInstance: {:?}", e);
                return;
            }
        };
        let init: IInitializeWithFile = match handler.cast() {
            Ok(i) => {
                println!("step4: QI IInitializeWithFile OK");
                i
            }
            Err(e) => {
                println!("step4: FAIL QI: {:?}", e);
                return;
            }
        };
        match unsafe { init.Initialize(&HSTRING::from(path.as_str()), 0) } {
            Ok(()) => println!("step5: Initialize OK"),
            Err(e) => {
                println!("step5: FAIL Initialize: {:?}", e);
                return;
            }
        }
        let hwnd = match unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("probe"),
                WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0),
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
        } {
            Ok(h) => {
                println!("step6: HWND OK");
                h
            }
            Err(e) => {
                println!("step6: FAIL CreateWindow: {:?}", e);
                return;
            }
        };
        let rect = RECT { left: 0, top: 0, right: 800, bottom: 600 };
        if let Err(e) = unsafe { handler.SetWindow(hwnd, &rect) } {
            println!("step7: FAIL SetWindow: {:?}", e);
            let _ = unsafe { handler.Unload() };
            let _ = unsafe { DestroyWindow(hwnd) };
            return;
        }
        println!("step7: SetWindow OK");
        match unsafe { handler.DoPreview() } {
            Ok(()) => println!("step8: DoPreview OK — handler works on this machine"),
            Err(e) => println!("step8: FAIL DoPreview: {:?}", e),
        }
        let _ = unsafe { handler.Unload() };
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}

#[cfg(windows)]
fn main() {
    win_impl::run();
}

#[cfg(not(windows))]
fn main() {
    println!("office_probe is only supported on Windows.");
}
