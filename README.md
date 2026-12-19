# BiosTuner

BiosTuner changes the BIOS settings of an ASUS ROG STRIX X870-I GAMING WIFI (BIOS 1805) from Windows, so that they
take effect at the next restart without going into the BIOS setup. It is a portable Windows app (Rust, Tauri,
Svelte) with a command line next to it.

## What Windows can change on this board

The firmware locks most of its settings stores while Windows runs. Two stay open:

- AMD Overclocking (`AodSetupRpl`): written directly with `SetFirmwareEnvironmentVariableEx`. It holds PBO, the Curve
  Optimizer (all cores, per core, per CCD), memory frequency and timings, FCLK and the memory voltages. When one of
  its settings is active it overrides the matching Ai Tweaker and AMD CBS setting.
- The Setup store (boot, CSM, TPM, PCIe, onboard devices and the like): written through ASUS's WMI interface
  (`root\wmi ASUSManagement`, `SetOptionData`), which changes it inside SMM by field name.

Ai Tweaker, AMD CBS, AMD PBS and the rest are shown read-only.

## How it works

`catalog/1805/catalog.json` describes every setting of the BIOS: its UEFI variable, offset and size, options, range,
default, menu page and the BIOS's own show/hide conditions. `tools/make-catalog.py` makes it from IFRExtractor-RS
dumps of the BIOS image's setup modules; `tools/struct-fields-from-cmo.py` gives the field names. The program refuses
to write when the installed BIOS is not the catalogue's version. Every write is preceded by a snapshot of all stores
(in `BiosTunerData/snapshots`) and followed by a read back.

## Portable

Everything the app keeps (settings, snapshots, profiles, the WebView2 profile) is in `BiosTunerData` next to the exe.

## Building

`build/Containerfile` has Rust with the MinGW target, Node and Chromium. Inside it, from the repository root:

```
cd ui && npm install && npm run build && cd ..
cargo test
cargo build --release --target x86_64-pc-windows-gnu --workspace
```

`node build/ui-shots.js OUT` takes screenshots of the UI against a mocked backend (`build/ui-mock.js`) and fails on
any error in the page. `python3 build/make-icon.py` draws the icon.
