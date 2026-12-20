# BiosTuner

BiosTuner reads every BIOS setting of an ASUS ROG STRIX X870-I GAMING WIFI from Windows, lets you change them and
saves the result as an ASUS user profile (.CMO), which the BIOS loads in Tool › ASUS User Profile › Load from USB. It
also downloads BIOS updates from ASUS, checks them and puts them on the same USB drive for ASUS EZ Flash 3. It is a
portable Windows app (Rust, Tauri, Svelte) with a command line next to it.

![Overview](docs/overview.png)

The app writes nothing to the firmware itself: a change reaches the BIOS only when the BIOS loads the profile through
its own loader, which keeps Secure Boot, the BIOS's checks and its recovery in place. Reading the settings needs
administrator rights (the firmware variables are only readable with the firmware privilege of an elevated process).

BiosTuner knows the settings of a board and BIOS version from a settings catalogue. This repository has the
catalogues of the X870-I's BIOS 1805 and 1817; [docs/new-bios-version.md](docs/new-bios-version.md) describes how a
catalogue is made from ASUS's capsule, so another version (or another ASUS AM5 board with the same setup modules) can
be added. BiosTuner is not affiliated with ASUS. The `set` command of the command line writes AMD Overclocking and
Setup settings straight into NVRAM and is meant for tests only.

## How it works

The starting point is the BIOS as it is now, an ASUS profile (.CMO) or a snapshot. Every setting of the profile's
eleven stores (Setup, Ai Tweaker, AMD CBS, AMD PBS, AMD Overclocking, USB, network stack, fans, monitoring, LEDs, the
setup screen) can be changed; "Save .CMO" writes all of them, with the changes, to `<drive>\NAME.CMO` and a copy in
`BiosTunerData/profiles`. The drive is chosen in Settings and kept. A .CMO is EFI-compressed text: C type definitions
and one hex dump per store. BiosTuner writes a profile on ASUS's own profile text, taken from a .CMO your BIOS saved
(Tool › ASUS User Profile › Save to USB; the starting profile, else any fitting .CMO on the drive), replaces only the
hex digits, compresses it with a port of EDK II's EfiCompress (byte-identical to ASUS's files) and reads it back. The
repository holds no .CMO file: save one profile from your BIOS once and put it on the drive. A profile is checked against
the stores of the installed BIOS before it is written (block sizes must match).

Ai Tweaker keeps some settings as text with a number next to it (DRAM timings: "30" and 30, "Auto" and 0). Such a
field is editable when this plain mapping holds in the starting values; both change together. Text fields in other
units (voltages, BCLK) are shown and kept as they are.

Each BIOS version has a settings catalogue: `catalog/<version>/catalog.json`: its UEFI variable, offset and size, options, range,
default, menu page and the BIOS's own show/hide conditions. `tools/make-catalog.py` makes it from IFRExtractor-RS
dumps of the BIOS image's setup modules; `tools/struct-fields-from-cmo.py` gives the field names. A catalogue file
(`BiosTuner-cli catalogue export|make`) holds a catalogue with its profile template; the app imports it (Settings), and
an imported catalogue for the installed BIOS is used instead of the built-in one. The steps for a new BIOS version
are in [docs/new-bios-version.md](docs/new-bios-version.md). Reading needs
administrator rights. The app writes nothing to the firmware; the CLI's `set` writes AMD Overclocking and Setup
settings straight into NVRAM for tests.

The CPU card shows Windows' performance counters (package and core power from the CPU's RAPL counters, clocks,
load).

## Portable

Everything the app keeps (settings with the chosen drive and the overview's cards, snapshots, saved profiles,
imported catalogues, downloaded BIOS files, the WebView2 profile) is in `BiosTunerData` next to the exe. Snapshots can
move to another folder (Settings).

## Building

`build/Containerfile` has Rust with the MinGW target, Node and Chromium. Inside it, from the repository root:

```
cd ui && npm install && npm run build && cd ..
BIOSTUNER_TEST_CMO=/path/to/a-profile-your-bios-saved.CMO cargo test
cargo build --release --target x86_64-pc-windows-gnu --workspace
```

`node build/layout-test.mjs` checks the overview's card placement rules; `node build/ui-shots.js OUT` takes screenshots of the UI against a mocked backend (`build/ui-mock.js`) and fails on
any error in the page. `python3 build/make-icon.py` draws the icon.

## Licence

GPL-3.0-or-later (LICENSE).
