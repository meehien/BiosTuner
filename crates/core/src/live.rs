//! What the CPU uses right now, to show it and to check that a setting took effect after the restart:
//! HWiNFO's shared memory (HWiNFO with SensorsSM=1 in HWiNFO64.INI) for temperatures, power and the active PPT
//! limit, and ryzen-smu-cli (CoreCycler's tools) for the Curve Optimizer offsets and the PBO scalar.

use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Live {
    /// Why HWiNFO's readings are missing, empty when they are there.
    pub hwinfo_note: String,
    pub tctl: Option<f64>,
    pub ppt_w: Option<f64>,
    /// PPT / "CPU PPT Limit %": the limit the CPU uses.
    pub ppt_limit_w: Option<f64>,
    pub tdc_pct: Option<f64>,
    pub edc_pct: Option<f64>,
    pub thermal_pct: Option<f64>,
    pub freq_limit_mhz: Option<f64>,
    pub core_clock_max_mhz: Option<f64>,
    pub vcore: Option<f64>,
    /// Why ryzen-smu-cli's readings are missing, empty when they are there.
    pub smu_note: String,
    pub pbo_scalar: Option<u32>,
    pub co_offsets: Vec<i32>,
}

/// A reading of HWiNFO's shared memory.
#[derive(Clone, Debug, Serialize)]
pub struct Reading {
    pub sensor: String,
    pub label: String,
    pub unit: String,
    pub value: f64,
}

pub fn read(smu_cli: Option<&std::path::Path>) -> Live {
    let mut l = Live::default();
    match hwinfo() {
        Ok(r) => fill(&mut l, &r),
        Err(e) => l.hwinfo_note = e,
    }
    match smu_cli {
        Some(p) if p.exists() => match smu(p) {
            Ok((s, o)) => {
                l.pbo_scalar = s;
                l.co_offsets = o;
            }
            Err(e) => l.smu_note = e,
        },
        Some(p) => l.smu_note = format!("{} not found", p.display()),
        None => l.smu_note = "ryzen-smu-cli is not set (Settings)".into(),
    }
    l
}

fn fill(l: &mut Live, r: &[Reading]) {
    let first = |label: &str| r.iter().find(|x| x.label == label).map(|x| x.value);
    l.tctl = first("CPU (Tctl/Tdie)");
    l.ppt_w = first("CPU PPT");
    let pct = first("CPU PPT Limit");
    l.ppt_limit_w = match (l.ppt_w, pct) {
        (Some(w), Some(p)) if p > 0.0 => Some((w / p * 1000.0).round() / 10.0),
        _ => None,
    };
    l.tdc_pct = first("CPU TDC Limit");
    l.edc_pct = first("CPU EDC Limit");
    l.thermal_pct = first("Thermal Limit");
    l.freq_limit_mhz = first("Frequency Limit - Global");
    l.vcore = first("CPU Core Voltage (SVI3 TFN)").or_else(|| first("Vcore"));
    l.core_clock_max_mhz = r
        .iter()
        .filter(|x| x.label.starts_with("Core ") && x.label.ends_with(" Clock") && x.unit == "MHz")
        .map(|x| x.value)
        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
}

/// `--get-pbo-scalar` and `--get-offsets-terse` of ryzen-smu-cli.
fn smu(p: &std::path::Path) -> Result<(Option<u32>, Vec<i32>), String> {
    let run = |arg: &str| -> Result<String, String> {
        let mut c = std::process::Command::new(p);
        c.arg(arg);
        crate::wmi::hide_window(&mut c);
        let o = c.output().map_err(|e| format!("ryzen-smu-cli: {e}"))?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let s = run("--get-pbo-scalar")?;
    let scalar = s.split(':').nth(1).and_then(|x| x.trim().parse().ok());
    let o = run("--get-offsets-terse")?;
    let offsets = o
        .lines()
        .rev()
        .find(|l| l.contains(','))
        .map(|l| l.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_default();
    Ok((scalar, offsets))
}

#[cfg(not(windows))]
pub fn hwinfo() -> Result<Vec<Reading>, String> {
    Err("HWiNFO is a Windows program".into())
}

#[cfg(windows)]
pub fn hwinfo() -> Result<Vec<Reading>, String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Memory::{FILE_MAP_READ, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile};
    use windows::core::w;
    unsafe {
        let h = OpenFileMappingW(FILE_MAP_READ.0, false, w!("Global\\HWiNFO_SENS_SM2"))
            .map_err(|_| "HWiNFO's shared memory is not there: start HWiNFO with SensorsSM=1 in HWiNFO64.INI".to_string())?;
        let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0);
        if view.Value.is_null() {
            let _ = CloseHandle(h);
            return Err("HWiNFO's shared memory could not be mapped".into());
        }
        let base = view.Value as *const u8;
        let u32_at = |o: usize| std::ptr::read_unaligned(base.add(o) as *const u32) as usize;
        let text = |o: usize, n: usize| {
            let b = std::slice::from_raw_parts(base.add(o), n);
            let end = b.iter().position(|c| *c == 0).unwrap_or(n);
            String::from_utf8_lossy(&b[..end]).into_owned()
        };
        let (off_s, size_s, num_s) = (u32_at(20), u32_at(24), u32_at(28));
        let (off_e, size_e, num_e) = (u32_at(32), u32_at(36), u32_at(40));
        let mut out = Vec::with_capacity(num_e);
        if num_e < 100_000 && num_s < 10_000 {
            for i in 0..num_e {
                let p = off_e + i * size_e;
                let s_idx = u32_at(p + 8);
                let sensor = if s_idx < num_s { text(off_s + s_idx * size_s + 8 + 128, 128) } else { String::new() };
                out.push(Reading {
                    sensor,
                    label: text(p + 12 + 128, 128),
                    unit: text(p + 12 + 256, 16),
                    value: std::ptr::read_unaligned(base.add(p + 12 + 256 + 16) as *const f64),
                });
            }
        }
        let _ = UnmapViewOfFile(view);
        let _ = CloseHandle(h);
        Ok(out)
    }
}
