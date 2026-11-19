//! Spike: BetterOffice xlsx/pptx -> PNG pages. Usage:
//!   office_spike <file> <out_dir>
use std::path::Path;

fn system_font(name: &str) -> Option<Vec<u8>> {
    let mut dirs: Vec<String> = Vec::new();
    #[cfg(windows)]
    {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
        dirs.push(format!("{}\\Fonts", windir));
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push("/System/Library/Fonts".to_string());
        dirs.push("/Library/Fonts".to_string());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs.push("/usr/share/fonts".to_string());
        dirs.push("/usr/local/share/fonts".to_string());
    }
    for dir in dirs {
        for ext in ["ttf", "ttc"] {
            let candidate = format!("{}/{}.{}", dir, name, ext);
            if let Ok(b) = std::fs::read(&candidate) {
                return Some(b);
            }
        }
    }
    None
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("usage: office_spike <file> <out_dir>");
    let default_out = std::env::temp_dir().join("files-rs-office-spike");
    let out = args
        .get(2)
        .map(Path::new)
        .unwrap_or(default_out.as_path());
    std::fs::create_dir_all(out)?;
    let bytes = std::fs::read(path)?;
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    // Register common families with explicit (file_stem, family_name, bold, italic).
    const FONT_TABLE: &[(&str, &str, bool, bool)] = &[
        ("calibri", "Calibri", false, false),
        ("calibrib", "Calibri", true, false),
        ("calibrii", "Calibri", false, true),
        ("calibriz", "Calibri", true, true),
        ("arial", "Arial", false, false),
        ("arialbd", "Arial", true, false),
        ("times", "Times New Roman", false, false),
        ("segoeui", "Segoe UI", false, false),
    ];
    let mut fonts: Vec<(&str, &str, bool, bool, Vec<u8>)> = Vec::new();
    for &(file_stem, family, bold, italic) in FONT_TABLE {
        if let Some(b) = system_font(file_stem) {
            fonts.push((file_stem, family, bold, italic, b));
        }
    }
    println!(
        "fonts loaded: {:?}",
        fonts.iter().map(|(n, ..)| *n).collect::<Vec<_>>()
    );

    match ext.as_str() {
        "xlsx" => {
            let wb = betteroffice_xlsx::Workbook::open(&bytes)?;
            println!("sheets: {:?}", wb.sheet_info().map(|i| i.sheet_names.clone()).unwrap_or_default());
            let vp = betteroffice_xlsx::Viewport { x: 0.0, y: 0.0, width: 1280.0, height: 900.0 };
            let png = wb.render_png(&vp)?;
            println!("xlsx png {} bytes {}x{}", png.bytes.len(), png.width, png.height);
            std::fs::write(out.join("xlsx_sheet.png"), &png.bytes)?;
        }
        "pptx" => {
            let mut pres = betteroffice_pptx::Presentation::open(&bytes)?;
            for &(_, family, bold, italic, ref bytes) in &fonts {
                let _ = pres.register_font(family, bold, italic, bytes);
            }
            println!("slides: {}", pres.slides().len());
            for i in 0..pres.slides().len().min(3) {
                let opts = betteroffice_pptx::RenderOptions::default();
                let slide = pres.render_png(i, &opts)?;
                println!("slide {}: {} bytes", i, slide.bytes.len());
                std::fs::write(out.join(format!("pptx_slide{}.png", i)), &slide.bytes)?;
            }
        }
        _ => {
            println!("unsupported ext for spike: {}", ext);
        }
    }
    println!("done -> {}", out.display());
    Ok(())
}
