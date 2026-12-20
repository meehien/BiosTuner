# A new BIOS version

BiosTuner needs a settings catalogue for every BIOS version, i.e. the list of setup questions with their store, offset, size, options, range, default, menu page and the rules for when they are hidden or greyed out. These are the steps I used for BIOS 1805 and 1817 (on the capsule of 1817 they rebuilt the catalogue in this repository byte for byte). All commands run in the build container (`build/Containerfile`) from the root of the repository.

## 1. The capsule

BIOS update > Download and check in the app saves the .CAP in the firmware folder of `BiosTunerData`, and `BiosTuner-cli firmware check <version>` does the same from the command line.

## 2. The tools

```
sh tools/get-firmware-tools.sh
```

installs UEFIExtract (UEFITool A68) and IFRExtractor-RS 1.6.0 from the GitHub releases of LongSoft into /opt.

## 3. The catalogue

```
sh tools/make-catalog-from-capsule.sh <version>.cap <version>
```

The script unpacks the capsule and takes the four setup modules, which are the ASUS setup 899407D7 (Main, Ai Tweaker, Advanced, Monitor, Boot and Tool), AMD Overclocking A2F41B2D, AMD CBS F21E82E7 and AMD PBS BBB77CB9. It dumps their forms with IFRExtractor-RS, reads the field names of the stores from the firmware and writes the catalogue into the catalog folder of that version. Running it on the capsule of a version that is already here is a good check of the tools, as `git status catalog` has to stay empty afterwards.

## 4. Compare with the version before

```
cargo run -q -p biostuner-cli -- catalogue compare 1805 <the new catalog.json>
```

This lists every store of a profile whose size changed, and every setting whose place, size, kind, options, range or default changed (or that only one of the versions has). An empty list means that a profile of one version sets the same fields with the same meaning under the other one, which is the case for 1805 and 1817.

## 5. The profile template

BiosTuner writes a .CMO on ASUS's own profile text, which is not in this repository. The text comes from a .CMO your BIOS saved (Tool > ASUS User Profile > Save to USB), for example the profile you started from or any other fitting .CMO on the drive, and a profile saved by the version before still fits if step 4 found no difference. `cmo template` turns such a file into a template (every value zeroed) in case you want one in a catalogue file of your own:

```
cargo run -q -p biostuner-cli -- cmo template <saved>.CMO <template>.cmo
cargo run -q -p biostuner-cli -- catalogue make <the new catalog.json> <template>.cmo
```

Keep that catalogue file for yourself since it holds ASUS's text. `catalogue export <version>` writes a built-in catalogue without a template, and both kinds can be imported in the app (Settings) or with `BiosTuner-cli catalogue import <file>`, in which case BiosTuner uses the imported catalogue for the installed BIOS from the next start.

## 6. Build it in

Add the version to `BUILTIN` in the catalogue module of the core crate, then run the core tests (with `BIOSTUNER_TEST_CMO` set to a profile saved by that BIOS) and the UI checks before building.
