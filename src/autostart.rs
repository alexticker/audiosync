use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_core::{PCWSTR, w};

const RUN_SUBKEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE_NAME: PCWSTR = w!("AudioSync");
const QUOTE: u16 = b'"' as u16;

fn startup_command(exe: &Path) -> Vec<u16> {
    let mut command = vec![QUOTE];
    command.extend(exe.as_os_str().encode_wide());
    command.extend([QUOTE, 0]);
    command
}

// A portable build can be moved or renamed while the old Run value survives.
fn matches_command(command: &[u16], exe: &[u16]) -> bool {
    let path = match command {
        [QUOTE, path @ .., QUOTE, 0] | [path @ .., 0] => path,
        _ => return false,
    };
    !path.is_empty() && unsafe { CompareStringOrdinal(path, exe, true) == CSTR_EQUAL }
}

pub fn is_enabled() -> bool {
    std::env::current_exe().is_ok_and(|exe| is_registered_for(&exe))
}

fn is_registered_for(exe: &Path) -> bool {
    let path: Vec<_> = exe.as_os_str().encode_wide().collect();
    // Allow for two quotes and the terminating NUL. A longer command cannot match.
    let mut command = vec![0u16; path.len() + 3];
    let mut bytes = size_of_val(command.as_slice()) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_SUBKEY,
            VALUE_NAME,
            RRF_RT_REG_SZ,
            None,
            Some(command.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    status.is_ok()
        && (bytes as usize).is_multiple_of(size_of::<u16>())
        && matches_command(&command[..bytes as usize / size_of::<u16>()], &path)
}

pub fn set_enabled(enable: bool) -> bool {
    if !enable {
        return unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_SUBKEY, VALUE_NAME).is_ok() };
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let command = startup_command(&exe);
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_SUBKEY,
            VALUE_NAME,
            REG_SZ.0,
            Some(command.as_ptr().cast()),
            size_of_val(command.as_slice()) as u32,
        )
        .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_current_executable_with_or_without_quotes() {
        let current: Vec<_> = r"C:\工具 目录\AudioSync-x64.exe".encode_utf16().collect();
        let quoted = startup_command(Path::new(r"c:\工具 目录\audiosync-x64.exe"));
        assert!(matches_command(&quoted, &current));
        let plain: Vec<_> = "C:\\工具 目录\\AudioSync-x64.exe\0"
            .encode_utf16()
            .collect();
        assert!(matches_command(&plain, &current));
    }

    #[test]
    fn rejects_stale_paths_and_one_shot_commands() {
        let current: Vec<_> = r"C:\Softs\audiosync-x64.exe".encode_utf16().collect();
        for stale in [
            r#""C:\Softs\audiosync.exe""#,
            r#""C:\Other\audiosync-x64.exe""#,
            r#""C:\Softs\audiosync-x64.exe" --sync-once"#,
            "",
        ] {
            let command: Vec<_> = stale.encode_utf16().chain([0]).collect();
            assert!(!matches_command(&command, &current));
        }
    }
}
