# A new BIOS version

BiosTuner needs a settings catalogue for every BIOS version, i.e. the list of setup questions with their store, offset, size, options, range, default, menu page and the rules for when they are hidden or greyed out.

## In the app

BIOS update > Download and check gets the version from ASUS and checks it (SHA-256, the signed capsule, the board). If BiosTuner has no catalogue for that version, it makes one from the .CAP and keeps it in `BiosTunerData\catalogues`, and the list of checks says so. After the flash the app uses it like a built-in catalogue. Nothing else is needed for writing profiles, apart from a profile template (section 4).

## The catalogue in the repository

From the root of the repository, in the build container (`build/Containerfile`):

```
cargo run -q -p biostuner-cli -- catalogue from-capsule <ASUS file>.CAP <version>
```

This writes `catalog/<version>/catalog.json` and `catalog/<version>/struct-fields.tsv`. It unpacks the firmware volumes of the capsule (LZMA sections included) and takes the four setup modules, which are the ASUS setup 899407D7 (Main, Ai Tweaker, Advanced, Monitor, Boot and Tool), AMD Overclocking A2F41B2D, AMD CBS F21E82E7 and AMD PBS BBB77CB9. It reads their HII forms and strings and takes the field names of the stores from the C typedefs in the image. The defaults come from StdDefaults, the NVAR store the BIOS loads its defaults from, for every store it holds (the others keep the default of their form). Running it on the capsule of a version that is already here is a good check, as `git status catalog` has to stay empty afterwards. The core test `capsule` does the same for every built-in version if `BIOSTUNER_TEST_CAPSULES` names a folder with ASUS's .CAP files.

Up to version 0.12 this was a shell script around UEFIExtract and IFRExtractor-RS of LongSoft and three Python scripts. Before it took the defaults from StdDefaults (0.16), the Rust code gave the same catalogues for 1681, 1805 and 1817 as the scripts, plus two settings of AMD CBS the scripts lost (PROM21 Chipset Specific Features and its secondary one), as their help texts have lines that start with a hex number and a colon.

## Compare with the version before

```
cargo run -q -p biostuner-cli -- catalogue compare 1805 <the new catalog.json>
```

This lists every store of a profile whose size changed, and every setting whose place, size, kind, options, range or default changed (or that only one of the versions has). An empty list means that a profile of one version sets the same fields with the same meaning under the other one, which is the case for 1805 and 1817.

## The profile template

BiosTuner writes a .CMO on ASUS's own profile text, which is not in this repository. The text comes from a .CMO your BIOS saved (Tool > ASUS User Profile > Save to USB), for example the profile you started from or any other fitting .CMO on the drive, and a profile saved by the version before still fits if the comparison found no difference. `cmo template` turns such a file into a template (every value zeroed) in case you want one in a catalogue file of your own:

```
cargo run -q -p biostuner-cli -- cmo template <saved>.CMO <template>.cmo
cargo run -q -p biostuner-cli -- catalogue make <the new catalog.json> <template>.cmo
```

Keep that catalogue file for yourself since it holds ASUS's text. `catalogue export <version>` writes a built-in catalogue without a template, and both kinds can be imported in the app (Settings) or with `BiosTuner-cli catalogue import <file>`, in which case BiosTuner uses the imported catalogue for the installed BIOS from the next start.

## Build it in

Add the version to `BUILTIN` in the catalogue module of the core crate, then run the core tests (with `BIOSTUNER_TEST_CMO` set to a profile saved by that BIOS and `BIOSTUNER_TEST_CAPSULES` to the folder of the capsules) and the UI checks before building.
