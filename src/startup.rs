use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegSetValueExW,
};
use windows::core::PCWSTR;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "SuperiorIsland";

pub fn set_enabled(enabled: bool) -> Result<(), u32> {
    let executable = if enabled {
        Some(std::env::current_exe().map_err(|error| error.raw_os_error().unwrap_or(1) as u32)?)
    } else {
        None
    };
    let subkey = wide(RUN_KEY);
    let value_name = wide(VALUE_NAME);
    let mut key = HKEY::default();
    let opened = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if opened != ERROR_SUCCESS {
        return Err(opened.0);
    }

    let mut operation = if let Some(executable) = executable {
        let command = registry_command(executable.as_os_str());
        unsafe { RegSetValueExW(key, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(&command)) }
    } else {
        unsafe { RegDeleteValueW(key, PCWSTR(value_name.as_ptr())) }
    };
    if !enabled && operation == ERROR_FILE_NOT_FOUND {
        operation = ERROR_SUCCESS;
    }
    let closed = unsafe { RegCloseKey(key) };

    if operation != ERROR_SUCCESS {
        return Err(operation.0);
    }
    if closed != ERROR_SUCCESS {
        return Err(closed.0);
    }
    Ok(())
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn registry_command(executable: &OsStr) -> Vec<u8> {
    let mut wide = vec![b'"' as u16];
    wide.extend(executable.encode_wide());
    wide.extend([b'"' as u16, 0]);
    wide.into_iter().flat_map(u16::to_le_bytes).collect()
}

#[cfg(test)]
mod tests {
    use super::registry_command;
    use std::ffi::OsStr;

    #[test]
    fn startup_command_quotes_executable_path_and_terminates_it() {
        let bytes = registry_command(OsStr::new(r"C:\Program Files\SuperiorIsland.exe"));
        let wide = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect::<Vec<_>>();
        assert_eq!(
            String::from_utf16(&wide[..wide.len() - 1]).unwrap(),
            r#""C:\Program Files\SuperiorIsland.exe""#
        );
        assert_eq!(wide.last(), Some(&0));
    }
}
