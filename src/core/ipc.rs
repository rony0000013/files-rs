
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex};

#[derive(Debug)]
pub struct SingleInstanceError {
    pub message: String,
}

impl std::fmt::Display for SingleInstanceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for SingleInstanceError {}

pub struct SingleInstance {
    #[cfg(windows)]
    _handle: HANDLE,
}

impl SingleInstance {
    #[allow(dead_code)]
    const MUTEX_NAME: &'static str = "Local\\FilesRust_SingleInstance_Mutex";

    /// Attempt to acquire the single instance lock.
    /// Returns `Ok(SingleInstance)` if this is the first instance.
    /// Returns `Err` if another instance is already running.
    pub fn new() -> Result<Self, SingleInstanceError> {
        #[cfg(windows)]
        {
            let name: Vec<u16> = Self::MUTEX_NAME
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let pcwstr = PCWSTR(name.as_ptr());

            unsafe {
                let handle = CreateMutexW(None, true, pcwstr).map_err(|e| SingleInstanceError {
                    message: format!("Failed to create mutex: {}", e),
                })?;

                if windows::Win32::Foundation::GetLastError()
                    == windows::Win32::Foundation::ERROR_ALREADY_EXISTS
                {
                    let _ = CloseHandle(handle);
                    return Err(SingleInstanceError {
                        message: "Another instance is already running.".to_string(),
                    });
                }

                Ok(Self { _handle: handle })
            }
        }
        #[cfg(not(windows))]
        {
            tracing::debug!("SingleInstance lock initialized (non-Windows fallback)");
            Ok(Self {})
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            let _ = ReleaseMutex(self._handle);
            let _ = CloseHandle(self._handle);
        }
    }
}

#[cfg(windows)]
const PIPE_NAME: &str = r"\\.\pipe\FilesRust_IPC_v1";

/// Parse an IPC command line (`OPEN:<path>` or `OPEN:`).
pub fn parse_ipc_command(raw: &str) -> Option<Option<std::path::PathBuf>> {
    let line = raw.lines().next()?.trim();
    let rest = line.strip_prefix("OPEN:")?;
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        Some(None)
    } else {
        Some(Some(std::path::PathBuf::from(trimmed)))
    }
}

/// Try to forward a launch request to an already-running background instance via Named Pipe.
/// Returns `true` if the message was delivered and this process can exit immediately.
pub fn try_forward_to_running_instance(open_path: Option<&std::path::Path>) -> bool {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::GENERIC_WRITE;
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_SHARE_NONE, OPEN_EXISTING, WriteFile,
        };

        let pipe_wide: Vec<u16> = OsStr::new(PIPE_NAME)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                PCWSTR(pipe_wide.as_ptr()),
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        };
        let Ok(handle) = handle else {
            return false;
        };
        let payload = match open_path {
            Some(p) => format!("OPEN:{}\n", p.to_string_lossy()),
            None => "OPEN:\n".to_string(),
        };
        let mut written = 0u32;
        let ok = unsafe { WriteFile(handle, Some(payload.as_bytes()), Some(&mut written), None) };
        unsafe {
            let _ = CloseHandle(handle);
        }
        ok.is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = open_path;
        false
    }
}

/// Start a background Named Pipe server listening for forwarded launch requests.
pub fn start_ipc_server() -> std::sync::mpsc::Receiver<Option<std::path::PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("files-ipc-server".to_string())
            .spawn(move || {
                use std::ffi::OsStr;
                use std::os::windows::ffi::OsStrExt;
                use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
                use windows::Win32::Storage::FileSystem::{PIPE_ACCESS_INBOUND, ReadFile};
                use windows::Win32::System::Pipes::{
                    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
                    PIPE_TYPE_BYTE, PIPE_WAIT,
                };

                let pipe_wide: Vec<u16> = OsStr::new(PIPE_NAME)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();

                loop {
                    let pipe = unsafe {
                        CreateNamedPipeW(
                            PCWSTR(pipe_wide.as_ptr()),
                            PIPE_ACCESS_INBOUND,
                            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                            4,
                            4096,
                            4096,
                            0,
                            None,
                        )
                    };
                    if pipe == INVALID_HANDLE_VALUE {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }
                    let connected = unsafe { ConnectNamedPipe(pipe, None) }.is_ok()
                        || unsafe { windows::Win32::Foundation::GetLastError() }
                            == windows::Win32::Foundation::ERROR_PIPE_CONNECTED;
                    if connected {
                        let mut buf = [0u8; 4096];
                        let mut read = 0u32;
                        if unsafe { ReadFile(pipe, Some(&mut buf), Some(&mut read), None) }.is_ok()
                            && read > 0
                        {
                            let msg = String::from_utf8_lossy(&buf[..read as usize]);
                            if let Some(path_opt) = parse_ipc_command(&msg)
                                && tx.send(path_opt).is_err()
                            {
                                unsafe {
                                    let _ = DisconnectNamedPipe(pipe);
                                    let _ = CloseHandle(pipe);
                                }
                                break;
                            }
                        }
                        unsafe {
                            let _ = DisconnectNamedPipe(pipe);
                        }
                    }
                    unsafe {
                        let _ = CloseHandle(pipe);
                    }
                }
            });
    }
    #[cfg(not(windows))]
    {
        drop(tx);
    }
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ipc_command() {
        assert_eq!(
            parse_ipc_command("OPEN:C:\\Users\n"),
            Some(Some(std::path::PathBuf::from("C:\\Users")))
        );
        assert_eq!(parse_ipc_command("OPEN:\n"), Some(None));
        assert_eq!(parse_ipc_command("UNKNOWN:foo"), None);
    }
}
