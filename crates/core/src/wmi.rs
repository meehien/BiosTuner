//! ASUS's WMI interface of the BIOS (root\wmi ASUSManagement, ACPI device "AsusMbSwInterface", SMI 0xDA): it
//! reads and writes options of the Setup store by field name inside SMM, where the runtime lock of the store does
//! not apply. Driven through Windows PowerShell's CIM cmdlets (part of Windows), one process per batch.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub trait Wmi: Send + Sync {
    /// Values by option name; an unknown name maps to Err(code).
    fn get(&self, names: &[String]) -> Result<BTreeMap<String, Result<u64, u32>>>;
    /// Sets each option; the error code per option (0 = done).
    fn set(&self, values: &[(String, u64)]) -> Result<BTreeMap<String, u32>>;
}

#[derive(Deserialize)]
struct Reply {
    name: String,
    value: u64,
    error: u32,
}

#[derive(Serialize)]
struct Request<'a> {
    name: &'a str,
    value: u64,
}

const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$m = @(Get-CimInstance -Namespace root/wmi -ClassName ASUSManagement)[0]
$req = ConvertFrom-Json $env:BIOSTUNER_WMI
$out = foreach ($r in @($req.items)) {
  if ($req.set) { $x = Invoke-CimMethod -InputObject $m -MethodName SetOptionData -Arguments @{ OptionName = [string]$r.name; Value = [uint32]$r.value }; $v = $r.value }
  else { $x = Invoke-CimMethod -InputObject $m -MethodName GetOptionData -Arguments @{ OptionName = [string]$r.name }; $v = $x.Value }
  [pscustomobject]@{ name = [string]$r.name; value = [uint64]$v; error = [uint32]$x.ErrorCode }
}
ConvertTo-Json -Compress -InputObject @($out)
"#;

/// The real interface, through powershell.exe (Windows only).
pub struct AsusWmi;

impl AsusWmi {
    fn run(&self, set: bool, items: &[Request]) -> Result<Vec<Reply>> {
        if items.is_empty() {
            return Ok(vec![]);
        }
        let req = serde_json::json!({ "set": set, "items": items }).to_string();
        let out = powershell(SCRIPT, &[("BIOSTUNER_WMI", &req)])?;
        let t = out.trim();
        if t.is_empty() {
            bail!("ASUS WMI: no answer");
        }
        serde_json::from_str(t).with_context(|| format!("ASUS WMI answer: {t}"))
    }
}

impl Wmi for AsusWmi {
    fn get(&self, names: &[String]) -> Result<BTreeMap<String, Result<u64, u32>>> {
        let req: Vec<Request> = names.iter().map(|n| Request { name: n, value: 0 }).collect();
        Ok(self
            .run(false, &req)?
            .into_iter()
            .map(|r| (r.name, if r.error == 0 { Ok(r.value) } else { Err(r.error) }))
            .collect())
    }

    fn set(&self, values: &[(String, u64)]) -> Result<BTreeMap<String, u32>> {
        let req: Vec<Request> = values.iter().map(|(n, v)| Request { name: n, value: *v }).collect();
        Ok(self.run(true, &req)?.into_iter().map(|r| (r.name, r.error)).collect())
    }
}

/// Runs a Windows PowerShell script (no window), with environment variables; its standard output.
pub fn powershell(script: &str, env: &[(&str, &str)]) -> Result<String> {
    use base64::Engine;
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let enc = base64::engine::general_purpose::STANDARD.encode(utf16);
    let mut cmd = std::process::Command::new(system_powershell());
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &enc]);
    for (k, v) in env {
        cmd.env(k, v);
    }
    hide_window(&mut cmd);
    let out = cmd.output().context("start powershell.exe")?;
    if !out.status.success() {
        bail!("powershell: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn system_powershell() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// No console window for child processes of the app.
pub fn hide_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = cmd;
}

/// A stand-in for tests: options held in memory.
#[derive(Default)]
pub struct MemoryWmi(pub std::sync::Mutex<BTreeMap<String, u64>>);

impl Wmi for MemoryWmi {
    fn get(&self, names: &[String]) -> Result<BTreeMap<String, Result<u64, u32>>> {
        let m = self.0.lock().unwrap();
        Ok(names.iter().map(|n| (n.clone(), m.get(n).copied().ok_or(0xE))).collect())
    }

    fn set(&self, values: &[(String, u64)]) -> Result<BTreeMap<String, u32>> {
        let mut m = self.0.lock().unwrap();
        Ok(values
            .iter()
            .map(|(n, v)| {
                let code = if m.contains_key(n) {
                    m.insert(n.clone(), *v);
                    0
                } else {
                    0xE
                };
                (n.clone(), code)
            })
            .collect())
    }
}
