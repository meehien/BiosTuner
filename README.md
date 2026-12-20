# BiosTuner

BiosTuner reads every BIOS setting of an ASUS ROG STRIX X870-I GAMING WIFI from Windows and saves an edited set as an ASUS user profile (.CMO) which the BIOS then loads like any other profile (Tool > ASUS User Profile > Load from USB). It also gets BIOS updates from ASUS, checks them and puts them on the same USB drive for EZ Flash 3. It runs as a portable app with a command line next to it.

![Overview](docs/overview.png)

I wrote it for an X870-I, however other ASUS AM5 boards that use the same setup modules should work once they have a settings catalogue (see below). BiosTuner is not affiliated with ASUS.

## What it does

- Shows every setting of the BIOS with its options, range, default and the BIOS's own rules on when a setting is hidden or greyed out (the menus look as in the setup screen, i.e. Ai Tweaker, AMD Overclocking, Advanced, AMD CBS, AMD PBS, Boot, Monitor and Tool).
- Loads the values from the BIOS as it is now, from a .CMO or from a snapshot, and saves all of them with the changes as a new .CMO on a USB drive of your choice.
- Keeps snapshots of the settings, so you can compare them with the BIOS later or start a new profile from one.
- Downloads the BIOS versions ASUS has for the board, checks them (SHA-256 from ASUS, the signed capsule and the board name) and copies the .CAP to the drive for EZ Flash 3.
- Shows the CPU power, clocks and load from the performance counters of Windows (read only, no driver).

The app does not write to the firmware. A change only reaches the BIOS when you load the profile in the BIOS itself, which means Secure Boot, the checks of the BIOS and its recovery all stay as they are. Reading the settings needs administrator rights since Windows only gives the firmware variables to an elevated process.

## How it works

A .CMO is EFI compressed text: the C type definitions of eleven settings stores (Setup, Ai Tweaker, AMD CBS, AMD PBS, AMD Overclocking, USB, network, fans, monitoring, LEDs and the setup screen) followed by a hex dump of each store. BiosTuner reads the stores of the BIOS from the UEFI variables, applies the changes and writes them into the hex dumps of a profile text. The result is compressed with a port of the EfiCompress of EDK II (it gives back ASUS's files byte for byte) and read back before it is saved. A profile is only written if every block has the size of its store in the installed BIOS.

The profile text belongs to ASUS so this repository has no .CMO file. BiosTuner takes the text from a profile your own BIOS saved (Tool > ASUS User Profile > Save to USB): the profile you loaded, or else any fitting .CMO on the drive. Save one profile from the BIOS once and leave it on the drive.

Ai Tweaker keeps some settings twice, as text and as a number next to it (the DRAM timings, e.g. the text 30 with the number 30 or Auto with 0). Such a field can be changed if the starting values show this plain mapping, in which case both change together. Text fields in other units (the voltages and BCLK) are shown and kept as they are.

## Settings catalogues

BiosTuner knows the settings of a BIOS version from its catalogue (`catalog/<version>/catalog.json`): the UEFI variable of each setting, its offset and size, the options, range and default, the menu page and the conditions of the setup screen. The repository has the catalogues of BIOS 1805 and 1817. `tools/make-catalog-from-capsule.sh` makes one from ASUS's capsule using the IFR dumps of IFRExtractor-RS, and [docs/new-bios-version.md](docs/new-bios-version.md) has the steps I use for a new version. A catalogue file can also be imported in the app (Settings), in which case it is used instead of the built-in one for that version.

## Portable

Everything the app keeps is in a `BiosTunerData` folder next to the program (settings, snapshots, saved profiles, imported catalogues, downloaded BIOS files and the WebView2 profile of the window), so copying the folder moves the app with its data. The snapshots can be moved to another folder in Settings.

| File | What it is |
|---|---|
| `BiosTuner.exe` | the app |
| `BiosTuner-Slint.exe` | the same app with a UI in Slint, which the program draws itself without WebView2 (being tried, #22) |
| `BiosTuner-cli.exe` | the same functions from the command line |
| `WebView2Loader.dll` | loads the WebView2 runtime that comes with Windows 10 and 11 (only BiosTuner.exe needs it) |

## Command line

```
BiosTuner-cli info                    BIOS, board, catalogue and which stores can be read
BiosTuner-cli list [TEXT] [--all]     settings whose name or menu has TEXT
BiosTuner-cli get ID...               a setting with its value, options and place in the menus
BiosTuner-cli values                  every setting's value as JSON
BiosTuner-cli snapshot | snapshots | diff NAME
BiosTuner-cli cmo show FILE           what a .CMO changes against the BIOS now
BiosTuner-cli cmo write OUT.CMO [--from FILE.CMO | --from snapshot:NAME] [ID=VALUE]...
BiosTuner-cli cmo template IN.CMO OUT.cmo
BiosTuner-cli catalogue list | export | make | import | compare
BiosTuner-cli firmware list | check VERSION | put VERSION DRIVE | status
BiosTuner-cli drives | live
BiosTuner-cli set ID=VALUE... [--dry-run]
```

`set` writes AMD Overclocking and Setup settings straight into NVRAM. I only use it for tests, the app itself never does this. `BiosTuner-cli` without arguments prints the full list.

## Building

The Windows binaries are cross-compiled on Linux with MinGW (`x86_64-pc-windows-gnu`). `build/Containerfile` has everything needed (Rust, MinGW, Node and Chromium, of which the Slint app needs only the first two). From the root of the repository:

```
cd ui && npm install && npm run build && cd ..
BIOSTUNER_TEST_CMO=/path/to/a-profile-your-bios-saved.CMO cargo test
cargo build --release --target x86_64-pc-windows-gnu --workspace
```

The tests that need a profile read the file given in `BIOSTUNER_TEST_CMO` and are skipped without it. `node build/layout-test.mjs` checks the placement of the overview cards and `node build/ui-shots.js OUT` checks the UI in Chromium against a mocked backend (`build/ui-mock.js`), failing on any error in the page.

The Slint app (the desktop crate) builds without Node because its whole UI is Rust and Slint. Its checks run the window on the testing backend of Slint against the same mocked backend, which is written in Rust there. The third command draws every view into a folder as PNG files, which is how I look at a change to the UI.

```
cargo build --release --target x86_64-pc-windows-gnu -p biostuner-desktop
cargo test -p biostuner-desktop --features mock
cargo run -p biostuner-desktop --features mock --bin biostuner-shots OUT
```

## Licence

GPL-3.0-or-later, see LICENSE.
