//! .CMO profiles: decompression, the stores in it, and the changes it gives against this PC's settings.

use std::path::Path;

use biostuner_core::catalog::Catalog;
use biostuner_core::cmo;
use biostuner_core::nvram::FileNvram;
use biostuner_core::state::State;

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

#[test]
fn profile_matches_this_pc() {
    // This PC's settings were oc200co when the fixtures were dumped: AMD Overclocking is identical, the Setup store
    // differs only in the profile's own bookkeeping, so the plan has no change for the writable stores except the
    // Curve Optimizer values translated from Ai Tweaker.
    let cat = Catalog::builtin();
    let now = State::read(&cat, &FileNvram(fixtures()));
    let c = cmo::parse(&std::fs::read(fixtures().join("oc200co.CMO")).unwrap()).unwrap();
    let target = c.state(&cat);
    assert_eq!(target.stores["AodSetupRpl"].data, now.stores["AodSetupRpl"].data);
    let plan = cmo::plan(&cat, &now, &target);
    let untranslated: Vec<_> = plan.changes.iter().filter(|c| !plan.translated.contains(&c.id)).collect();
    assert!(untranslated.is_empty(), "{untranslated:?}");
    // Ai Tweaker holds Per Core with per-core values; translated into AMD Overclocking: mode 2 and the 16 cores.
    let mode = cat.items.iter().find(|i| i.store.as_deref() == Some("AodSetupRpl") && i.prompt == "Curve Optimizer").unwrap();
    assert!(plan.changes.iter().any(|c| c.id == mode.id && c.value == 2), "{:?}", plan.changes);
    let mag = |k: usize| plan.changes.iter().find(|c| c.id == format!("aod/percore-magnitude-{k}")).map(|c| c.value);
    let sign = |k: usize| plan.changes.iter().find(|c| c.id == format!("aod/percore-sign-{k}")).map(|c| c.value);
    // oc200co: cores 0-3 and 10 -30, core 12 -5, core 13 0 (AMD Overclocking holds sign 1, magnitude 0 now).
    assert_eq!(mag(0), Some(30));
    assert_eq!(mag(12), Some(5));
    assert_eq!(mag(13), None);
    assert_eq!(sign(0), None);
    assert!(plan.locked.is_empty() || plan.locked.len() < 50, "{}", plan.locked.len());
}
