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
    /// "AMD Ryzen 9 9950X3D 16-Core Processor"
    pub cpu: String,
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
        cpu: reg_string(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default(),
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

/// Whether BitLocker protects the system drive (Some(true)), does not (Some(false)), or cannot be asked (None).
/// A BIOS update changes the TPM measurements, so a protected drive asks for its recovery key at the next start
/// unless BitLocker is suspended for that restart.
pub fn bitlocker_on() -> Option<bool> {
    let out = crate::wmi::powershell(
        "$v = Get-CimInstance -Namespace root/CIMV2/Security/MicrosoftVolumeEncryption -ClassName Win32_EncryptableVolume \
           -Filter \"DriveLetter='$env:SystemDrive'\" -ErrorAction Stop; if ($v) { [int]$v.ProtectionStatus } else { 0 }",
        &[],
    )
    .ok()?;
    match out.trim() {
        "1" => Some(true),
        "0" | "2" => Some(false),
        _ => None,
    }
}

/// Suspends BitLocker on the system drive for one restart (it resumes by itself after it).
pub fn suspend_bitlocker_one_restart() -> Result<()> {
    crate::wmi::powershell("Suspend-BitLocker -MountPoint $env:SystemDrive -RebootCount 1 -ErrorAction Stop | Out-Null", &[])?;
    match bitlocker_on() {
        Some(false) => Ok(()),
        _ => anyhow::bail!("BitLocker is still on after Suspend-BitLocker"),
    }
}
