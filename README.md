# BiosTuner

BiosTuner reads every BIOS setting of an ASUS ROG STRIX X870-I GAMING WIFI from Windows and saves an edited set as an ASUS user profile (.CMO) which the BIOS then loads like any other profile (Tool > ASUS User Profile > Load from USB). It also gets BIOS updates from ASUS, checks them and puts them on the same USB drive for EZ Flash 3. It runs as a portable app with a command line next to it.

![Overview](docs/overview.png)

I wrote it for an X870-I, however other ASUS AM5 boards that use the same setup modules should work once they have a settings catalogue (see below). BiosTuner is not affiliated with ASUS.

## What it does

- Shows every setting of the BIOS with its options, range, default and the BIOS's own rules on when a setting is hidden or greyed out (the menus look as in the setup screen, i.e. Ai Tweaker, AMD Overclocking, Advanced, AMD CBS, AMD PBS, Boot, Monitor and Tool). Empty slots and data of the firmware are left out, as they are not settings. Settings the BIOS never shows can be listed too and are violet.
- Loads the values from the BIOS as it is now, from a .CMO or from a snapshot, and saves all of them with the changes as a new .CMO on a USB drive of your choice. Before saving it names the changes that may have no effect or that differ from the same setting in another menu.
- Checks a profile it wrote once it was loaded. It keeps the settings the profile changes and compares them with the BIOS after the restart. The profiles page shows if all of them are in the BIOS, none (not loaded yet) or only some, with a list of the rest.
- Keeps snapshots of the settings, so you can compare them with the BIOS later or start a new profile from one. BiosTuner takes one before it puts a BIOS update on the drive. After the update every setting of that snapshot which was not at its default goes to the same setting of the new version, unless the new BIOS holds that value already, and the ones that cannot go over are listed with the reason. The defaults are those the BIOS loads itself (StdDefaults in the image).
- Downloads the BIOS versions ASUS has for the board, checks them (SHA-256 from ASUS, the signed capsule and the board name) and copies the .CAP to the drive for EZ Flash 3.
- Shows the CPU power, clocks and load from the performance counters of Windows (read only, no driver).

The app does not write to the firmware. A change only reaches the BIOS when you load the profile in the BIOS itself, which means Secure Boot, the checks of the BIOS and its recovery all stay as they are. Reading the settings needs administrator rights since Windows only gives the firmware variables to an elevated process.

## How it works

A .CMO is EFI compressed text: the C type definitions of eleven settings stores (Setup, Ai Tweaker, AMD CBS, AMD PBS, AMD Overclocking, USB, network, fans, monitoring, LEDs and the setup screen) followed by a hex dump of each store. BiosTuner reads the stores of the BIOS from the UEFI variables, applies the changes and writes them into the hex dumps of a profile text. The result is compressed with a port of the EfiCompress of EDK II (it gives back ASUS's files byte for byte) and read back before it is saved. A profile is only written if every block has the size of its store in the installed BIOS.

The profile text belongs to ASUS so this repository has no .CMO file. BiosTuner takes the text from a profile your own BIOS saved (Tool > ASUS User Profile > Save to USB): the profile you loaded, or else any fitting .CMO on the drive. Save one profile from the BIOS once and leave it on the drive.

Ai Tweaker keeps some settings twice, as text and as a number next to it (the DRAM timings, e.g. the text 30 with the number 30 or Auto with 0). Such a field can be changed if the starting values show this plain mapping, in which case both change together. Text fields in other units (the voltages and BCLK) are shown and kept as they are.

## Settings catalogues

BiosTuner knows the settings of a BIOS version from its catalogue (`catalog/<version>/catalog.json`): the UEFI variable of each setting, its offset and size, the options, range and default, the menu page and the conditions of the setup screen. The repository has the catalogues of BIOS 1805 and 1817. For another version the app makes the catalogue itself from ASUS's capsule, once the download passed its checks in BIOS update. It keeps the result in `BiosTunerData\catalogues` so that it is there after the flash. The catalogue comes from the four setup modules of the image, i.e. their HII forms and strings, and the field names come from the C typedefs of the settings stores which ASUS keeps in the image too. `BiosTuner-cli catalogue from-capsule` does the same from the command line, and the steps I use to add a version to the repository are in [new-bios-version](docs/new-bios-version.md) in docs. A catalogue file can also be imported in the app (Settings), in which case it is used instead of the built-in one for that version.

## Portable

Everything the app keeps is in a `BiosTunerData` folder next to the program (settings, snapshots, saved profiles, imported catalogues and downloaded BIOS files), so copying the folder moves the app with its data. The snapshots can be moved to another folder in Settings.

| File | What it is |
|---|---|
| `BiosTuner.exe` | the app |
| `BiosTuner-cli.exe` | the same functions from the command line |

The window is drawn with Slint by the program itself, so nothing else is needed on Windows 10 or 11. Up to version 0.10 the UI was Tauri and Svelte in WebView2, and tag v0.8.4 is the last version with only that UI.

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

The Windows binaries are cross-compiled on Linux with MinGW (`x86_64-pc-windows-gnu`), and the Containerfile in build has everything needed, i.e. Rust, MinGW, the fontconfig headers and fonts for the tests of the window and Python for the icon. From the root of the repository:

```
BIOSTUNER_TEST_CMO=/path/to/a-profile-your-bios-saved.CMO cargo test
cargo test -p biostuner-desktop --features mock
cargo build --release --target x86_64-pc-windows-gnu --workspace
cargo run -p biostuner-desktop --features mock --bin biostuner-shots OUT 2
```

The tests that need a profile read the file given in `BIOSTUNER_TEST_CMO` and are skipped without it. The second command runs the window on the testing backend of Slint against a stand-in backend with the values of an X870-I and a 9950X3D, which is mock.rs in the desktop crate, and the last one draws every view into OUT as PNG files at twice the size, which is how I look at a change to the UI.

The rules for the layout of the UI are in ui-rules.md in docs. A test checks them on every page and dialog.

## Licence

GPL-3.0-or-later, see LICENSE.
