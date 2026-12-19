//! BIOS updates from Windows, the way UEFI defines it ("capsule on disk", UEFI 2.x section 8.5.5): ASUS's signed
//! capsule (.CAP) goes into \EFI\UpdateCapsule on the EFI system partition and bit 2 of OsIndications is set; at the
//! next restart the firmware checks ASUS's signature, flashes it and records the result in CapsuleNNNN.
//! This firmware advertises capsule on disk (OsIndicationsSupported 0x1F). Before staging, the capsule is checked:
//! ASUS's SHA-256 of the download, the capsule header (AMI signed capsule GUID, sizes) and the board inside it.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::nvram::Nvram;

pub const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// EFI_CAPSULE_REPORT_GUID: CapsuleLast and CapsuleNNNN.
pub const CAPSULE_REPORT: &str = "39b68c46-f7fb-441b-b6ec-16b0f69821f3";
/// AMI's signed firmware capsule, as ASUS ships it.
pub const AMI_SIGNED_CAPSULE: [u8; 16] = [0x8b, 0xa6, 0x3c, 0x4a, 0x23, 0x77, 0xfb, 0x48, 0x80, 0x3d, 0x57, 0x8c, 0xc1, 0xfe, 0xc4, 0x4d];
const FILE_CAPSULE_DELIVERY: u64 = 0x4;
const STAGED_PREFIX: &str = "BiosTuner-";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub date: String,
    pub description: String,
    /// ASUS marks betas with IsRelease 0.
    pub release: bool,
    pub size: String,
    pub url: String,
    pub sha256: String,
}

/// "ROG STRIX X870-I GAMING WIFI" -> "ROG-STRIX-X870-I-GAMING-WIFI" (ASUS's model name in URLs and capsules).
pub fn model_of(board: &str) -> String {
    board.trim().split_whitespace().collect::<Vec<_>>().join("-")
}

/// ASUS's list of BIOS versions for the board (newest first).
pub fn releases(board: &str) -> Result<Vec<Release>> {
    let url = format!("https://rog.asus.com/support/webapi/product/GetPDBIOS?website=global&model={}&pdid=&cpu=", model_of(board));
    let body = ureq::get(&url).header("User-Agent", "Mozilla/5.0").call().context("ASUS's support site")?.body_mut().read_to_string()?;
    let v: serde_json::Value = serde_json::from_str(&body).context("ASUS's BIOS list")?;
    let objs = v["Result"]["Obj"].as_array().context("ASUS's BIOS list: no results")?;
    let mut out = Vec::new();
    for o in objs.iter().filter(|o| o["Name"] == "BIOS") {
        for f in o["Files"].as_array().into_iter().flatten() {
            let s = |k: &str| f[k].as_str().unwrap_or("").to_string();
            let url = f["DownloadUrl"]["Global"].as_str().unwrap_or("").split('?').next().unwrap_or("").to_string();
            if url.is_empty() {
                continue;
            }
            let mut sha = s("sha256").to_lowercase();
            if sha.is_empty() {
                // Older entries put it in the description: "SHA256: ..."
                if let Some(i) = s("Description").find("SHA256:") {
                    sha = s("Description")[i + 7..].trim().chars().take_while(|c| c.is_ascii_hexdigit()).collect::<String>().to_lowercase();
                }
            }
            out.push(Release {
                version: s("Version"),
                date: s("ReleaseDate"),
                description: s("Description").replace("<br/>", "\n").trim_matches('"').to_string(),
                release: s("IsRelease") != "0",
                size: s("FileSize"),
                url,
                sha256: sha,
            });
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checked {
    pub version: String,
    pub path: String,
    pub size: u64,
    /// SHA-256 of ASUS's ZIP, compared with the one ASUS publishes.
    pub sha256: String,
    pub sha256_matches: bool,
    /// SHA-256 of the extracted .CAP: staging hashes the file again and refuses it if it changed.
    pub cap_sha256: String,
    pub capsule_ok: bool,
    pub board_in_capsule: String,
    pub board_matches: bool,
    pub project: String,
    pub notes: Vec<String>,
}

impl Checked {
    pub fn ok(&self) -> bool {
        self.sha256_matches && self.capsule_ok && self.board_matches
    }
}

/// Downloads the release's ZIP into `dir/<version>/`, checks ASUS's SHA-256, extracts the .CAP and checks it.
pub fn download(rel: &Release, board: &str, dir: &Path, progress: &dyn Fn(u64, u64)) -> Result<Checked> {
    let d = dir.join(&rel.version);
    std::fs::create_dir_all(&d)?;
    let zip_path = d.join(rel.url.rsplit('/').next().unwrap_or("bios.zip"));
    let mut resp = ureq::get(&rel.url).header("User-Agent", "Mozilla/5.0").call().context("download from ASUS")?;
    let total: u64 = resp.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0);
    let mut reader = resp.body_mut().as_reader();
    let mut data = Vec::with_capacity(total as usize);
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        progress(data.len() as u64, total);
    }
    std::fs::write(&zip_path, &data)?;
    check_zip(&data, &rel.version, &rel.sha256, board, &d)
}

/// Checks a downloaded ZIP (or an already present one) and extracts its .CAP into `d`.
pub fn check_zip(zip: &[u8], version: &str, expected_sha: &str, board: &str, d: &Path) -> Result<Checked> {
    use sha2::Digest;
    let sha = hex(&sha2::Sha256::digest(zip));
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).context("ASUS's ZIP")?;
    let name = (0..z.len())
        .filter_map(|i| z.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
        .find(|n| n.to_uppercase().ends_with(".CAP"))
        .context("no .CAP in ASUS's ZIP")?;
    let mut cap = Vec::new();
    z.by_name(&name)?.read_to_end(&mut cap)?;
    let path = d.join(format!("{}.cap", version));
    std::fs::write(&path, &cap)?;
    let mut c = check_capsule(&cap, board);
    c.cap_sha256 = hex(&sha2::Sha256::digest(&cap));
    c.version = version.into();
    c.path = path.display().to_string();
    c.sha256 = sha.clone();
    c.sha256_matches = !expected_sha.is_empty() && sha.eq_ignore_ascii_case(expected_sha);
    if expected_sha.is_empty() {
        c.notes.push("ASUS gives no SHA-256 for this version".into());
    }
    Ok(c)
}

/// The capsule header (AMI signed capsule, sizes) and the board named in its $ASUSROM$ block.
pub fn check_capsule(cap: &[u8], board: &str) -> Checked {
    let mut notes = Vec::new();
    let u32_at = |o: usize| cap.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).unwrap_or(0);
    let guid_ok = cap.get(..16) == Some(&AMI_SIGNED_CAPSULE[..]);
    let header = u32_at(16);
    let image = u32_at(24) as usize;
    let sizes_ok = header >= 28 && image == cap.len();
    if !guid_ok {
        notes.push("not an AMI signed capsule".into());
    }
    if !sizes_ok {
        notes.push(format!("capsule sizes do not match the file (header {header}, image {image}, file {})", cap.len()));
    }
    let find_str = |tag: &[u8], skip: usize| -> String {
        cap.windows(tag.len())
            .position(|w| w == tag)
            .map(|p| cap[p + tag.len() + skip..].iter().take(64).take_while(|c| **c != 0).map(|c| *c as char).collect())
            .unwrap_or_default()
    };
    let in_cap = find_str(b"$ASUSROM$", 7);
    let project = find_str(b"$FID", 3);
    let board_matches = !in_cap.is_empty() && in_cap.eq_ignore_ascii_case(&model_of(board));
    if !board_matches {
        notes.push(format!("the capsule is for \"{in_cap}\", this board is \"{}\"", model_of(board)));
    }
    Checked {
        version: String::new(),
        path: String::new(),
        size: cap.len() as u64,
        sha256: String::new(),
        sha256_matches: false,
        cap_sha256: String::new(),
        capsule_ok: guid_ok && sizes_ok,
        board_in_capsule: in_cap,
        board_matches,
        project,
        notes,
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Staged {
    /// OsIndications has the capsule-on-disk bit.
    pub flag: bool,
    /// BiosTuner's capsules waiting in \EFI\UpdateCapsule of the partition the firmware reads.
    pub files: Vec<String>,
    /// That partition: the boot option the firmware takes it from, and where it is.
    pub target: Option<crate::esp::Target>,
    /// BiosTuner capsules on other EFI system partitions, which the firmware does not read ("disk 0, partition 1:
    /// BiosTuner-1817.cap"). Staging, cancelling and the clean-up after a restart remove them.
    pub elsewhere: Vec<String>,
    /// BootNext now ("Boot0004"), if set.
    pub boot_next: Option<String>,
}

/// What `stage` did, kept in BiosTunerData/firmware/staged.json until the clean-up after the restart.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Marker {
    pub version: String,
    pub file: String,
    pub volume: String,
    pub location: String,
    /// The boot option BootNext was set to (the one whose partition got the capsule).
    pub boot_next: u16,
}

/// What the clean-up after a restart found and did.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cleanup {
    /// Capsules removed ("disk 1, partition 1: BiosTuner-1817.cap").
    pub removed: Vec<String>,
    /// BootNext still pointed at BiosTuner's option and was removed.
    pub boot_next_cleared: bool,
    /// Why the marker stays (the partition with the capsule is not present now).
    pub waiting: Option<String>,
}

pub fn os_indications(nv: &dyn Nvram) -> Result<u64> {
    Ok(nv.read("OsIndications", GLOBAL)?.map(|(d, _)| crate::state::get(&d, 0, 8.min(d.len() as u32)).unwrap_or(0)).unwrap_or(0))
}

fn set_os_indications(nv: &dyn Nvram, v: u64) -> Result<()> {
    nv.write("OsIndications", GLOBAL, &v.to_le_bytes(), crate::nvram::NV_BS_RT)
}

fn boot_next(nv: &dyn Nvram) -> Result<Option<u16>> {
    Ok(nv.read("BootNext", GLOBAL)?.filter(|(d, _)| d.len() >= 2).map(|(d, _)| u16::from_le_bytes([d[0], d[1]])))
}

/// "Boot0004" -> 4.
fn option_number(name: &str) -> Result<u16> {
    u16::from_str_radix(name.trim_start_matches("Boot"), 16).with_context(|| format!("boot option name {name}"))
}

fn ours(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(STAGED_PREFIX))
        .map(|e| e.path())
        .collect()
}

/// BiosTuner's capsules on every EFI system partition except `skip`; removed when `remove`.
fn capsules_on_esps(skip: Option<&str>, remove: bool) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for (vol, loc) in esps()? {
        if Some(vol.as_str()) == skip {
            continue;
        }
        with_volume(&vol, |root| {
            for f in ours(&root.join("EFI").join("UpdateCapsule")) {
                found.push(format!("{loc}: {}", f.file_name().unwrap_or_default().to_string_lossy()));
                if remove {
                    std::fs::remove_file(&f).with_context(|| format!("remove {} on {loc}", f.display()))?;
                }
            }
            Ok(())
        })?;
    }
    Ok(found)
}

fn marker_path(dir: &Path) -> PathBuf {
    dir.join("staged.json")
}

pub fn marker(dir: &Path) -> Option<Marker> {
    serde_json::from_slice(&std::fs::read(marker_path(dir)).ok()?).ok()
}

/// Copies the checked capsule into \EFI\UpdateCapsule of the partition the firmware reads (see esp.rs), pins that
/// choice with BootNext (the firmware's module reads BootNext first and deletes it), and sets the capsule-on-disk
/// bit. BiosTuner capsules on other partitions are removed first; `dir` (BiosTunerData/firmware) keeps a marker for
/// the clean-up after the restart.
pub fn stage(nv: &dyn Nvram, checked: &Checked, dir: &Path) -> Result<Staged> {
    if !checked.ok() {
        bail!("the capsule did not pass the checks: {}", checked.notes.join("; "));
    }
    let cap = std::fs::read(&checked.path).context("the downloaded capsule")?;
    let t = target(nv)?;
    let num = option_number(&t.option.name)?;
    capsules_on_esps(Some(&t.volume), true)?;
    let file = format!("{STAGED_PREFIX}{}.cap", checked.version);
    with_volume(&t.volume, |esp| {
        let d = esp.join("EFI").join("UpdateCapsule");
        std::fs::create_dir_all(&d).context("create \\EFI\\UpdateCapsule")?;
        for f in ours(&d) {
            std::fs::remove_file(f)?;
        }
        let path = d.join(&file);
        std::fs::write(&path, &cap).context("write the capsule to the EFI system partition")?;
        if std::fs::read(&path)? != cap {
            bail!("the capsule on the EFI system partition differs from the download");
        }
        // The firmware skips files marked read-only, hidden, system or directory.
        if std::fs::metadata(&path)?.permissions().readonly() {
            bail!("the staged capsule is read-only, the firmware would skip it");
        }
        Ok(())
    })?;
    let m = Marker { version: checked.version.clone(), file, volume: t.volume.clone(), location: t.location.clone(), boot_next: num };
    std::fs::create_dir_all(dir)?;
    std::fs::write(marker_path(dir), serde_json::to_vec_pretty(&m)?)?;
    nv.write("BootNext", GLOBAL, &num.to_le_bytes(), crate::nvram::NV_BS_RT).context("set BootNext")?;
    if boot_next(nv)? != Some(num) {
        bail!("BootNext reads back as {:?}, not Boot{num:04X}", boot_next(nv)?);
    }
    let v = os_indications(nv)?;
    set_os_indications(nv, v | FILE_CAPSULE_DELIVERY)?;
    staged(nv)
}

pub fn staged(nv: &dyn Nvram) -> Result<Staged> {
    let flag = os_indications(nv)? & FILE_CAPSULE_DELIVERY != 0;
    let t = target(nv)?;
    let files = with_volume(&t.volume, |esp| {
        Ok(ours(&esp.join("EFI").join("UpdateCapsule")).iter().map(|f| f.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect())
    })?;
    let elsewhere = capsules_on_esps(Some(&t.volume), false)?;
    Ok(Staged { flag, files, target: Some(t), elsewhere, boot_next: boot_next(nv)?.map(|n| format!("Boot{n:04X}")) })
}

/// Removes BiosTuner's capsules from every EFI system partition, the BootNext it set and the request bit.
pub fn cancel(nv: &dyn Nvram, dir: &Path) -> Result<Staged> {
    capsules_on_esps(None, true)?;
    let v = os_indications(nv)?;
    if v & FILE_CAPSULE_DELIVERY != 0 {
        set_os_indications(nv, v & !FILE_CAPSULE_DELIVERY)?;
    }
    if let Some(m) = marker(dir) {
        if boot_next(nv)? == Some(m.boot_next) {
            nv.write("BootNext", GLOBAL, &[], crate::nvram::NV_BS_RT).context("remove BootNext")?;
        }
        std::fs::remove_file(marker_path(dir))?;
    }
    staged(nv)
}

/// After a restart: when BiosTuner staged an update (marker in `dir`) and no request is pending any more (the
/// firmware cleared the bit, whether it flashed or not), removes BiosTuner's capsules from every EFI system
/// partition and a BootNext still pointing at BiosTuner's option. The marker stays while the partition that got the
/// capsule is missing, so the clean-up runs again when it is back.
pub fn clean_up(nv: &dyn Nvram, dir: &Path) -> Result<Option<Cleanup>> {
    let Some(m) = marker(dir) else { return Ok(None) };
    if os_indications(nv)? & FILE_CAPSULE_DELIVERY != 0 {
        return Ok(None);
    }
    let mut c = Cleanup { removed: capsules_on_esps(None, true)?, ..Default::default() };
    if boot_next(nv)? == Some(m.boot_next) {
        nv.write("BootNext", GLOBAL, &[], crate::nvram::NV_BS_RT).context("remove BootNext")?;
        c.boot_next_cleared = true;
    }
    if esps()?.iter().any(|(v, _)| *v == m.volume) {
        std::fs::remove_file(marker_path(dir))?;
    } else {
        c.waiting = Some(format!("{} ({}) is not present: its BiosTuner-{}.cap is removed when it is back", m.location, m.volume, m.version));
    }
    Ok(Some(c))
}

#[derive(Clone, Debug, Serialize)]
pub struct CapsuleResult {
    pub variable: String,
    /// When the firmware processed it (UTC, from its EFI_TIME).
    pub processed: String,
    /// EFI_STATUS: 0 = success.
    pub status: u64,
    pub status_text: String,
}

/// The firmware's report of the last capsule it processed (CapsuleLast -> CapsuleNNNN), if any.
pub fn last_result(nv: &dyn Nvram) -> Result<Option<CapsuleResult>> {
    let Some((last, _)) = nv.read("CapsuleLast", CAPSULE_REPORT)? else { return Ok(None) };
    let name: String = String::from_utf16_lossy(&last.chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).take_while(|u| *u != 0).collect::<Vec<_>>());
    let Some((d, _)) = nv.read(&name, CAPSULE_REPORT)? else { return Ok(None) };
    if d.len() < 48 {
        return Ok(None);
    }
    // EFI_CAPSULE_RESULT_VARIABLE_HEADER: total size, reserved, capsule GUID, EFI_TIME processed, EFI_STATUS.
    let t = &d[24..40];
    let year = u16::from_le_bytes([t[0], t[1]]);
    let processed = format!("{year:04}-{:02}-{:02} {:02}:{:02}:{:02}", t[2], t[3], t[4], t[5], t[6]);
    let status = u64::from_le_bytes(d[40..48].try_into().unwrap());
    let status_text = match status {
        0 => "flashed successfully".into(),
        s if s == 0x8000_0000_0000_001A => "refused: the firmware's security check failed".into(),
        s if s == 0x8000_0000_0000_0003 => "refused: unsupported capsule".into(),
        s if s == 0x8000_0000_0000_0007 => "failed: device error".into(),
        s if s == 0x8000_0000_0000_0015 => "aborted".into(),
        s => format!("EFI status 0x{s:x}"),
    };
    Ok(Some(CapsuleResult { variable: name, processed, status, status_text }))
}

#[cfg(windows)]
use crate::esp::{all as esps, target, with_volume};

// Off Windows (tests): one directory stands for the firmware's ESP (BIOSTUNER_ESP).
#[cfg(not(windows))]
fn target(_nv: &dyn Nvram) -> Result<crate::esp::Target> {
    let d = std::env::var("BIOSTUNER_ESP").context("the EFI system partition is reached on Windows only (BIOSTUNER_ESP for tests)")?;
    Ok(crate::esp::Target {
        via: "test".into(),
        option: crate::esp::BootOption { name: "Boot0004".into(), description: "test".into(), partition: None },
        volume: d,
        location: "test".into(),
    })
}
#[cfg(not(windows))]
fn esps() -> Result<Vec<(String, String)>> {
    Ok(std::env::var("BIOSTUNER_ESP").map(|d| vec![(d, "test".to_string())]).unwrap_or_default())
}
#[cfg(not(windows))]
fn with_volume<T>(volume: &str, f: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    f(Path::new(volume))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem(std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>);
    impl Nvram for Mem {
        fn read(&self, name: &str, _g: &str) -> Result<Option<(Vec<u8>, u32)>> {
            Ok(self.0.lock().unwrap().get(name).map(|d| (d.clone(), 7)))
        }
        fn write(&self, name: &str, _g: &str, data: &[u8], _a: u32) -> Result<()> {
            let mut m = self.0.lock().unwrap();
            if data.is_empty() {
                m.remove(name);
            } else {
                m.insert(name.into(), data.to_vec());
            }
            Ok(())
        }
    }

    /// Stage, clean-up while pending, a restart that does not flash, clean-up; then stage and cancel.
    #[test]
    fn stage_clean_up_and_cancel() {
        let root = std::env::temp_dir().join(format!("biostuner-stage-test-{}", std::process::id()));
        let (esp, data) = (root.join("esp"), root.join("data"));
        std::fs::create_dir_all(&esp).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        // SAFETY: the only test that reads BIOSTUNER_ESP.
        unsafe { std::env::set_var("BIOSTUNER_ESP", &esp) };
        let cap_path = root.join("1817.cap");
        std::fs::write(&cap_path, b"capsule").unwrap();
        let checked = Checked {
            version: "1817".into(),
            path: cap_path.display().to_string(),
            size: 7,
            sha256: String::new(),
            sha256_matches: true,
            cap_sha256: String::new(),
            capsule_ok: true,
            board_in_capsule: String::new(),
            board_matches: true,
            project: String::new(),
            notes: vec![],
        };
        let nv = Mem(Default::default());
        let staged_file = esp.join("EFI").join("UpdateCapsule").join("BiosTuner-1817.cap");

        let s = stage(&nv, &checked, &data).unwrap();
        assert!(s.flag && staged_file.exists() && marker(&data).is_some());
        assert_eq!(s.boot_next.as_deref(), Some("Boot0004"));
        // Pending: the clean-up leaves everything alone.
        assert!(clean_up(&nv, &data).unwrap().is_none() && staged_file.exists());
        // The firmware takes the request (clears the bit and BootNext) but finds nothing to flash.
        set_os_indications(&nv, 0).unwrap();
        nv.write("BootNext", GLOBAL, &[], 7).unwrap();
        let c = clean_up(&nv, &data).unwrap().unwrap();
        assert_eq!(c.removed, vec!["test: BiosTuner-1817.cap".to_string()]);
        assert!(!c.boot_next_cleared && c.waiting.is_none() && !staged_file.exists() && marker(&data).is_none());
        // Nothing staged: no clean-up.
        assert!(clean_up(&nv, &data).unwrap().is_none());

        // Stage, then cancel: file, BootNext, bit and marker go.
        stage(&nv, &checked, &data).unwrap();
        let s = cancel(&nv, &data).unwrap();
        assert!(!s.flag && s.files.is_empty() && s.boot_next.is_none() && !staged_file.exists() && marker(&data).is_none());
        // A BootNext someone else set is left alone by cancel.
        stage(&nv, &checked, &data).unwrap();
        nv.write("BootNext", GLOBAL, &0u16.to_le_bytes(), 7).unwrap();
        assert_eq!(cancel(&nv, &data).unwrap().boot_next.as_deref(), Some("Boot0000"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn capsule_checks() {
        let mut cap = vec![0u8; 0x2000];
        cap[..16].copy_from_slice(&AMI_SIGNED_CAPSULE);
        cap[16..20].copy_from_slice(&0x1000u32.to_le_bytes());
        cap[24..28].copy_from_slice(&0x2000u32.to_le_bytes());
        let tag = b"$ASUSROM$\x00\x00\x00\x02\x0c\x12\x11ROG-STRIX-X870-I-GAMING-WIFI\x00";
        cap[0x1100..0x1100 + tag.len()].copy_from_slice(tag);
        let c = check_capsule(&cap, "ROG STRIX X870-I GAMING WIFI");
        assert!(c.capsule_ok && c.board_matches, "{:?}", c.notes);
        let c = check_capsule(&cap, "ROG STRIX B850-I GAMING WIFI");
        assert!(!c.board_matches);
        cap[0] ^= 1;
        assert!(!check_capsule(&cap, "ROG STRIX X870-I GAMING WIFI").capsule_ok);
    }
}

/// SHA-256 of a file's bytes, lower-case hex.
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(data))
}

