//! Reading and writing the BIOS's settings stores (UEFI variables). On Windows through
//! Get/SetFirmwareEnvironmentVariableExW (needs an elevated process: the privilege is enabled on open); a folder of
//! .bin files stands in for tests and for Linux.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

/// Attributes of the settings stores: non-volatile, boot and runtime access.
pub const NV_BS_RT: u32 = 7;

pub trait Nvram: Send + Sync {
    /// The variable's bytes and attributes, None when it does not exist.
    fn read(&self, name: &str, guid: &str) -> Result<Option<(Vec<u8>, u32)>>;
    fn write(&self, name: &str, guid: &str, data: &[u8], attr: u32) -> Result<()>;
}

/// `<dir>/<name>.bin`, attributes 7: the layout of dump-bios-vars.ps1's output.
pub struct FileNvram(pub PathBuf);

impl Nvram for FileNvram {
    fn read(&self, name: &str, _guid: &str) -> Result<Option<(Vec<u8>, u32)>> {
        match std::fs::read(self.0.join(format!("{name}.bin"))) {
            Ok(b) => Ok(Some((b, NV_BS_RT))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("read {name}")),
        }
    }

    fn write(&self, name: &str, _guid: &str, data: &[u8], _attr: u32) -> Result<()> {
        if !self.0.join(format!("{name}.bin")).exists() {
            bail!("{name}: no such variable");
        }
        std::fs::write(self.0.join(format!("{name}.bin")), data).with_context(|| format!("write {name}"))
    }
}

#[cfg(windows)]
pub use win::FirmwareNvram;

#[cfg(windows)]
mod win {
    use super::*;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, LUID};
    use windows::Win32::Security::{
        AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::Win32::System::WindowsProgramming::{GetFirmwareEnvironmentVariableExW, SetFirmwareEnvironmentVariableExW};
    use windows::core::{HSTRING, w};

    pub struct FirmwareNvram;

    impl FirmwareNvram {
        /// Enables SeSystemEnvironmentPrivilege for the process (only an elevated process holds it).
        pub fn open() -> Result<FirmwareNvram> {
            unsafe {
                let mut token = HANDLE::default();
                OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)
                    .context("OpenProcessToken")?;
                let mut luid = LUID::default();
                let r = LookupPrivilegeValueW(None, w!("SeSystemEnvironmentPrivilege"), &mut luid);
                if r.is_err() {
                    let _ = CloseHandle(token);
                    r.context("LookupPrivilegeValue")?;
                }
                let tp = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
                };
                let r = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
                let last = GetLastError();
                let _ = CloseHandle(token);
                r.context("AdjustTokenPrivileges")?;
                if last.0 == 1300 {
                    bail!("BiosTuner needs to run as administrator (the firmware privilege is not held)");
                }
            }
            Ok(FirmwareNvram)
        }
    }

    fn braced(guid: &str) -> HSTRING {
        HSTRING::from(format!("{{{}}}", guid.trim_matches(|c| c == '{' || c == '}')))
    }

    impl Nvram for FirmwareNvram {
        fn read(&self, name: &str, guid: &str) -> Result<Option<(Vec<u8>, u32)>> {
            let mut buf = vec![0u8; 65536];
            let mut attr = 0u32;
            let n = unsafe {
                GetFirmwareEnvironmentVariableExW(&HSTRING::from(name), &braced(guid), Some(buf.as_mut_ptr().cast()), buf.len() as u32, Some(&mut attr))
            };
            if n == 0 {
                let e = unsafe { GetLastError() };
                if e.0 == 203 {
                    return Ok(None);
                }
                bail!("read {name}: Windows error {}", e.0);
            }
            buf.truncate(n as usize);
            Ok(Some((buf, attr)))
        }

        fn write(&self, name: &str, guid: &str, data: &[u8], attr: u32) -> Result<()> {
            unsafe {
                SetFirmwareEnvironmentVariableExW(&HSTRING::from(name), &braced(guid), Some(data.as_ptr().cast()), data.len() as u32, attr)
                    .with_context(|| format!("write {name}: the firmware refused it"))
            }
        }
    }
}
