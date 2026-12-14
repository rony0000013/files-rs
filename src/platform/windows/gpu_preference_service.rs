//! GPU / Render Backend preference service.
//! Enumerates DXGI adapters (iGPU, Dedicated GPU, and Microsoft Basic Render Driver / CPU)
//! and applies Windows `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` for the current executable.

use anyhow::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterKind {
    Integrated,
    Dedicated,
    SoftwareCpu,
}

#[derive(Debug, Clone)]
pub struct GpuAdapterInfo {
    pub name: String,
    pub kind: AdapterKind,
    pub dedicated_vram_mb: u64,
    pub luid_str: String,
}

#[cfg(windows)]
pub fn enumerate_gpu_adapters() -> Vec<GpuAdapterInfo> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIFactory1,
    };

    let mut out = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return out;
        };
        let mut idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(idx) {
            idx += 1;
            let adapter: IDXGIAdapter1 = adapter;
            if let Ok(desc) = adapter.GetDesc1() {
                let name = String::from_utf16_lossy(&desc.Description)
                    .trim_matches('\0')
                    .trim()
                    .to_string();
                let vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
                let is_sw = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0
                    || name.to_ascii_lowercase().contains("microsoft basic render");
                let kind = if is_sw {
                    AdapterKind::SoftwareCpu
                } else if vram_mb >= 1024
                    && !name.to_ascii_lowercase().contains("uhd")
                    && !name.to_ascii_lowercase().contains("iris")
                    && !name.to_ascii_lowercase().contains("radeon(tm) graphics")
                {
                    AdapterKind::Dedicated
                } else {
                    AdapterKind::Integrated
                };
                let luid_str = format!(
                    "0x{:08X}{:08X}",
                    desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
                );
                out.push(GpuAdapterInfo {
                    name,
                    kind,
                    dedicated_vram_mb: vram_mb,
                    luid_str,
                });
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn enumerate_gpu_adapters() -> Vec<GpuAdapterInfo> {
    Vec::new()
}

/// Apply the selected render backend preference (`"auto"`, `"cpu"`, `"igpu"`, `"dgpu"`).
/// Updates Windows `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` for the current executable
/// and sets `WGPU_FORCE_FALLBACK_ADAPTER` when `"cpu"` is selected.
#[cfg(windows)]
pub fn apply_render_backend(backend: &str) -> Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    if backend.eq_ignore_ascii_case("cpu") {
        // SAFETY: Called on startup before worker threads or on user action in settings.
        unsafe {
            std::env::set_var("WGPU_FORCE_FALLBACK_ADAPTER", "1");
        }
    } else {
        unsafe {
            std::env::remove_var("WGPU_FORCE_FALLBACK_ADAPTER");
        }
    }

    let backend_owned = backend.to_string();
    std::thread::spawn(move || {
        let Ok(exe_path) = std::env::current_exe() else {
            return;
        };
        let exe_str = exe_path.to_string_lossy().to_string();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let Ok((key, _)) = hkcu.create_subkey("Software\\Microsoft\\DirectX\\UserGpuPreferences")
        else {
            return;
        };

        let pref_value = match backend_owned.to_ascii_lowercase().as_str() {
            "igpu" => "GpuPreference=1;".to_string(),
            "dgpu" => "GpuPreference=2;".to_string(),
            "cpu" => {
                let adapters = enumerate_gpu_adapters();
                if let Some(sw) = adapters
                    .iter()
                    .find(|a| a.kind == AdapterKind::SoftwareCpu)
                {
                    format!("SpecificAdapter={};GpuPreference=1;", sw.luid_str)
                } else {
                    "GpuPreference=1;".to_string()
                }
            }
            _ => "GpuPreference=0;".to_string(),
        };

        let _ = key.set_value(&exe_str, &pref_value);
    });
    Ok(())
}

#[cfg(not(windows))]
pub fn apply_render_backend(_backend: &str) -> Result<()> {
    Ok(())
}

/// Format a short human-readable summary of detected GPUs for Settings > Advanced.
pub fn detected_gpu_summary() -> String {
    let adapters = enumerate_gpu_adapters();
    if adapters.is_empty() {
        return "System default DXGI / GPU adapter".to_string();
    }
    adapters
        .iter()
        .map(|a| {
            let tag = match a.kind {
                AdapterKind::Integrated => "iGPU",
                AdapterKind::Dedicated => "dGPU",
                AdapterKind::SoftwareCpu => "CPU/WARP",
            };
            if a.dedicated_vram_mb > 0 {
                format!("{} ({}, {} MB)", a.name, tag, a.dedicated_vram_mb)
            } else {
                format!("{} ({})", a.name, tag)
            }
        })
        .collect::<Vec<_>>()
        .join(" • ")
}
