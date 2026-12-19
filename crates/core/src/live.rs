//! The CPU right now, from what Windows itself measures (no HWiNFO, no driver): the CPU's RAPL energy counters as
//! Windows' "Energy Meter" performance counters (package and per-core power) and the per-core clocks Windows derives
//! from the cores' APERF/MPERF ("Processor Information", Actual Frequency), plus utility and Windows' performance
//! limit. Windows collects them once a second and signals an event; nothing polls. Read only.
//!
//! Not available without a kernel driver, so not shown: the CPU temperature (Tctl is an SMN register; this board has
//! no ACPI thermal zone and ASUS's WMI hardware functions are stubs) and the limits the SMU applies (PPT/TDC/EDC in use).

use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Live {
    /// Why readings are missing, empty when they are there.
    pub note: String,
    /// Package power (RAPL), W.
    pub package_w: Option<f64>,
    /// Per physical core: power (RAPL), W.
    pub core_w: Vec<Option<f64>>,
    /// Per physical core: the faster of its threads' effective clocks, MHz.
    pub core_mhz: Vec<Option<f64>>,
    /// All logical processors: % Processor Utility.
    pub utility_pct: Option<f64>,
    /// Windows' % Performance Limit (100 = not limited).
    pub perf_limit_pct: Option<f64>,
    /// Samples taken since the sampler started (0 until the first full second).
    pub samples: u64,
}

#[cfg(windows)]
pub use imp::Sampler;

#[cfg(windows)]
mod imp {
    use super::Live;
    use anyhow::{Result, bail};
    use std::collections::HashMap;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Performance::*;
    use windows::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX};
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
    use windows::core::{HSTRING, PCWSTR};

    /// A PDH query that Windows collects every `interval_s` seconds, signalling an event after each collection.
    pub struct Sampler {
        query: PDH_HQUERY,
        energy: PDH_HCOUNTER,
        freq: PDH_HCOUNTER,
        utility: PDH_HCOUNTER,
        limit: PDH_HCOUNTER,
        event: HANDLE,
        /// (group, processor number) -> physical core index, in Windows' core order.
        core_of: HashMap<(u32, u32), usize>,
        cores: usize,
        samples: u64,
    }

    // PDH query and counter handles may be used from any thread; the sampler is used from one at a time.
    unsafe impl Send for Sampler {}

    /// Doubles, not capped at 100 (PDH_FMT_NOCAP100 = 0x8000: % Processor Utility goes above 100 when boosting).
    const FMT: PDH_FMT = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000);

    fn check(what: &str, status: u32) -> Result<()> {
        if status != 0 {
            bail!("{what}: PDH status 0x{status:08x}");
        }
        Ok(())
    }

    impl Sampler {
        pub fn new(interval_s: u32) -> Result<Self> {
            let core_of = core_map()?;
            let cores = core_of.values().copied().max().map_or(0, |m| m + 1);
            unsafe {
                let mut query = PDH_HQUERY::default();
                check("PdhOpenQuery", PdhOpenQueryW(PCWSTR::null(), 0, &mut query))?;
                let add = |path: &str| -> Result<PDH_HCOUNTER> {
                    let mut c = PDH_HCOUNTER::default();
                    check(path, PdhAddEnglishCounterW(query, &HSTRING::from(path), 0, &mut c))?;
                    Ok(c)
                };
                let energy = add(r"\Energy Meter(*)\Power")?;
                let freq = add(r"\Processor Information(*)\Actual Frequency")?;
                let utility = add(r"\Processor Information(_Total)\% Processor Utility")?;
                let limit = add(r"\Processor Information(_Total)\% Performance Limit")?;
                let event = CreateEventW(None, false, false, PCWSTR::null())?;
                check("PdhCollectQueryDataEx", PdhCollectQueryDataEx(query, interval_s, event))?;
                Ok(Sampler { query, energy, freq, utility, limit, event, core_of, cores, samples: 0 })
            }
        }

        /// Waits for Windows' next collection (event driven) and returns the readings.
        pub fn next(&mut self) -> Result<Live> {
            let w = unsafe { WaitForSingleObject(self.event, INFINITE) };
            if w != WAIT_OBJECT_0 {
                bail!("waiting for the counters failed (0x{:x})", w.0);
            }
            self.samples += 1;
            Ok(self.read())
        }

        fn read(&self) -> Live {
            let mut l = Live { core_w: vec![None; self.cores], core_mhz: vec![None; self.cores], samples: self.samples, ..Default::default() };
            let mut missing = Vec::new();
            match array(self.energy) {
                Some(items) => {
                    for (name, v) in items {
                        // Instances: RAPL_Package0_PKG, RAPL_Package0_Core<N>_CORE (case varies); values in milliwatts.
                        let name = name.to_ascii_lowercase();
                        if name.ends_with("_pkg") {
                            l.package_w = Some(v / 1000.0);
                        } else if let Some(n) = name.split("_core").nth(1).and_then(|s| s.trim_end_matches("_core").parse::<usize>().ok()) {
                            if n < l.core_w.len() {
                                l.core_w[n] = Some(v / 1000.0);
                            }
                        }
                    }
                }
                None => missing.push("power (Energy Meter)"),
            }
            match array(self.freq) {
                Some(items) => {
                    for (name, v) in items {
                        // Instances "<group>,<number>"; "_Total" and "<group>,_Total" are skipped.
                        let mut it = name.split(',');
                        let (Some(g), Some(n)) = (it.next().and_then(|s| s.parse().ok()), it.next().and_then(|s| s.parse().ok())) else { continue };
                        if let Some(&c) = self.core_of.get(&(g, n)) {
                            l.core_mhz[c] = Some(l.core_mhz[c].map_or(v, |m: f64| m.max(v)));
                        }
                    }
                }
                None => missing.push("clocks"),
            }
            l.utility_pct = single(self.utility);
            l.perf_limit_pct = single(self.limit);
            if !missing.is_empty() {
                l.note = format!("Windows gives no {}", missing.join(" or "));
            }
            l
        }
    }

    impl Drop for Sampler {
        fn drop(&mut self) {
            unsafe {
                let _ = PdhCloseQuery(self.query);
                let _ = CloseHandle(self.event);
            }
        }
    }

    /// PDH_CSTATUS_VALID_DATA (0) and PDH_CSTATUS_NEW_DATA (1) both carry a value.
    fn valid(status: u32) -> bool {
        status <= 1
    }

    fn single(c: PDH_HCOUNTER) -> Option<f64> {
        let mut v = PDH_FMT_COUNTERVALUE::default();
        let s = unsafe { PdhGetFormattedCounterValue(c, FMT, None, &mut v) };
        (s == 0 && valid(v.CStatus)).then(|| unsafe { v.Anonymous.doubleValue })
    }

    fn array(c: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        unsafe {
            let (mut size, mut count) = (0u32, 0u32);
            let s = PdhGetFormattedCounterArrayW(c, FMT, &mut size, &mut count, None);
            if s != PDH_MORE_DATA || size == 0 {
                return None;
            }
            // The buffer holds the items followed by their names: u64-aligned storage of `size` bytes.
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, FMT, &mut size, &mut count, Some(items)) != 0 {
                return None;
            }
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count as usize {
                let it = &*items.add(i);
                if valid(it.FmtValue.CStatus) {
                    out.push((it.szName.to_string().unwrap_or_default(), it.FmtValue.Anonymous.doubleValue));
                }
            }
            Some(out)
        }
    }

    /// Windows' physical cores in order, each with the (group, number) of its logical processors.
    fn core_map() -> Result<HashMap<(u32, u32), usize>> {
        unsafe {
            let mut len = 0u32;
            let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len);
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            GetLogicalProcessorInformationEx(RelationProcessorCore, Some(buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX), &mut len)?;
            let base = buf.as_ptr() as *const u8;
            let (mut off, mut core) = (0usize, 0usize);
            let mut map = HashMap::new();
            while off < len as usize {
                let e = &*(base.add(off) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX);
                let p = &e.Anonymous.Processor;
                for g in std::slice::from_raw_parts(p.GroupMask.as_ptr(), p.GroupCount as usize) {
                    for bit in 0..usize::BITS {
                        if g.Mask & (1usize << bit) != 0 {
                            map.insert((g.Group as u32, bit), core);
                        }
                    }
                }
                core += 1;
                off += e.Size as usize;
            }
            Ok(map)
        }
    }
}

/// Stand-in off Windows: no readings.
#[cfg(not(windows))]
pub struct Sampler;

#[cfg(not(windows))]
impl Sampler {
    pub fn new(_interval_s: u32) -> anyhow::Result<Self> {
        anyhow::bail!("CPU readings come from Windows' performance counters")
    }
    pub fn next(&mut self) -> anyhow::Result<Live> {
        anyhow::bail!("not Windows")
    }
}
