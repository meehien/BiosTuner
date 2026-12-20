//! Labels and formats the UI shows: option labels, units, numbers in en-GB style, dates in local time.

use biostuner_core::catalog::Item;

const UNITS: &[&str] = &["mW", "mA", "mV", "MHz", "W", "A", "V", "%", "ns", "C", "°C", "KHz", "kHz"];

/// A unit at the end of the prompt ("PPT Limit [mW]" -> "mW").
pub fn unit_of(item: &Item) -> &'static str {
    let p = item.prompt.trim_end();
    if let Some(open) = p.rfind('[')
        && p.ends_with(']')
    {
        let u = &p[open + 1..p.len() - 1];
        if let Some(k) = UNITS.iter().find(|x| **x == u) {
            return k;
        }
    }
    ""
}

/// The prompt without its unit.
pub fn prompt_of(item: &Item) -> String {
    let p = item.prompt.trim_end();
    if !unit_of(item).is_empty()
        && let Some(open) = p.rfind('[')
    {
        return p[..open].trim().to_string();
    }
    p.trim().to_string()
}

/// 1234567 -> "1,234,567"
pub fn thousands(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// A decimal with at most one digit after the point and thousands separators ("1,234.5", "300").
fn one_decimal(x: f64) -> String {
    let r = (x * 10.0).round() / 10.0;
    let whole = r.trunc() as u64;
    let frac = ((r - r.trunc()) * 10.0).round() as u64;
    if frac == 0 { thousands(whole) } else { format!("{}.{}", thousands(whole), frac) }
}

pub fn fmt_num(item: &Item, v: u64) -> String {
    let u = unit_of(item);
    if (u == "mW" || u == "mA") && v >= 1000 {
        if v >= 999_000_000 {
            return "unlimited".into();
        }
        return format!("{} {}", one_decimal(v as f64 / 1000.0), if u == "mW" { "W" } else { "A" });
    }
    if u.is_empty() { thousands(v) } else { format!("{} {u}", thousands(v)) }
}

/// The label of a value: its option, else the number with its unit.
pub fn label_of(item: &Item, v: Option<u64>) -> String {
    let Some(v) = v else { return "–".into() };
    if let Some((_, l)) = item.option_values().into_iter().find(|(o, _)| *o == v) {
        return l;
    }
    fmt_num(item, v)
}

/// +5, −5, 0 (with a real minus sign).
pub fn signed(v: i64) -> String {
    match v {
        v if v > 0 => format!("+{v}"),
        v if v < 0 => format!("−{}", -v),
        _ => "0".into(),
    }
}

/// +5, -5 (ASCII, as typed).
pub fn signed_ascii(v: i64) -> String {
    if v > 0 { format!("+{v}") } else { v.to_string() }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec"];

/// Local date and time of a UNIX time: (year, month 1-12, day, hour, minute).
pub fn local(t: u64) -> (i64, u32, u32, u32, u32) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
        let ft = (t + 11_644_473_600) * 10_000_000;
        let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
        let mut utc = SYSTEMTIME::default();
        let mut loc = SYSTEMTIME::default();
        unsafe {
            if FileTimeToSystemTime(&f, &mut utc).is_ok() && SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).is_ok() {
                return (loc.wYear as i64, loc.wMonth as u32, loc.wDay as u32, loc.wHour as u32, loc.wMinute as u32);
            }
        }
    }
    civil(t)
}

/// UTC date and time of a UNIX time.
pub fn civil(t: u64) -> (i64, u32, u32, u32, u32) {
    let days = (t / 86400) as i64;
    let secs = t % 86400;
    // Howard Hinnant's days-to-civil.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d, (secs / 3600) as u32, ((secs % 3600) / 60) as u32)
}

/// "19 Dec 2026, 14:05"
pub fn fmt_time(t: u64) -> String {
    let (y, m, d, h, mi) = local(t);
    format!("{d} {} {y}, {h:02}:{mi:02}", MONTHS[(m - 1) as usize])
}

/// "5 Dec 2026"
pub fn fmt_day(t: u64) -> String {
    let (y, m, d, ..) = local(t);
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// "just now", "5 min ago", "33 h ago", "4 days ago"
pub fn fmt_ago(t: u64, now: u64) -> String {
    let s = now as f64 - t as f64;
    if s < 90.0 {
        "just now".into()
    } else if s < 3600.0 {
        format!("{} min ago", (s / 60.0).round())
    } else if s < 86400.0 * 2.0 {
        format!("{} h ago", (s / 3600.0).round())
    } else {
        format!("{} days ago", (s / 86400.0).round())
    }
}

/// The BIOS date "09/18/2026" as "18 Sept 2026".
pub fn bios_date(d: &str) -> String {
    let p: Vec<&str> = d.split('/').collect();
    if p.len() == 3
        && let (Ok(m), Ok(day), Ok(y)) = (p[0].parse::<usize>(), p[1].parse::<u32>(), p[2].parse::<u32>())
        && (1..=12).contains(&m)
    {
        return format!("{day} {} {y}", MONTHS[m - 1]);
    }
    d.to_string()
}

/// Splits text around the first match of `q` (case ignored): (before, match, after).
pub fn match_parts(text: &str, q: &str) -> Option<(String, String, String)> {
    if q.is_empty() {
        return None;
    }
    let lower = text.to_lowercase();
    let i = lower.find(&q.to_lowercase())?;
    // Lower-casing keeps byte lengths for the ASCII prompts of the BIOS; check the cut points anyway.
    let j = i + q.len();
    if !text.is_char_boundary(i) || !text.is_char_boundary(j.min(text.len())) {
        return None;
    }
    Some((text[..i].to_string(), text[i..j.min(text.len())].to_string(), text[j.min(text.len())..].to_string()))
}

/// toFixed: a number with `d` digits after the point.
pub fn fixed(x: f64, d: usize) -> String {
    format!("{x:.d$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(999), "999");
        assert_eq!(civil(1797689136), (2026, 12, 19, 14, 5));
        assert_eq!(bios_date("09/18/2026"), "18 Sept 2026");
        assert_eq!(fmt_ago(1797689136, 1797689136 + 33 * 3600), "33 h ago");
        assert_eq!(signed(-22), "−22");
        assert_eq!(match_parts("Curve Optimizer", "opt"), Some(("Curve ".into(), "Opt".into(), "imizer".into())));
        assert_eq!(one_decimal(1234.56), "1,234.6");
    }
}
