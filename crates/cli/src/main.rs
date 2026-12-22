//! BiosTuner-cli: the app's functions from the command line (as administrator on Windows).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use biostuner_core::apply::{Change, apply};
use biostuner_core::catalog::{Catalog, Item, Route};
use biostuner_core::cond::item_visibility;
use biostuner_core::nvram::{FileNvram, Nvram};
use biostuner_core::state::State;
use biostuner_core::{advice, carry, catalog, cmo, drives, firmware, live, paths, snapshot, sys};

const HELP: &str = "BiosTuner-cli: the BIOS settings of this PC from Windows (run as administrator)

  BiosTuner-cli info                         BIOS, board, catalogue, which stores can be read and written
  BiosTuner-cli list [TEXT] [--all]          settings whose name or menu contains TEXT (--all: also read-only/hidden)
  BiosTuner-cli get ID...                    a setting's value, options and where it is
  BiosTuner-cli set ID=VALUE... [--dry-run]  write AMD Overclocking / Setup settings straight into NVRAM (tests;
                                             the app writes .CMO profiles instead)
  BiosTuner-cli snapshot                     save every settings store into BiosTunerData/snapshots
  BiosTuner-cli snapshots                    list the snapshots
  BiosTuner-cli diff NAME                    what differs between a snapshot and now
  BiosTuner-cli live                         CPU power and clocks from Windows' counters (shown only)
  BiosTuner-cli values                       every setting's value as JSON
  BiosTuner-cli drives                       the drives a profile or a BIOS file can go to
  BiosTuner-cli catalogue list               the settings catalogues (built in and imported) and the one in use
  BiosTuner-cli catalogue export VER [OUT]   a built-in catalogue as a file to import elsewhere
  BiosTuner-cli catalogue from-capsule FILE.CAP VER [DIR]
                                             the catalogue of a BIOS version from ASUS's .CAP: DIR/catalog.json and
                                             DIR/struct-fields.tsv (DIR: catalog/VER)
  BiosTuner-cli catalogue make CATALOG.json PROFILE.CMO [OUT]
                                             a catalogue file from a catalog.json and a .CMO saved by that BIOS
  BiosTuner-cli catalogue import FILE        use a catalogue file (copied into BiosTunerData/catalogues)
  BiosTuner-cli catalogue compare A B        what differs for a profile between two catalogues (versions or files)
  BiosTuner-cli cmo template IN.CMO OUT.cmo  a profile template: the .CMO with every settings block zeroed
  BiosTuner-cli cmo show FILE                what an ASUS .CMO profile changes against the BIOS now
  BiosTuner-cli cmo write OUT.CMO [--from FILE.CMO | --from snapshot:NAME] [ID=VALUE | ID=TEXT]...
                                             write a .CMO: the BIOS now (or the given start) with the changes;
                                             load it in the BIOS: Tool > ASUS User Profile > Load from USB; a
                                             snapshot of another BIOS version is carried over to this one
  BiosTuner-cli firmware list                ASUS's BIOS versions for this board
  BiosTuner-cli firmware check VERSION       download a version and check it (SHA-256, capsule, board)
  BiosTuner-cli firmware put VERSION DRIVE   download, check and copy a version's .CAP to DRIVE (e.g. F:) for EZ Flash
  BiosTuner-cli firmware status              the firmware's report of the last capsule, BitLocker

  --nvram DIR   read and write the stores as .bin files in DIR (one per store, named after it) instead of the firmware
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

/// A value as the BIOS shows it: the option's label, or the number.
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
    let system0 = sys::system();
    let cat_dir = paths::sub("catalogues").ok();
    let loaded = Catalog::load_for(&system0.bios, &system0.board, cat_dir.as_deref());
    let cat = if nv_dir.is_some() { Catalog::builtin() } else { loaded.cat };
    let Some(cmd) = args.first().cloned() else {
        println!("{HELP}");
        return Ok(());
    };
    let rest = &args[1..];
    let system = sys::system();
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
                if it.internal {
                    continue;
                }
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
            let rep = apply(&cat, nv.as_ref(), &biostuner_core::wmi::AsusWmi, &bios, &changes, &paths::snapshots_dir()?)?;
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
            println!("{}", snapshot::take(&cat, &st, &paths::snapshots_dir()?, "taken by hand")?);
        }
        "snapshots" => {
            for m in snapshot::list(&paths::snapshots_dir()?) {
                println!("{}  BIOS {}  {} stores  {}", m.name, m.bios, m.stores.len(), m.reason);
            }
        }
        "diff" => {
            let name = rest.first().context("which snapshot?")?;
            let nv = nvram(&nv_dir)?;
            let now = State::read(&cat, nv.as_ref());
            let dir = paths::snapshots_dir()?;
            if let Some((old, c)) = carry::from_snapshot(&cat, &dir, name, &now, &system0.board, cat_dir.as_deref())? {
                println!("snapshot {name} of BIOS {}: the settings it carries over to {}", old.bios, cat.bios);
                for x in &c.carried {
                    println!("{:<26} {:<48} {} (now {})", x.id, x.prompt, x.value, cat.item(&x.id).and_then(|i| now.value(i)).map(|v| cmo::label(cat.item(&x.id).unwrap(), v)).unwrap_or_else(|| "-".into()));
                }
                for l in &c.left {
                    println!("not carried: {} ({}): {}", l.prompt, l.value, l.why);
                }
                return Ok(());
            }
            let then = snapshot::load(&cat, &dir, name)?;
            for it in &cat.items {
                let (a, b) = (now.value(it), then.value(it));
                if a != b {
                    println!("{:<26} {:<48} {:?} -> now {:?}", it.id, it.prompt, b, a);
                }
            }
        }
        "drives" => {
            for d in biostuner_core::drives::list() {
                println!("{:<3} {:<6} {:<10} {:>8.1} GB  {}", d.letter, d.fs, d.kind, d.size as f64 / 1e9, d.label);
            }
        }
        "values" => {
            let nv = nvram(&nv_dir)?;
            println!("{}", serde_json::to_string(&State::read(&cat, nv.as_ref()).values(&cat)?)?);
        }
        "cmo" => match rest.first().map(String::as_str) {
            Some("show") => {
                let raw = std::fs::read(rest.get(1).context("which .CMO?")?)?;
                let c = cmo::parse(&raw)?;
                let nv = nvram(&nv_dir)?;
                let now = State::read(&cat, nv.as_ref());
                let mut target = now.clone();
                target.stores.extend(c.state(&cat).stores);
                let diff = cmo::differences(&cat, &now, &target);
                println!("board {}; {} shown settings differ from the BIOS now", c.board, diff.len());
                for d in &diff {
                    let it = cat.item(&d.id).unwrap();
                    println!("  {:<26} {:<48} {} -> {}", d.id, it.prompt.trim(), d.from, d.to);
                }
            }
            Some("write") => {
                let out = PathBuf::from(rest.get(1).context("where to write the .CMO?")?);
                let mut from: Option<String> = None;
                let mut edits = Vec::new();
                let mut k = 2;
                while k < rest.len() {
                    if rest[k] == "--from" {
                        from = Some(rest.get(k + 1).context("--from what?")?.clone());
                        k += 2;
                        continue;
                    }
                    let (id, v) = rest[k].split_once('=').context("expected ID=VALUE")?;
                    let it = cat.item(id).with_context(|| format!("{id}: not in the catalogue"))?;
                    edits.push(if it.kind == "string" {
                        cmo::Edit { id: id.into(), value: None, text: Some(v.into()) }
                    } else {
                        cmo::Edit { id: id.into(), value: Some(v.parse().with_context(|| format!("{id}: {v} is not a number"))?), text: None }
                    });
                    k += 1;
                }
                let nv = nvram(&nv_dir)?;
                let now = State::read(&cat, nv.as_ref());
                let (seed, own) = match from.as_deref() {
                    None => (now.clone(), None),
                    Some(f) if f.starts_with("snapshot:") => {
                        // A snapshot of another BIOS version: its settings carried over to this one.
                        let (dir, name) = (paths::snapshots_dir()?, &f["snapshot:".len()..]);
                        match carry::from_snapshot(&cat, &dir, name, &now, &system0.board, cat_dir.as_deref())? {
                            Some((old, c)) => {
                                println!("snapshot {name} of BIOS {}: {} settings carried over to {}", old.bios, c.carried.len(), cat.bios);
                                for l in &c.left {
                                    println!("  not carried: {} ({}): {}", l.prompt, l.value, l.why);
                                }
                                (c.state, None)
                            }
                            None => (snapshot::load(&cat, &dir, name)?, None),
                        }
                    }
                    Some(f) => {
                        let c = cmo::parse(&std::fs::read(f)?)?;
                        let mut s = now.clone();
                        s.stores.extend(c.state(&cat).stores);
                        (s, Some(c.text))
                    }
                };
                let s = cmo::edit(&cat, &seed, &edits)?;
                let others: Vec<PathBuf> = out.parent().map(cmo::files_in).unwrap_or_default();
                let (template, source) = cmo::choose_template(&cat, &s, own.as_deref(), &others)?;
                let bytes = cmo::render(&cat, &template, &s)?;
                std::fs::write(&out, &bytes)?;
                println!("{}: {} bytes, {} edits on {}; template: {source}", out.display(), bytes.len(), edits.len(), from.as_deref().unwrap_or("the BIOS now"));
                let idx = cat.index();
                let ids: Vec<&str> = edits.iter().map(|e| e.id.as_str()).collect();
                let v = advice::Values { number: &|id| idx.get(id).and_then(|i| s.value(i)), text: &|id| idx.get(id).and_then(|i| s.text(i)) };
                for w in advice::warnings(&cat, &ids, &v) {
                    println!("  check: {w}");
                }
                for d in cmo::differences(&cat, &seed, &s) {
                    let it = cat.item(&d.id).unwrap();
                    println!("  {:<48} {} -> {}", it.prompt.trim(), d.from, d.to);
                }
            }
            Some("template") => {
                let (src, out) = (rest.get(1).context("which .CMO?")?, rest.get(2).context("where to write the template?")?);
                let t = cmo::make_template(&std::fs::read(src)?)?;
                std::fs::write(out, &t)?;
                println!("{out}: {} bytes, every settings block zeroed", t.len());
            }
            _ => bail!("cmo show FILE | cmo write OUT.CMO [--from FILE.CMO|snapshot:NAME] [ID=VALUE]... | cmo template IN.CMO OUT.cmo"),
        },
        "catalogue" => {
            // A catalogue given as a file or a built-in version.
            let get = |a: &str| -> Result<Catalog> {
                if Path::new(a).is_file() {
                    Catalog::parse(&std::fs::read_to_string(a)?)
                } else {
                    Catalog::builtin_for(a).with_context(|| format!("{a}: no such file and no built-in catalogue"))
                }
            };
            match rest.first().map(String::as_str) {
                Some("list") => {
                    println!("in use: BIOS {} ({})", cat.bios, loaded.source);
                    for a in Catalog::available(cat_dir.as_deref()) {
                        println!("  BIOS {:<6} {:<32} {:>5} settings  template: {:<3}  {}", a.bios, a.board, a.items, if a.template { "yes" } else { "no" }, a.source);
                    }
                }
                Some("export") => {
                    let c = get(rest.get(1).context("which version?")?)?;
                    let out = rest.get(2).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(catalog::file_name(&c)));
                    std::fs::write(&out, c.to_file()?)?;
                    println!("{}: BIOS {}, {} settings, template: {}", out.display(), c.bios, c.items.len(), if c.profile_template.is_some() { "yes" } else { "no" });
                }
                Some("from-capsule") => {
                    let (capf, ver) = (rest.get(1).context("which .CAP?")?, rest.get(2).context("which BIOS version?")?);
                    let board = if system.board.is_empty() { cat.board.clone() } else { system.board.clone() };
                    let made = biostuner_core::make_catalog::from_capsule(&std::fs::read(capf).with_context(|| format!("read {capf}"))?, ver, &board)?;
                    let dir = rest.get(3).map(PathBuf::from).unwrap_or_else(|| Path::new("catalog").join(ver));
                    std::fs::create_dir_all(&dir)?;
                    std::fs::write(dir.join("catalog.json"), serde_json::to_string(&made.catalog)?)?;
                    std::fs::write(dir.join("struct-fields.tsv"), biostuner_core::make_catalog::fields_tsv(&made.fields))?;
                    println!(
                        "{}: BIOS {ver} of {board}, {} settings in {} pages, {} store fields, {} defaults from StdDefaults",
                        dir.display(),
                        made.catalog.items.len(),
                        made.catalog.forms.len(),
                        made.fields.len(),
                        made.std_defaults
                    );
                }
                Some("make") => {
                    let (json, tmpl) = (rest.get(1).context("which catalog.json?")?, rest.get(2).context("which .CMO or template?")?);
                    let mut c = Catalog::parse(&std::fs::read_to_string(json)?)?;
                    let raw = std::fs::read(tmpl)?;
                    let t = cmo::make_template(&raw)?;
                    if !cmo::template_fits_catalogue(&c, &t) {
                        bail!("{tmpl}: its blocks do not have the sizes of the catalogue's stores (another BIOS layout)");
                    }
                    c.set_template(&t);
                    let out = rest.get(3).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(catalog::file_name(&c)));
                    std::fs::write(&out, c.to_file()?)?;
                    println!("{}: BIOS {}, {} settings, template from {tmpl}", out.display(), c.bios, c.items.len());
                }
                Some("import") => {
                    let file = rest.get(1).context("which catalogue file?")?;
                    let (c, to) = Catalog::import(Path::new(file), &paths::sub("catalogues")?, &system.board)?;
                    println!("{}: BIOS {}, {} settings{}", to.display(), c.bios, c.items.len(), if c.bios == system.bios { " (used from now on)" } else { "" });
                }
                Some("compare") => {
                    let (a, b) = (get(rest.get(1).context("compare A B")?)?, get(rest.get(2).context("compare A B")?)?);
                    let d = catalog::compare(&a, &b);
                    println!("BIOS {} -> {}: {} differences in the profile's settings", a.bios, b.bios, d.len());
                    for l in d {
                        println!("  {l}");
                    }
                }
                _ => bail!("catalogue list | export VERSION|FILE [OUT] | from-capsule FILE.CAP VERSION [DIR] | make CATALOG.json PROFILE.CMO [OUT] | import FILE | compare A B"),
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
                Some("put") => {
                    let v = rest.get(1).context("which version?")?;
                    let drive = rest.get(2).context("which drive (e.g. F:)?")?;
                    let rel = firmware::releases(&board)?.into_iter().find(|r| &r.version == v).context("no such version")?;
                    let dir = paths::sub("firmware")?;
                    let c = firmware::download(&rel, &board, &dir, &|_, _| {})?;
                    let dst = firmware::put_on_drive(&c, &dir, &drives::root(drive))?;
                    println!("{} ({} bytes): flash it with ASUS EZ Flash 3 in the BIOS (Tool menu)", dst.display(), c.size);
                }
                Some("status") => {
                    let nv = nvram(&nv_dir)?;
                    println!("last capsule: {:?}", firmware::last_result(nv.as_ref())?);
                    println!("BitLocker on the system drive: {}", match biostuner_core::sys::bitlocker_on() { Some(true) => "on", Some(false) => "off or suspended", None => "unknown" });
                }
                _ => bail!("firmware list | check VERSION | put VERSION DRIVE | status"),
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
