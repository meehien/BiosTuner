# A new BIOS version: the settings catalogue and the profile template

BiosTuner needs two things per BIOS version. The settings catalogue lists every setup question with its store,
offset, size, options, range, default, page and show/hide rules. The profile template is the text of a .CMO saved by
that version with every settings block zeroed. Both go into one catalogue file, which the app imports (Settings ›
Settings catalogue › Import…) or which is built into the next release. These are the steps used for BIOS 1805 and
1817; run on 1817's capsule on 2026-12-20, they rebuilt the committed catalog/1817 byte for byte.

All commands run in the build container (build/Containerfile; the repository at /src).

## 1. ASUS's capsule

In BiosTuner: BIOS update › Download and check. The .CAP lands in BiosTunerData\firmware\<version>\<version>.cap.
`BiosTuner-cli firmware check <version>` does the same. Copy it where the container can read it.

## 2. The tools

```
sh tools/get-firmware-tools.sh
```

It installs /opt/uefiextract (LongSoft UEFITool A68, UEFIExtract) and /opt/ifrextractor (LongSoft IFRExtractor-RS
1.6.0) from their GitHub releases.

## 3. The catalogue

```
sh tools/make-catalog-from-capsule.sh <version>.cap <version>
```

It unpacks the capsule and takes the four setup modules: ASUS setup 899407D7 (Main, Ai Tweaker, Advanced, Monitor,
Boot, Tool), AMD Overclocking A2F41B2D, AMD CBS F21E82E7 and AMD PBS BBB77CB9. It dumps their forms with ifrextractor,
reads the stores' field names from the firmware (tools/struct-fields-from-firmware.py) and writes
catalog/<version>/catalog.json and struct-fields.tsv (tools/make-catalog.py). Run on an older capsule, it must
rebuild the committed catalogue of that version byte for byte (`git status catalog/` stays empty); that checks the
tools.

## 4. Compare with the version before

```
cargo run -q -p biostuner-cli -- catalogue compare 1805 catalog/<version>/catalog.json
```

For the eleven stores a profile holds, it lists every store whose size changed and every setting whose place, size,
kind, options, range or default changed, or that one version lacks. An empty list means a profile of one version sets
the same fields, with the same meaning, under the other. 1805 -> 1817 gives 0 differences.

## 5. The profile template

BiosTuner writes a .CMO on ASUS's own profile text, which this repository does not hold. It takes that text from a
.CMO the owner's BIOS saved (Tool › ASUS User Profile › Save to USB): the profile a change starts from, else any
fitting .CMO on the chosen drive or in BiosTunerData\profiles. A template must have the block sizes of the stores in
the catalogue; with 0 differences in step 4, a profile saved by the version before still fits.

```
cargo run -q -p biostuner-cli -- cmo template <saved>.CMO <template>.cmo
```

makes a template (every settings block zeroed, compressed the way ASUS does it and read back) for a private catalogue
file (step 6).

## 6. The catalogue file

```
cargo run -q -p biostuner-cli -- catalogue make catalog/<version>/catalog.json <a .CMO or template of this layout>
```

It checks that the template's blocks have the sizes of the catalogue's stores and writes
rog-strix-x870-i-gaming-wifi-bios-<version>-settings-catalogue.json, a private file because it holds ASUS's profile
text. `catalogue export <version>` writes a built-in catalogue (without a template). Import it in the app or with `BiosTuner-cli catalogue import <file>`. From the next start
an imported catalogue for the installed BIOS is used instead of the built-in one.

## 7. Build it in

Add the version to `BUILTIN` in crates/core/src/catalog.rs, run the core tests (BIOSTUNER_TEST_CMO naming a profile
saved by that BIOS) and `node build/ui-shots.js`, build and release.
