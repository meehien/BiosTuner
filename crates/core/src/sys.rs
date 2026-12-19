//! The PC: BIOS version and board (to refuse writes when the catalogue does not match), administrator rights,
//! restarting (also straight into the BIOS setup).

use anyhow::Result;
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct System {
    pub bios: String,
    pub bios_date: String,
    pub board: String,
    pub vendor: String,
    pub admin: bool,
}

#[cfg(not(windows))]
pub fn system() -> System {
    System { bios: std::env::var("BIOSTUNER_BIOS").unwrap_or_default(), ..Default::default() }
}

#[cfg(windows)]
pub fn system() -> System {
    let r = |v: &str| reg_string(r"HARDWARE\DESCRIPTION\System\BIOS", v).unwrap_or_default();
    System {
        bios: r("BIOSVersion"),
        bios_date: r("BIOSReleaseDate"),
        board: r("BaseBoardProduct"),
        vendor: r("BaseBoardManufacturer"),
        admin: unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() },
    }
}

#[cfg(windows)]
fn reg_string(key: &str, value: &str) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::HSTRING;
    let mut buf = vec![0u16; 512];
    let mut len = (buf.len() * 2) as u32;
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
            .ok()
            .ok()?;
    }
    let n = (len as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]).trim().to_string())
}

/// Restarts the PC now; `firmware` restarts into the BIOS setup (shutdown /fw).
pub fn restart(firmware: bool) -> Result<()> {
    let mut c = std::process::Command::new("shutdown.exe");
    if firmware {
        c.args(["/r", "/fw", "/t", "0"]);
    } else {
        c.args(["/r", "/t", "0"]);
    }
    crate::wmi::hide_window(&mut c);
    let o = c.output()?;
    if !o.status.success() {
        anyhow::bail!("shutdown: {}", String::from_utf8_lossy(&o.stderr).trim());
    }
    Ok(())
}
