//! The drives a .CMO profile or a BIOS file can be put on: letter, label, file system, kind and space. The BIOS reads
//! FAT32 USB drives in Tool > ASUS User Profile > Load from USB and in EZ Flash 3.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Drive {
    /// "F:"
    pub letter: String,
    pub label: String,
    /// "FAT32", "NTFS", "exFAT" or "" when unreadable.
    pub fs: String,
    /// "removable", "fixed", "network", "cdrom", "ram" or "unknown".
    pub kind: String,
    pub size: u64,
    pub free: u64,
}

#[cfg(windows)]
pub fn list() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    use windows::core::HSTRING;
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = format!("{}:", (b'A' + i as u8) as char);
        let root = HSTRING::from(format!("{letter}\\"));
        let kind = match unsafe { GetDriveTypeW(&root) } {
            2 => "removable",
            3 => "fixed",
            4 => "network",
            5 => "cdrom",
            6 => "ram",
            _ => "unknown",
        };
        let (mut label, mut fs) = ([0u16; 261], [0u16; 261]);
        let ok = unsafe { GetVolumeInformationW(&root, Some(&mut label), None, None, None, Some(&mut fs)) }.is_ok();
        let s = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
        let (mut free, mut size) = (0u64, 0u64);
        let _ = unsafe { GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut size), None) };
        out.push(Drive { letter, label: if ok { s(&label) } else { String::new() }, fs: if ok { s(&fs) } else { String::new() }, kind: kind.into(), size, free });
    }
    out
}

/// Off Windows: BIOSTUNER_DRIVE (a folder) stands for one FAT32 drive "T:" (tests).
#[cfg(not(windows))]
pub fn list() -> Vec<Drive> {
    std::env::var("BIOSTUNER_DRIVE")
        .map(|_| vec![Drive { letter: "T:".into(), label: "test".into(), fs: "FAT32".into(), kind: "removable".into(), size: 0, free: 0 }])
        .unwrap_or_default()
}

/// The folder files go to on a drive ("F:" -> "F:\"; off Windows the BIOSTUNER_DRIVE folder).
pub fn root(letter: &str) -> std::path::PathBuf {
    #[cfg(not(windows))]
    if let Ok(d) = std::env::var("BIOSTUNER_DRIVE") {
        return std::path::PathBuf::from(d);
    }
    std::path::PathBuf::from(format!("{}\\", letter.trim_end_matches('\\')))
}
