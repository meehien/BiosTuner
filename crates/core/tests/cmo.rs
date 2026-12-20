//! .CMO profiles: decompression, the stores in it, writing them back, edits, templates and catalogue files.
//!
//! The repository holds no .CMO file (ASUS's profile text). Tests that need one read the file named by
//! BIOSTUNER_TEST_CMO: a profile saved by the BIOS 1805 of a ROG STRIX X870-I GAMING WIFI (Tool > ASUS User Profile >
//! Save to USB). Without it they print why and pass.

use biostuner_core::catalog::{self, Catalog};
use biostuner_core::cmo;

/// The profile named by BIOSTUNER_TEST_CMO, raw and parsed; None (with a note) when it is not set.
fn profile() -> Option<(Vec<u8>, cmo::Cmo)> {
    let Some(p) = std::env::var_os("BIOSTUNER_TEST_CMO") else {
        eprintln!("skipped: BIOSTUNER_TEST_CMO names no .CMO saved by the BIOS");
        return None;
    };
    let raw = std::fs::read(&p).expect("BIOSTUNER_TEST_CMO");
    let c = cmo::parse(&raw).expect("a .CMO");
    Some((raw, c))
}

/// The profile's structure: the X870-I's board name and the eleven blocks with the sizes of the catalogue's stores.
#[test]
fn decompress_and_parse() {
    let Some((_, c)) = profile() else { return };
    assert_eq!(c.board, "ROG-STRIX-X870-I-GAMING-WIFI");
    assert_eq!(c.structs.len(), 11);
    assert_eq!(c.structs["AOD_CONFIG_RPL"].len(), 800);
    assert_eq!(c.structs["SETUP_DATA"].len(), 344);
}

/// Writing a profile's own stores on its own text gives ASUS's file back byte for byte.
#[test]
fn render_reproduces_asus_file() {
    let Some((raw, c)) = profile() else { return };
    let cat = Catalog::builtin();
    assert_eq!(cmo::render(&cat, &c.text, &c.state(&cat)).unwrap(), raw);
}

/// Compressing a decompressed ASUS .CMO gives ASUS's file back byte for byte (EFI compression, edk2 algorithm).
#[test]
fn efi_compress_reproduces_asus_file() {
    let Some((raw, _)) = profile() else { return };
    let text = biostuner_core::efi_decompress::decompress(&raw).unwrap();
    let again = biostuner_core::efi_compress::compress(&text);
    assert_eq!(again.len(), raw.len(), "compressed size");
    let first = again.iter().zip(&raw).position(|(a, b)| a != b);
    assert!(first.is_none(), "first difference at byte {first:?}");
    assert_eq!(biostuner_core::efi_decompress::decompress(&again).unwrap(), text);
}

/// A template made from a profile holds no settings, fits the catalogue, and a profile written on it reads back
/// with the same stores.
#[test]
fn template_from_a_bios_profile() {
    let Some((raw, c)) = profile() else { return };
    let cat = Catalog::builtin();
    let t = cmo::make_template(&raw).unwrap();
    let empty = cmo::parse(&t).unwrap();
    assert!(empty.structs.values().all(|b| b.iter().all(|x| *x == 0)), "the template keeps settings");
    assert!(cmo::template_fits_catalogue(&cat, &t));
    let state = c.state(&cat);
    assert!(cmo::template_fits(&cat, &empty.text, &state));
    let back = cmo::parse(&cmo::render(&cat, &empty.text, &state).unwrap()).unwrap();
    assert_eq!(back.structs, c.structs);
}

/// The built-in catalogues carry no template, and 1805 and 1817 describe the same profile fields.
#[test]
fn builtin_catalogues() {
    let (a, b) = (Catalog::builtin_for("1805").unwrap(), Catalog::builtin_for("1817").unwrap());
    assert!(a.profile_template.is_none() && b.profile_template.is_none());
    assert!(catalog::compare(&a, &b).is_empty());
}

/// A catalogue file carries the catalogue (and a template when one is set); importing checks the board and keeps it
/// under its name; the imported file then wins over the built-in catalogue.
#[test]
fn catalogue_file_export_and_import() {
    let mut cat = Catalog::builtin();
    if let Some((raw, _)) = profile() {
        cat.set_template(&cmo::make_template(&raw).unwrap());
    }
    let dir = std::env::temp_dir().join(format!("biostuner-cat-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("export.json");
    std::fs::write(&file, cat.to_file().unwrap()).unwrap();
    assert!(Catalog::import(&file, &dir.join("catalogues"), "ASUS PRIME B650").is_err());
    let (c, to) = Catalog::import(&file, &dir.join("catalogues"), "ROG STRIX X870-I GAMING WIFI").unwrap();
    assert_eq!(to.file_name().unwrap(), "rog-strix-x870-i-gaming-wifi-bios-1805-settings-catalogue.json");
    assert_eq!(c.template(), cat.template());
    let l = Catalog::load_for("1805", "ROG-STRIX-X870-I-GAMING-WIFI", Some(&dir.join("catalogues")));
    assert_eq!(l.source, to.display().to_string());
    assert!(!l.json.contains("profile_template"));
    assert_eq!(Catalog::load_for("1805", "ROG STRIX X870-I GAMING WIFI", None).source, "built in");
    assert_eq!(Catalog::available(Some(&dir.join("catalogues"))).len(), catalog::BUILTIN.len() + 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Edits: a number (Ai Tweaker core 13 magnitude), a text field with its number partner (Ai Tweaker Tcl, when the
/// profile has a set value there), and the refusals (a value the setting does not take, a setting outside the
/// profile, a text field without a partner).
#[test]
fn edits() {
    let Some((_, c)) = profile() else { return };
    let cat = Catalog::builtin();
    let seed = c.state(&cat);
    let e = |id: &str, v: Option<u64>, t: Option<&str>| cmo::Edit { id: id.into(), value: v, text: t.map(Into::into) };
    let core13 = cat.item("setup/0xE2").unwrap();
    let to = if seed.value(core13) == Some(5) { 6 } else { 5 };
    let s = cmo::edit(&cat, &seed, &[e("setup/0xE2", Some(to), None)]).unwrap();
    assert_eq!(s.value(core13), Some(to));
    let diff: Vec<usize> = (0..seed.stores["VARSTORE_OCMR_SETTINGS_NAME"].data.len())
        .filter(|k| seed.stores["VARSTORE_OCMR_SETTINGS_NAME"].data[*k] != s.stores["VARSTORE_OCMR_SETTINGS_NAME"].data[*k])
        .collect();
    assert_eq!(diff, vec![core13.offset.unwrap() as usize]);
    let back = cmo::parse(&cmo::render(&cat, &c.text, &s).unwrap()).unwrap().state(&cat);
    assert_eq!(back.value(core13), Some(to));
    // Tcl: a set value proves the plain mapping (text "30" = number 30); then to another value and to Auto (0).
    let (tcl_text, tcl_num) = (cat.item("setup/0x300E").unwrap(), cat.item("setup/0x1B6").unwrap());
    if let Some(n) = seed.text(tcl_text).and_then(|t| t.trim().parse::<u64>().ok()) {
        assert_eq!(seed.value(tcl_num), Some(n));
        let m = n + 2;
        let s = cmo::edit(&cat, &seed, &[e("setup/0x300E", None, Some(&m.to_string()))]).unwrap();
        assert_eq!((s.text(tcl_text), s.value(tcl_num)), (Some(m.to_string()), Some(m)));
        let s = cmo::edit(&cat, &seed, &[e("setup/0x300E", None, Some("auto"))]).unwrap();
        assert_eq!((s.text(tcl_text).as_deref(), s.value(tcl_num)), (Some("Auto"), Some(0)));
        let d = cmo::differences(&cat, &seed, &cmo::edit(&cat, &seed, &[e("setup/0x300E", None, Some(&m.to_string()))]).unwrap());
        assert!(d.iter().any(|d| d.id == "setup/0x300E" && d.from == n.to_string() && d.to == m.to_string()), "{d:?}");
        assert!(format!("{:#}", cmo::edit(&cat, &seed, &[e("setup/0x300E", None, Some("x"))]).err().unwrap()).contains("neither Auto"));
    } else {
        eprintln!("Tcl is Auto in this profile: the text-field checks need a set value");
    }
    // Refusals.
    let err = |r: anyhow::Result<biostuner_core::state::State>| format!("{:#}", r.err().expect("refused"));
    assert!(err(cmo::edit(&cat, &seed, &[e("setup/0xE2", Some(1000), None)])).contains("not a value"));
    assert!(err(cmo::edit(&cat, &seed, &[e("setup/0x9", Some(1), None)])).contains("not part of a profile"));
    assert!(err(cmo::edit(&cat, &seed, &[e("setup/0x2F7B", None, Some("1.35"))])).contains("BIOS screen only"));
}
