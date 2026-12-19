//! BiosTuner-cli: the app's functions from the command line (as administrator on Windows).

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use biostuner_core::apply::{Change, apply, changes_to};
use biostuner_core::catalog::{Catalog, Item, Route};
use biostuner_core::cond::item_visibility;
use biostuner_core::nvram::{FileNvram, Nvram};
use biostuner_core::state::State;
use biostuner_core::{cmo, firmware, live, paths, profile, snapshot, sys};

const HELP: &str = "BiosTuner-cli: the BIOS settings of this PC from Windows (run as administrator)

  BiosTuner-cli info                         BIOS, board, catalogue, which stores can be read and written
  BiosTuner-cli list [TEXT] [--all]          settings whose name or menu contains TEXT (--all: also read-only/hidden)
  BiosTuner-cli get ID...                    a setting's value, options and where it is
  BiosTuner-cli set ID=VALUE... [--dry-run]  write settings (a snapshot is taken first); used at the next restart
  BiosTuner-cli snapshot                     save every settings store into BiosTunerData/snapshots
  BiosTuner-cli snapshots                    list the snapshots
  BiosTuner-cli diff NAME                    what differs between a snapshot and now
  BiosTuner-cli restore NAME [--dry-run]     write the writable settings back to a snapshot's values
  BiosTuner-cli profiles                     list the profiles
  BiosTuner-cli live                         CPU power and clocks from Windows' counters (shown only)
  BiosTuner-cli values                       every setting's value as JSON
  BiosTuner-cli cmo FILE                     what an ASUS .CMO profile would change (nothing is written)
  BiosTuner-cli firmware list                ASUS's BIOS versions for this board
  BiosTuner-cli firmware check VERSION       download a version and check it (SHA-256, capsule, board)
  BiosTuner-cli firmware status              a staged update, and the firmware's report of the last one

  --nvram DIR   read and write .bin files in DIR instead of the firmware (as dump-bios-vars.ps1 makes them)
  --bios VER    the installed BIOS version, with --nvram (default: the catalogue's)";

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn nvram(dir: &Option<PathBuf>) -> Result<Box<dyn Nvram>> {
    if let Some(d) = dir {
        return Ok(Box::new(FileNvram(d.clone())));
    }
    #[cfg(windows)]
    {
        Ok(Box::new(biostuner_core::nvram::FirmwareNvram::open()?))
    }
    #[cfg(not(windows))]
    {
        bail!("the firmware is only reachable on Windows: use --nvram DIR")
    }
}

fn path_of(cat: &Catalog, it: &Item) -> String {
    let mut parts = vec![];
    let mut f = it.form.clone();
    let mut guard = 0;
    while let Some(id) = f {
        let Some(form) = cat.forms.iter().find(|x| x.id == id) else { break };
        parts.push(form.title.clone().unwrap_or_default());
        f = form.parent.clone();
        guard += 1;
        if guard > 20 {
            break;
        }
    }
    parts.reverse();
    parts.join(" > ")
}

fn show(cat: &Catalog, st: &State, it: &Item) -> String {
    let v = st.value(it);
    let label = v.and_then(|v| it.option_values().into_iter().find(|(o, _)| *o == v).map(|(_, l)| l));
    let value = match (v, label, st.text(it)) {
        (Some(v), Some(l), _) => format!("{l} ({v})"),
        (Some(v), None, _) => v.to_string(),
        (None, _, Some(t)) => format!("\"{t}\""),
        _ => "-".into(),
    };
    let route = match it.route {
        Route::Direct => "direct",
        Route::Wmi => "wmi",
        Route::Readonly => "read-only",
    };
    format!("{:<26} {:<48} {:<22} {:<9} {}", it.id, it.prompt, value, route, path_of(cat, it))
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let take_opt = |args: &mut Vec<String>, name: &str| -> Option<String> {
        let i = args.iter().position(|a| a == name)?;
        args.remove(i);
        (i < args.len()).then(|| args.remove(i))
    };
    let flag = |args: &mut Vec<String>, name: &str| -> bool {
        let n = args.len();
        args.retain(|a| a != name);
        n != args.len()
    };
    let nv_dir = take_opt(&mut args, "--nvram").map(PathBuf::from);
    let bios_opt = take_opt(&mut args, "--bios");
    let dry = flag(&mut args, "--dry-run");
    let all = flag(&mut args, "--all");
    let cat = Catalog::for_bios(&sys::system().bios);
    let cat = if nv_dir.is_some() { Catalog::builtin() } else { cat };
    let Some(cmd) = args.first().cloned() else {
        println!("{HELP}");
        return Ok(());
    };
    let rest = &args[1..];
    let system = sys::system();
    // After a restart: remove what a staged BIOS update left (only when BiosTuner staged one and nothing is pending).
    if nv_dir.is_none() && paths::sub("firmware").is_ok_and(|d| firmware::marker(&d).is_some()) {
        let nv = nvram(&nv_dir)?;
        match firmware::clean_up(nv.as_ref(), &paths::sub("firmware")?, &system.bios) {
            Ok(Some(c)) => eprintln!("BIOS {} installed: removed {:?}{}", c.installed, c.removed, c.waiting.map(|w| format!("; {w}")).unwrap_or_default()),
            Ok(None) => {}
            Err(e) => eprintln!("BIOS update clean-up failed: {e:#}"),
        }
    }
    let bios = bios_opt.unwrap_or_else(|| if nv_dir.is_some() { cat.bios.clone() } else { system.bios.clone() });
    match cmd.as_str() {
        "info" => {
            println!("BIOS {} ({}), board {} {}, administrator: {}", system.bios, system.bios_date, system.vendor, system.board, system.admin);
            println!("catalogue: BIOS {} of {}, {} settings in {} forms", cat.bios, cat.board, cat.items.len(), cat.forms.len());
            if bios != cat.bios {
                println!("warning: the installed BIOS is not the catalogue's: nothing will be written");
            }
            let nv = nvram(&nv_dir)?;
            let st = State::read(&cat, nv.as_ref());
            for s in cat.used_stores() {
                let n = cat.items.iter().filter(|i| i.store.as_deref() == Some(&s.name)).count();
                let read = st.stores.get(&s.name).map(|d| format!("{} bytes", d.size)).unwrap_or_else(|| st.missing.get(&s.name).cloned().unwrap_or_default());
                println!("  {:<30} {:>4} settings  {:<9} {}", s.name, n, format!("{:?}", s.route).to_lowercase(), read);
            }
        }
        "list" => {
            let nv = nvram(&nv_dir)?;
            let st = State::read(&cat, nv.as_ref());
            let idx = cat.index();
            let get = |id: &str| idx.get(id).and_then(|i| st.value(i));
            let text = rest.join(" ").to_lowercase();
            for it in &cat.items {
                if !all && (it.route == Route::Readonly || item_visibility(it, &get).hidden) {
                    continue;
                }
                if !text.is_empty() && !it.prompt.to_lowercase().contains(&text) && !path_of(&cat, it).to_lowercase().contains(&text) {
                    continue;
                }
                println!("{}", show(&cat, &st, it));
            }
        }
        "get" => {
            let nv = nvram(&nv_dir)?;
            let st = State::read(&cat, nv.as_ref());
            for id in rest {
                let it = cat.item(id).with_context(|| format!("no setting {id}"))?;
                println!("{}", show(&cat, &st, it));
                println!("  store {:?} offset {:?} size {} field {:?} wmi {:?}", it.store, it.offset, it.size, it.field, it.wmi);
                if !it.options.is_empty() {
                    println!("  options: {}", it.option_values().iter().map(|(v, l)| format!("{v}={l}")).collect::<Vec<_>>().join(", "));
                } else if it.kind == "numeric" {
                    println!("  range {:?}..{:?} step {:?}, default {:?}", it.min, it.max, it.step, it.default);
                }
                if !it.help.is_empty() {
                    println!("  {}", it.help);
                }
            }
        }
        "set" => {
            let changes = rest
                .iter()
                .map(|a| {
                    let (id, v) = a.split_once('=').with_context(|| format!("{a}: expected ID=VALUE"))?;
                    Ok(Change { id: id.into(), value: v.parse().with_context(|| format!("{a}: value"))? })
                })
                .collect::<Result<Vec<_>>>()?;
            let nv = nvram(&nv_dir)?;
            let st = State::read(&cat, nv.as_ref());
            for c in &changes {
                if let Some(why) = biostuner_core::apply::check(&cat, &st, &changes, c) {
                    bail!("{}: {why}", c.id);
                }
                let it = cat.item(&c.id).unwrap();
                println!("{}: {:?} -> {}", it.prompt, st.value(it), c.value);
            }
            if bios != cat.bios {
                bail!("the installed BIOS is {bios}, the catalogue is for {}: nothing written", cat.bios);
            }
            if dry {
                println!("dry run: nothing written");
                return Ok(());
            }
            let rep = apply(&cat, nv.as_ref(), &biostuner_core::wmi::AsusWmi, &bios, &changes, &paths::sub("snapshots")?)?;
            println!("snapshot {}", rep.snapshot);
            for o in &rep.outcomes {
                println!("{} {}: {:?} -> {} ({})", if o.ok { "ok  " } else { "FAIL" }, o.prompt, o.from, o.to, o.message);
            }
            if !rep.ok() {
                bail!("not everything was written");
            }
        }
        "snapshot" => {
            let nv = nvram(&nv_dir)?;
            let st = State::read(&cat, nv.as_ref());
            println!("{}", snapshot::take(&cat, &st, &paths::sub("snapshots")?, "taken by hand")?);
        }
        "snapshots" => {
            for m in snapshot::list(&paths::sub("snapshots")?) {
                println!("{}  BIOS {}  {} stores  {}", m.name, m.bios, m.stores.len(), m.reason);
            }
        }
        "diff" | "restore" => {
            let name = rest.first().context("which snapshot?")?;
            let nv = nvram(&nv_dir)?;
            let now = State::read(&cat, nv.as_ref());
            let dir = paths::sub("snapshots")?;
            let then = snapshot::load(&cat, &dir, name)?;
            if cmd == "diff" {
                for it in &cat.items {
                    let (a, b) = (now.value(it), then.value(it));
                    if a != b {
                        println!("{:<26} {:<48} {:?} -> now {:?}", it.id, it.prompt, b, a);
                    }
                }
                return Ok(());
            }
            let changes = changes_to(&cat, &now, &then);
            for c in &changes {
                println!("{}: -> {}", cat.item(&c.id).unwrap().prompt, c.value);
            }
            if dry || changes.is_empty() {
                println!("{}", if changes.is_empty() { "nothing to change" } else { "dry run: nothing written" });
                return Ok(());
            }
            let rep = apply(&cat, nv.as_ref(), &biostuner_core::wmi::AsusWmi, &bios, &changes, &dir)?;
            for o in &rep.outcomes {
                println!("{} {} ({})", if o.ok { "ok  " } else { "FAIL" }, o.prompt, o.message);
            }
        }
        "profiles" => {
            for p in profile::list(&paths::sub("profiles")?) {
                println!("{}  BIOS {}  {} settings", p.name, p.bios, p.values.len());
            }
        }
        "values" => {
            let nv = nvram(&nv_dir)?;
            println!("{}", serde_json::to_string(&State::read(&cat, nv.as_ref()).values(&cat)?)?);
        }
        "cmo" => {
            let raw = std::fs::read(rest.first().context("which .CMO?")?)?;
            let c = cmo::parse(&raw)?;
            let nv = nvram(&nv_dir)?;
            let now = State::read(&cat, nv.as_ref());
            let plan = cmo::plan(&cat, &now, &c.state(&cat));
            println!("board {}; {} changes ({} translated from Ai Tweaker), {} locked settings differ", c.board, plan.changes.len(), plan.translated.len(), plan.locked.len());
            for ch in &plan.changes {
                let it = cat.item(&ch.id).unwrap();
                println!("  {:<48} {:?} -> {}{}", it.prompt, now.value(it), ch.value, if plan.translated.contains(&ch.id) { "  (from Ai Tweaker)" } else { "" });
            }
            for (id, a, b) in plan.locked.iter().take(40) {
                println!("  locked {:<41} {:?} -> {:?}", cat.item(id).unwrap().prompt, a, b);
            }
        }
        "firmware" => {
            let board = if system.board.is_empty() { cat.board.clone() } else { system.board.clone() };
            match rest.first().map(String::as_str) {
                Some("list") => {
                    for r in firmware::releases(&board)? {
                        println!("{:<6} {:<11} {:<5} {:>6}  {}", r.version, r.date, if r.release { "" } else { "beta" }, r.size, r.description.lines().next().unwrap_or(""));
                    }
                }
                Some("check") => {
                    let v = rest.get(1).context("which version?")?;
                    let rel = firmware::releases(&board)?.into_iter().find(|r| &r.version == v).context("no such version")?;
                    let c = firmware::download(&rel, &board, &paths::sub("firmware")?, &|_, _| {})?;
                    println!("{}", serde_json::to_string_pretty(&c)?);
                    println!("{}", if c.ok() { "passes the checks" } else { "does NOT pass the checks" });
                }
                Some("status") => {
                    let nv = nvram(&nv_dir)?;
                    println!("OsIndications 0x{:x}", firmware::os_indications(nv.as_ref())?);
                    println!("staged: {:?}", firmware::staged(nv.as_ref(), &paths::sub("firmware")?)?);
                    println!("last capsule: {:?}", firmware::last_result(nv.as_ref())?);
                    println!("BitLocker on the system drive: {}", match biostuner_core::sys::bitlocker_on() { Some(true) => "on", Some(false) => "off or suspended", None => "unknown" });
                }
                _ => bail!("firmware list | check VERSION | status"),
            }
        }
        "live" => {
            // The first collection only starts the rate counters; the second gives a one-second average.
            let mut sm = live::Sampler::new(1)?;
            sm.next()?;
            let l = sm.next()?;
            println!("{}", serde_json::to_string_pretty(&l)?);
        }
        _ => {
            println!("{HELP}");
            bail!("unknown command {cmd}");
        }
    }
    Ok(())
}
