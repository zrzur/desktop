//! The programs running now, as each system tells it without special rights
//! (was the PowerShell, `ps` and `/proc` code of `activity/index.ts`).
//!
//! - Windows: the system's process table (a snapshot, a few milliseconds);
//!   the path only for the names an entry needs it for, and only for the
//!   person's own programs (another user's process has none).
//! - macOS: `ps -axo pid=,comm=` (the command is the full path).
//! - Linux: `/proc/<pid>/exe` for own processes, `comm` for the rest.

#[cfg(target_os = "linux")]
use super::detection::proc_entry;
use super::detection::Process;

#[cfg(windows)]
pub fn list() -> Vec<Process> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e) != 0;
        while more {
            let len = e
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            if e.th32ProcessID > 0 && !name.is_empty() {
                out.push(Process {
                    pid: e.th32ProcessID,
                    name,
                    path: None,
                });
            }
            more = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// The program file of one process, when the system says (the person's
/// own programs)
#[cfg(windows)]
pub fn path_of(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        (ok && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

#[cfg(target_os = "macos")]
pub fn list() -> Vec<Process> {
    std::process::Command::new("ps")
        .args(["-axo", "pid=,comm="])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| super::detection::parse_ps(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
pub fn list() -> Vec<Process> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|d| {
            let pid: u32 = d.file_name().to_str()?.parse().ok()?;
            // another user's process: no path, its name only
            let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
                .ok()
                .map(|p| p.to_string_lossy().into_owned());
            let comm = if exe.is_none() {
                Some(std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?)
            } else {
                None
            };
            proc_entry(pid, exe.as_deref(), comm.as_deref())
        })
        .collect()
}

/// macOS and Linux give the path with the list
#[cfg(not(windows))]
pub fn path_of(_pid: u32) -> Option<String> {
    None
}

/// The program's icon as the system shows it (Windows); on macOS and
/// Linux the settings list shows its own placeholder
pub fn icon_of(path: &str) -> Option<String> {
    #[cfg(windows)]
    {
        crate::screen::file_icon(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

#[cfg(test)]
mod tests {
    /// This test process is in the list, with its own path
    #[test]
    fn the_list_holds_this_process() {
        let me = std::process::id();
        let all = super::list();
        assert!(all.len() > 3, "only {} processes", all.len());
        let found = all.iter().find(|p| p.pid == me).expect("this process");
        assert!(!found.name.is_empty());
        #[cfg(windows)]
        {
            assert!(found.name.to_lowercase().ends_with(".exe"));
            let path = super::path_of(me).expect("own path");
            assert!(path.to_lowercase().ends_with(&found.name.to_lowercase()));
            assert!(super::icon_of(&path).is_some_and(|u| u.starts_with("data:image/png;base64,")));
        }
    }
}
