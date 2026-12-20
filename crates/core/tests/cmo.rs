//! .CMO profiles: decompression, the stores in it, and the changes it gives against this PC's settings.

use std::path::Path;

use biostuner_core::catalog::Catalog;
use biostuner_core::cmo;

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

#[test]
fn decompress_and_parse() {
    let raw = std::fs::read(fixtures().join("oc200co.CMO")).unwrap();
    let text = biostuner_core::efi_decompress::decompress(&raw).unwrap();
    // Same as uefi_firmware's EfiDecompress (Python): 163171 bytes, SHA-256 7429b73b...
    assert_eq!(text.len(), 163_171);
    use sha2::Digest;
    let sha: String = sha2::Sha256::digest(&text).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(sha, "7429b73b374bd9e62672387732a6014c6d53f8f54465219d35efc30fb7434b38");
    let c = cmo::parse(&raw).unwrap();
    assert_eq!(c.board, "ROG-STRIX-X870-I-GAMING-WIFI");
    assert_eq!(c.structs.len(), 11);
    assert_eq!(c.structs["AOD_CONFIG_RPL"].len(), 800);
    assert_eq!(c.structs["SETUP_DATA"].len(), 344);
}

fn oc200co() -> (Vec<u8>, cmo::Cmo) {
    let raw = std::fs::read(fixtures().join("oc200co.CMO")).unwrap();
    let c = cmo::parse(&raw).unwrap();
    (raw, c)
}

/// Writing oc200co's own stores on oc200co's own text gives ASUS's file back byte for byte.
#[test]
fn render_reproduces_asus_file() {
    let cat = Catalog::builtin();
    let (raw, c) = oc200co();
    let out = cmo::render(&cat, &c.text, &c.state(&cat)).unwrap();
    assert_eq!(out, raw);
}

/// The built-in 1805 template holds no settings; written on it, oc200co's stores read back unchanged.
#[test]
fn render_on_builtin_template() {
    let cat = Catalog::builtin();
    let (_, c) = oc200co();
    let t = cmo::builtin_template("1805").expect("1805 template");
    let empty = cmo::parse(biostuner_core::catalog::profile_template("1805").unwrap()).unwrap();
    assert!(empty.structs.values().all(|b| b.iter().all(|x| *x == 0)), "the template keeps settings");
    let state = c.state(&cat);
    assert!(cmo::template_fits(&cat, &t, &state));
    let back = cmo::parse(&cmo::render(&cat, &t, &state).unwrap()).unwrap();
    assert_eq!(back.structs, c.structs);
    assert!(cmo::builtin_template("1817").is_none());
}

/// Edits: a number (Ai Tweaker core 13 magnitude), a text field with its number partner (Ai Tweaker Tcl), and the
/// refusals (a value the setting does not take, a setting outside the profile, a text field without a partner).
#[test]
fn edits() {
    let cat = Catalog::builtin();
    let (_, c) = oc200co();
    let seed = c.state(&cat);
    let e = |id: &str, v: Option<u64>, t: Option<&str>| cmo::Edit { id: id.into(), value: v, text: t.map(Into::into) };
    let core13 = cat.item("setup/0xE2").unwrap();
    assert_eq!(seed.value(core13), Some(0));
    let s = cmo::edit(&cat, &seed, &[e("setup/0xE2", Some(5), None)]).unwrap();
    assert_eq!(s.value(core13), Some(5));
    let diff: Vec<usize> = (0..seed.stores["VARSTORE_OCMR_SETTINGS_NAME"].data.len())
        .filter(|k| seed.stores["VARSTORE_OCMR_SETTINGS_NAME"].data[*k] != s.stores["VARSTORE_OCMR_SETTINGS_NAME"].data[*k])
        .collect();
    assert_eq!(diff, vec![core13.offset.unwrap() as usize]);
    let back = cmo::parse(&cmo::render(&cat, &c.text, &s).unwrap()).unwrap().state(&cat);
    assert_eq!(back.value(core13), Some(5));
    // Tcl: text "30" and number 30 in oc200co; to 32, then Auto (0).
    let (tcl_text, tcl_num) = (cat.item("setup/0x300E").unwrap(), cat.item("setup/0x1B6").unwrap());
    assert_eq!((seed.text(tcl_text).as_deref(), seed.value(tcl_num)), (Some("30"), Some(30)));
    let s = cmo::edit(&cat, &seed, &[e("setup/0x300E", None, Some("32"))]).unwrap();
    assert_eq!((s.text(tcl_text).as_deref(), s.value(tcl_num)), (Some("32"), Some(32)));
    let s = cmo::edit(&cat, &seed, &[e("setup/0x300E", None, Some("auto"))]).unwrap();
    assert_eq!((s.text(tcl_text).as_deref(), s.value(tcl_num)), (Some("Auto"), Some(0)));
    // Refusals.
    let err = |r: anyhow::Result<biostuner_core::state::State>| format!("{:#}", r.err().expect("refused"));
    assert!(err(cmo::edit(&cat, &seed, &[e("setup/0xE2", Some(1000), None)])).contains("not a value"));
    assert!(err(cmo::edit(&cat, &seed, &[e("setup/0x9", Some(1), None)])).contains("not part of a profile"));
    assert!(err(cmo::edit(&cat, &seed, &[e("setup/0x2F7B", None, Some("1.35"))])).contains("BIOS screen only"));
    assert!(err(cmo::edit(&cat, &seed, &[e("setup/0x300E", None, Some("x"))])).contains("neither Auto"));
}

/// Compressing a decompressed ASUS .CMO gives ASUS's file back byte for byte (EFI compression, edk2 algorithm).
#[test]
fn efi_compress_reproduces_asus_file() {
    let raw = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/oc200co.CMO")).unwrap();
    let text = biostuner_core::efi_decompress::decompress(&raw).unwrap();
    let again = biostuner_core::efi_compress::compress(&text);
    assert_eq!(again.len(), raw.len(), "compressed size");
    let first = again.iter().zip(&raw).position(|(a, b)| a != b);
    assert!(first.is_none(), "first difference at byte {first:?}");
    assert_eq!(biostuner_core::efi_decompress::decompress(&again).unwrap(), text);
}

#[test]
fn differences_include_text_fields() {
    let cat = Catalog::builtin();
    let (_, c) = oc200co();
    let seed = c.state(&cat);
    let e = |id: &str, t: &str| cmo::Edit { id: id.into(), value: None, text: Some(t.into()) };
    let s = cmo::edit(&cat, &seed, &[e("setup/0x300E", "32")]).unwrap();
    let d = cmo::differences(&cat, &seed, &s);
    assert!(d.iter().any(|d| d.id == "setup/0x300E" && d.from == "30" && d.to == "32"), "{d:?}");
}
