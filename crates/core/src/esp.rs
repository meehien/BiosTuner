//! Which EFI system partition the firmware reads `\EFI\UpdateCapsule` from, and access to it from Windows.
//!
//! BIOS 1805's capsule-on-disk module (DXE 0f23c1f8-4bac-470c-b6b8-b392d544290a) picks the partition like this: the
//! boot option in BootNext if it is set, else the first option in BootOrder, whose device path leads to a partition
//! that is an EFI system partition (EFI_PARTITION_INFO_PROTOCOL.System = 1). It does not use Windows' system ESP, so
//! on a PC whose first boot option is on another disk, a capsule on Windows' ESP is never seen. `target` follows the
//! same rule with the load options in NVRAM and Windows' view of the partitions.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::nvram::Nvram;

pub const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// GPT partition type of an EFI system partition.
pub const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";

/// A firmware boot option and the GPT partition its device path names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BootOption {
    /// "Boot0003".
    pub name: String,
    pub description: String,
    /// The GPT partition GUID of its hard-drive node, lower case, if it has one.
    pub partition: Option<String>,
}

/// The partition the firmware will read capsules from.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Target {
    /// "BootNext" or "BootOrder".
    pub via: String,
    pub option: BootOption,
    /// Windows' volume name of the partition (\\?\Volume{...}\).
    pub volume: String,
    /// "disk 1, partition 1" when Windows can tell.
    pub location: String,
}

fn guid_le(b: &[u8]) -> String {
    let d1 = u32::from_le_bytes(b[0..4].try_into().unwrap());
    let d2 = u16::from_le_bytes(b[4..6].try_into().unwrap());
    let d3 = u16::from_le_bytes(b[6..8].try_into().unwrap());
    format!("{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{}", b[8], b[9], b[10..16].iter().map(|x| format!("{x:02x}")).collect::<String>())
}

/// Parses an EFI_LOAD_OPTION: attributes, device-path length, description, device path (HD node: type 4 subtype 1,
/// signature type 2 = GPT, signature = partition GUID).
pub fn parse_load_option(name: &str, d: &[u8]) -> Option<BootOption> {
    let fp_len = u16::from_le_bytes(d.get(4..6)?.try_into().ok()?) as usize;
    let mut i = 6;
    let mut desc = Vec::new();
    loop {
        let c = u16::from_le_bytes(d.get(i..i + 2)?.try_into().ok()?);
        i += 2;
        if c == 0 {
            break;
        }
        desc.push(c);
    }
    let dp = d.get(i..i + fp_len)?;
    let mut partition = None;
    let mut j = 0;
    while j + 4 <= dp.len() {
        let (t, s, len) = (dp[j], dp[j + 1], u16::from_le_bytes([dp[j + 2], dp[j + 3]]) as usize);
        if len < 4 || j + len > dp.len() {
            break;
        }
        if t == 0x7f && s == 0xff {
            break;
        }
        if t == 4 && s == 1 && len >= 42 && dp[j + 41] == 2 {
            partition = Some(guid_le(&dp[j + 24..j + 40]));
            break;
        }
        j += len;
    }
    Some(BootOption { name: name.into(), description: String::from_utf16_lossy(&desc), partition })
}

fn option(nv: &dyn Nvram, num: u16) -> Result<Option<BootOption>> {
    let name = format!("Boot{num:04X}");
    Ok(nv.read(&name, GLOBAL)?.and_then(|(d, _)| parse_load_option(&name, &d)))
}

/// The firmware's choice: BootNext's option if it is on an ESP, else the first BootOrder option that is.
/// `esp_volume(partition GUID)` gives Windows' volume of that partition when it is an EFI system partition.
pub fn choose(nv: &dyn Nvram, esp_volume: &dyn Fn(&str) -> Option<(String, String)>) -> Result<Target> {
    let pick = |via: &str, o: Option<BootOption>| -> Option<Target> {
        let o = o?;
        let (volume, location) = esp_volume(o.partition.as_deref()?)?;
        Some(Target { via: via.into(), option: o, volume, location })
    };
    if let Some((d, _)) = nv.read("BootNext", GLOBAL)? {
        if d.len() >= 2 {
            if let Some(t) = pick("BootNext", option(nv, u16::from_le_bytes([d[0], d[1]]))?) {
                return Ok(t);
            }
        }
    }
    let (order, _) = nv.read("BootOrder", GLOBAL)?.context("the firmware has no BootOrder")?;
    for c in order.chunks_exact(2) {
        if let Some(t) = pick("BootOrder", option(nv, u16::from_le_bytes([c[0], c[1]]))?) {
            return Ok(t);
        }
    }
    bail!("no boot option in BootNext or BootOrder is on an EFI system partition Windows can see")
}

/// The partition the firmware will read capsules from on this PC.
#[cfg(windows)]
pub fn target(nv: &dyn Nvram) -> Result<Target> {
    let esps = imp::esps()?;
    choose(nv, &|g| esps.iter().find(|e| e.partition == g).map(|e| (e.volume.clone(), e.location.clone())))
}

/// Every EFI system partition Windows sees: (volume name, location).
#[cfg(windows)]
pub fn all() -> Result<Vec<(String, String)>> {
    Ok(imp::esps()?.into_iter().map(|e| (e.volume, e.location)).collect())
}

/// Runs `f` with the volume mounted on a free drive letter, unmounted after.
#[cfg(windows)]
pub fn with_volume<T>(volume: &str, f: impl FnOnce(&std::path::Path) -> Result<T>) -> Result<T> {
    imp::with_volume(volume, f)
}

#[cfg(windows)]
mod imp {
    use anyhow::{Context, Result, bail};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::*;
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::{IOCTL_DISK_GET_PARTITION_INFO_EX, IOCTL_STORAGE_GET_DEVICE_NUMBER, PARTITION_INFORMATION_EX, PARTITION_STYLE_GPT, STORAGE_DEVICE_NUMBER};
    use windows::core::HSTRING;

    pub struct Esp {
        pub volume: String,
        pub partition: String,
        pub location: String,
    }

    fn guid(g: &windows::core::GUID) -> String {
        format!("{:?}", g).to_lowercase()
    }

    /// GPT partitions of type ESP among all volumes (FindFirstVolume), with their partition GUID.
    pub fn esps() -> Result<Vec<Esp>> {
        let mut out = Vec::new();
        unsafe {
            let mut buf = [0u16; 64];
            let h = FindFirstVolumeW(&mut buf)?;
            loop {
                let name = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())]);
                if let Some(e) = esp(&name) {
                    out.push(e);
                }
                if FindNextVolumeW(h, &mut buf).is_err() {
                    break;
                }
            }
            let _ = FindVolumeClose(h);
        }
        Ok(out)
    }

    unsafe fn esp(volume: &str) -> Option<Esp> {
        // \\?\Volume{...}\ -> \\.\Volume{...} (no trailing slash) opens the volume device itself.
        let dev = volume.trim_end_matches('\\').replacen(r"\\?\", r"\\.\", 1);
        let h: HANDLE = unsafe { CreateFileW(&HSTRING::from(dev), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok()?;
        let mut pi = PARTITION_INFORMATION_EX::default();
        let mut n = 0u32;
        let ok = unsafe { DeviceIoControl(h, IOCTL_DISK_GET_PARTITION_INFO_EX, None, 0, Some(&mut pi as *mut _ as *mut _), std::mem::size_of::<PARTITION_INFORMATION_EX>() as u32, Some(&mut n), None) }.is_ok();
        let mut dn = STORAGE_DEVICE_NUMBER::default();
        let loc = unsafe { DeviceIoControl(h, IOCTL_STORAGE_GET_DEVICE_NUMBER, None, 0, Some(&mut dn as *mut _ as *mut _), std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32, Some(&mut n), None) }
            .is_ok()
            .then(|| format!("disk {}, partition {}", dn.DeviceNumber, dn.PartitionNumber))
            .unwrap_or_default();
        let _ = unsafe { CloseHandle(h) };
        if !ok || pi.PartitionStyle != PARTITION_STYLE_GPT {
            return None;
        }
        let gpt = unsafe { pi.Anonymous.Gpt };
        (guid(&gpt.PartitionType) == super::ESP_TYPE).then(|| Esp { volume: volume.to_string(), partition: guid(&gpt.PartitionId), location: loc })
    }

    pub fn with_volume<T>(volume: &str, f: impl FnOnce(&std::path::Path) -> Result<T>) -> Result<T> {
        let used: Vec<char> = ('D'..='Z').filter(|c| std::path::Path::new(&format!("{c}:\\")).exists()).collect();
        let letter = ('B'..='Z').rev().find(|c| !used.contains(c) && *c != 'C').context("no free drive letter for the EFI system partition")?;
        let mp = format!("{letter}:\\");
        unsafe { SetVolumeMountPointW(&HSTRING::from(mp.as_str()), &HSTRING::from(volume)) }.with_context(|| format!("mount {volume} on {mp}"))?;
        let r = f(std::path::Path::new(&mp));
        let un = unsafe { DeleteVolumeMountPointW(&HSTRING::from(mp.as_str())) };
        match (r, un) {
            (Ok(v), Ok(())) => Ok(v),
            (Ok(_), Err(e)) => bail!("unmount {mp}: {e}"),
            (Err(e), _) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct Mem(Mutex<HashMap<String, Vec<u8>>>);
    impl Nvram for Mem {
        fn read(&self, name: &str, _g: &str) -> Result<Option<(Vec<u8>, u32)>> {
            Ok(self.0.lock().unwrap().get(name).map(|d| (d.clone(), 7)))
        }
        fn write(&self, name: &str, _g: &str, data: &[u8], _a: u32) -> Result<()> {
            self.0.lock().unwrap().insert(name.into(), data.to_vec());
            Ok(())
        }
    }

    /// A load option with a PCI path, then a GPT hard-drive node with `part` (bytes_le), then a file path.
    fn load_option(desc: &str, part: [u8; 16]) -> Vec<u8> {
        let mut dp = vec![2, 1, 12, 0, 0xd0, 0x41, 0x03, 0x0a, 0, 0, 0, 0]; // ACPI PciRoot(0)
        let mut hd = vec![4, 1, 42, 0];
        hd.extend(1u32.to_le_bytes());
        hd.extend(2048u64.to_le_bytes());
        hd.extend(204800u64.to_le_bytes());
        hd.extend(part);
        hd.extend([2, 2]);
        dp.extend(hd);
        dp.extend([0x7f, 0xff, 4, 0]);
        let mut o = 1u32.to_le_bytes().to_vec();
        o.extend((dp.len() as u16).to_le_bytes());
        for c in desc.encode_utf16().chain([0]) {
            o.extend(c.to_le_bytes());
        }
        o.extend(dp);
        o
    }

    #[test]
    fn firmware_choice_follows_boot_next_then_boot_order() {
        // Partition GUIDs as stored (bytes_le) and as Windows prints them.
        let a = [0x67, 0x08, 0x7e, 0xfb, 0x54, 0x1f, 0xbd, 0x46, 0xbe, 0x93, 0xd2, 0x96, 0xbf, 0xac, 0x56, 0x00];
        let b = [0x57, 0xf4, 0xf9, 0x11, 0x53, 0x39, 0xc7, 0x4e, 0x8e, 0x90, 0xa2, 0x61, 0x06, 0x72, 0xae, 0xcd];
        let (ga, gb) = ("fb7e0867-1f54-46bd-be93-d296bfac5600", "11f9f457-3953-4ec7-8e90-a2610672aecd");
        let o = parse_load_option("Boot0003", &load_option("UEFI OS", a)).unwrap();
        assert_eq!((o.description.as_str(), o.partition.as_deref()), ("UEFI OS", Some(ga)));
        let nv = Mem(Mutex::new(HashMap::from([
            ("Boot0003".to_string(), load_option("UEFI OS", a)),
            ("Boot0000".to_string(), load_option("Windows Boot Manager", b)),
            ("BootOrder".to_string(), vec![3, 0, 0, 0]),
        ])));
        let esps = |g: &str| [ga, gb].contains(&g).then(|| (format!("vol-{g}"), String::new()));
        // BootOrder's first option on an ESP wins (the PC of 2026-12-19: "UEFI OS" on disk 1, not Windows' ESP).
        let t = choose(&nv, &esps).unwrap();
        assert_eq!((t.via.as_str(), t.option.name.as_str()), ("BootOrder", "Boot0003"));
        // A first option that is not on an ESP is passed over.
        let only_b = |g: &str| (g == gb).then(|| (format!("vol-{g}"), String::new()));
        assert_eq!(choose(&nv, &only_b).unwrap().option.name, "Boot0000");
        // BootNext comes first.
        nv.write("BootNext", GLOBAL, &[0, 0], 7).unwrap();
        let t = choose(&nv, &esps).unwrap();
        assert_eq!((t.via.as_str(), t.option.name.as_str()), ("BootNext", "Boot0000"));
    }
}
