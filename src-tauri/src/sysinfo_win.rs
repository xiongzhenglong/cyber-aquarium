use serde::Serialize;
use std::sync::Mutex;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SystemStats {
    pub cpu: f32,
    pub mem_percent: u32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
}

#[derive(Default)]
pub struct CpuPrev {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
    pub initialized: bool,
}

pub struct SysMonitorState {
    pub prev: Mutex<CpuPrev>,
}

impl Default for SysMonitorState {
    fn default() -> Self {
        Self {
            prev: Mutex::new(CpuPrev::default()),
        }
    }
}

#[cfg(windows)]
fn filetime_to_u64(ft: windows_sys::Win32::Foundation::FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

#[cfg(windows)]
pub fn read_system_stats(state: &SysMonitorState) -> SystemStats {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetSystemTimes;

    let mut cpu_pct: f32 = 0.0;
    let mut idle_ft = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let mut kernel_ft = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let mut user_ft = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };

    unsafe {
        if GetSystemTimes(&mut idle_ft, &mut kernel_ft, &mut user_ft) != 0 {
            let idle = filetime_to_u64(idle_ft);
            let kernel = filetime_to_u64(kernel_ft);
            let user = filetime_to_u64(user_ft);

            if let Ok(mut prev) = state.prev.lock() {
                if prev.initialized {
                    let d_idle = idle.saturating_sub(prev.idle);
                    let d_kernel = kernel.saturating_sub(prev.kernel);
                    let d_user = user.saturating_sub(prev.user);
                    let total = d_kernel.saturating_add(d_user);
                    if total > 0 {
                        // GetSystemTimes kernel includes idle time
                        let busy = total.saturating_sub(d_idle);
                        cpu_pct = ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
                    }
                }
                prev.idle = idle;
                prev.kernel = kernel;
                prev.user = user;
                prev.initialized = true;
            }
        }
    }

    let mut mem_percent = 0u32;
    let mut mem_used_gb = 0.0f32;
    let mut mem_total_gb = 0.0f32;

    unsafe {
        let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
        mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut mem) != 0 {
            mem_percent = mem.dwMemoryLoad;
            let total = mem.ullTotalPhys as f64;
            let avail = mem.ullAvailPhys as f64;
            let gb = 1024.0 * 1024.0 * 1024.0;
            mem_total_gb = (total / gb) as f32;
            mem_used_gb = ((total - avail) / gb) as f32;
        }
    }

    SystemStats {
        cpu: (cpu_pct * 10.0).round() / 10.0,
        mem_percent,
        mem_used_gb: (mem_used_gb * 10.0).round() / 10.0,
        mem_total_gb: (mem_total_gb * 10.0).round() / 10.0,
    }
}

#[cfg(not(windows))]
pub fn read_system_stats(_state: &SysMonitorState) -> SystemStats {
    SystemStats {
        cpu: 0.0,
        mem_percent: 0,
        mem_used_gb: 0.0,
        mem_total_gb: 0.0,
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "CyberAquarium";

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE);
    let mut hkey: HKEY = std::ptr::null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
        {
            return false;
        }
        let status = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        RegCloseKey(hkey);
        status == ERROR_SUCCESS
    }
}

#[cfg(windows)]
pub fn set_autostart_enabled(enabled: bool) -> Result<bool, String> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        REG_SZ,
    };

    let subkey = to_wide_null(RUN_SUBKEY);
    let val_name = to_wide_null(RUN_VALUE);
    let mut hkey: HKEY = std::ptr::null_mut();

    unsafe {
        let open_res = RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey);
        if open_res != ERROR_SUCCESS {
            return Err(format!("Failed to open Run registry key: {open_res}"));
        }

        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\"", exe.to_string_lossy());
            let wide = to_wide_null(&cmd);
            let byte_len = (wide.len() * std::mem::size_of::<u16>()) as u32;
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr() as *const u8,
                byte_len,
            )
        } else {
            let del = RegDeleteValueW(hkey, val_name.as_ptr());
            if del == ERROR_FILE_NOT_FOUND {
                ERROR_SUCCESS
            } else {
                del
            }
        };

        RegCloseKey(hkey);
        if res == ERROR_SUCCESS {
            Ok(enabled)
        } else {
            Err(format!("Registry operation failed: {res}"))
        }
    }
}

#[cfg(not(windows))]
pub fn is_autostart_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_autostart_enabled(_enabled: bool) -> Result<bool, String> {
    Ok(false)
}
