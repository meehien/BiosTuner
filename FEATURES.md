# BiosTuner features

## 0.8.3 (#19)
- Title bar: "Load" (the source of the values; the current one in its tip) and "Save"; the side columns are never
  narrower than their buttons, and the search keeps 12 px from both (it touched the Load button).

## 0.8.2 (#17)
- Card close button in the title row (its own slot at the right edge, after Open, shown on hover); the Curve
  Optimizer footer in full when the card is two cells wide; while a card is moved one outline covers every cell it
  would take (two for the Curve Optimizer) and every cell it left is hatched.

## 0.8.1 (#16)
- Overview cards about 25 % smaller in both directions (237x189 px against 320x247 px with the changes panel
  hidden): columns from 230 px, tighter spacing in the card variables. The Curve Optimizer card takes two cells with
  the CCD rows side by side, so it no longer sets the row height. The CPU card's "Performance limit" is "Limit" (the
  tip keeps the full text), so its values fit at this width.

## 0.8.0 (#15)
- Every overview card is drawn by one component (Card.svelte) from data, with one set of size variables (size B:
  title 11 px, big value 20 px, rows 12 px, footer 32 px); details form one group in the middle between the big value
  and the footer; footers start at the title icon.
- Cards sit in cells the user chooses (ui/src/layout.js: one layout per column count, empty cells kept, a card dropped
  on a card swaps with it, a new row below the last); the grip and the title move a card, which follows the pointer
  where it was grabbed; slots and the target show while dragging. build/layout-test.mjs checks the rules.
- Profile rows are one element each (subgrid): every second row was right-aligned before, from styles meant for
  label/value pairs.
- Curve Optimizer card in one column: two rows of eight thin bars (one per CCD), orange above zero, blue below.

## 0.7.0 (#13, #14)
- Settings catalogues (#13): make-catalog.py kept the scope of an expression opcode (scope bit, e.g. EqIdVal 12 86)
  off its stack, so that opcode's End closed the condition and the next End the question; options after a nested
  condition were lost (Ai Overclock Tuner had Auto and Manual only, now its 11 options with EXPO I) and conditions
  ended early. 1805 and 1817 regenerated: 26 option lists, 1347 item and 72 page conditions corrected; option lists
  match an independent dump except where several questions share one field.
- Overview cards (#14): label above the big value, details under it, one footer line per card with what to act on
  (BIOS newer on ASUS, CPU peak since start with Reset, PBO max boost from the rated clock and the override,
  Curve Optimizer source and spread, memory profile, snapshot differences, the profile the BIOS holds); icon in the
  title, body and footer under the title text; columns: as many as fit at 300 px; values never cut. Curve Optimizer
  bars thin, blue below zero and amber above. Every hint, tip, banner and dialog in the firmware's terse style.

## 0.6.2 (#12)
- Overview cards on a regular grid: one row height for every card (the tallest natural height among the cards with a
  fixed number of lines), titles at the same place in each card, key/value lines and the Curve Optimizer bars spread
  over the height, Profiles and pinned pages show the lines that fit and "+N more". Cards take the first free slot in
  reading order (grid dense packing). Recomputed when the cards, the grid's width or the fonts change.

## 0.6.1 (#11)
- Overview cards move with the pointer (press on the title, drag, release); Tauri's file-drop handler, which swallowed
  the page's drag events on Windows, is off. One close button style for the cards and the how-it-works strip, in the
  top-right corner, shown on hover.
- The tree highlights only the open page; the menus above it show stronger text.
- Fewer statements: no CPU readings row and no data-folder line in Settings, a short empty changes panel, and no help
  text that only repeats the setting's name.

## 0.6.0 (#10)
- Overview: cards can be moved (drag by the title), removed and added again; any BIOS page can be pinned as a card
  (Pin to overview in its header) that lists its changed and non-default settings and opens it. Cards take only the
  height they need (masonry grid). A four-step "how it works" strip, closable, back in Settings.
- AMD Overclocking sits with the other BIOS menus; each top menu has a line on what it is for.
- A copy button on every setting's name and page title (on hover), for looking an option up.
- Profiles: "Read again" on the page and on the overview card.
- Snapshots: explained on their page; their folder can be chosen (Settings or the Snapshots page), and existing
  snapshots move with it (copied, compared, then removed).
- Settings catalogue files: a catalogue with its profile template in one JSON file (`catalogue export|make`),
  imported in Settings or with `catalogue import`; `catalogue compare` and `cmo template` for a new BIOS version;
  the procedure in docs/new-bios-version.md (it rebuilds the 1817 catalogue byte for byte). The 1817 catalogue uses
  the 1805 template (same store layout).

## 0.5.0 (#8, #9)
- Profiles instead of writes: the values come from the BIOS now, a .CMO or a snapshot (the chip in the title bar);
  every setting of the profile's stores is editable, Ai Tweaker included; "Save .CMO" writes all settings with the
  changes to the chosen drive and BiosTunerData/profiles. Templates: the starting profile's text, else the built-in
  BIOS 1805 template; EfiCompress port reproduces ASUS's files byte for byte.
- Ai Tweaker text fields with a number partner (DRAM timings) are editable when the plain mapping is proven by the
  starting values; voltages and BCLK stay as they are.
- A drive setting (Settings, kept in settings.json) for profiles and BIOS files; the BIOS update page puts the
  checked .CAP on it for EZ Flash 3 and lists and removes BIOS files there. ESP staging removed.
- CLI: `cmo show`, `cmo write OUT.CMO [--from FILE.CMO|snapshot:NAME] [ID=VALUE|ID=TEXT]...`, `drives`,
  `firmware put VERSION DRIVE`, `firmware status`.
- No claim that profiles load only under their own BIOS version (#9): the 1805 and 1817 catalogues are identical;
  what is checked is the template's block sizes against the installed BIOS's stores.

## 0.4.0 (#7)
- BIOS update through ASUS EZ Flash 3: one copy of ASUS's .CAP, under ASUS's file name, in \BiosTuner on the EFI
  system partition of the firmware's boot option; "Restart into the BIOS"; the user selects the file in Tool › ASUS EZ
  Flash 3 Utility, which checks ASUS's signature and flashes. Once Windows runs on the new version, the app and the CLI
  remove the file. No capsule on disk, no BootNext, nothing armed in NVRAM; leftovers of the capsule-on-disk staging
  (0.3.1-0.3.3) are listed and removed. Why: BIOS 1805's capsule-on-disk route opens EZ Flash without an image, and a
  self-flashing boot needs UpdateCapsule (kernel only, or a Microsoft-signed firmware package) or AMI's SMM flash
  interface (kernel driver).

## 0.3.3 (#6)
- Nothing changes size by itself: setting help and release notes stay at two lines (click "more" to read on, no
  growth on hover); each setting keeps one status line under its control for the range, the value being replaced or
  an input error; per-core errors replace the reference value in place; overview and BIOS update cards keep their
  layout with placeholders while loading; digits are equal width; the Write button has a fixed width.
- build/ui-shots.js checks it (view 19): positions and sizes of cards and rows before and after hover, changes, input
  errors, live samples and loading must match within half a pixel.

## 0.3.2 (#5)
- BIOS update: staging pins the partition with BootNext (the firmware's module reads BootNext first and deletes it),
  writes BiosTunerData/firmware/staged.json, and sets the request bit last. When the request is no longer pending
  after a restart, the app and the CLI remove BiosTuner's capsules from every EFI system partition and a BootNext still
  pointing at its option at their next start; the BIOS update page shows what was removed.

## 0.3.1 (#4)
- BIOS update: the capsule goes to the EFI system partition the firmware reads (BootNext's boot option, else the
  first BootOrder option on an ESP, as BIOS 1805's capsule-on-disk module does), no longer Windows' system ESP; the
  page shows which partition; old BiosTuner capsules on other ESPs are listed and removed when staging or cancelling.

## 0.3 (#3)
- The CPU card and the status bar read what Windows itself measures, once a second (no HWiNFO, no driver): package
  and per-core power from the CPU's RAPL counters (Energy Meter), per-core clocks, load, Windows' performance limit.
  No temperature and no SMU limits: Windows gives neither without a driver. CLI: `live`.
- zip 9.0.5 for ASUS's BIOS ZIP (#2: the advisories against zip 2.6.1, among them a parser differential that can
  overwrite files on extraction).

## 0.2 (#1)
- Write sits in the title bar with the number of changes; the changes panel on the right can be hidden (remembered).
- BIOS update: ASUS's versions for the board, download with progress, checks (ASUS's SHA-256 of the ZIP, AMI signed
  capsule header and sizes, board name in the capsule), install at the next restart through capsule on disk; a
  snapshot and a "Before BIOS <version>" profile first; BitLocker suspended for that one restart when it is on;
  cancel before the restart; the firmware's result afterwards. CLI: `firmware list|check|status`.
- ASUS profiles (.CMO): opened from Windows; the settings Windows can write become changes or a BiosTuner profile,
  Ai Tweaker's Curve Optimizer is translated into AMD Overclocking, the differences in locked menus are listed.
  CLI: `cmo FILE`.
- Settings catalogue per BIOS version (1805, 1817), made from ASUS's capsule by tools/make-catalog-from-capsule.sh.
- Only settings the BIOS stores: ryzen-smu-cli removed (its values last until the next restart). The overview shows
  the Curve Optimizer stored in the BIOS and which menu applies; the per-core grid shows Ai Tweaker's stored values
  and copies them into AMD Overclocking.

## 0.1
- Every BIOS 1805 menu page with its options, ranges, defaults and show/hide rules; AMD Overclocking written
  directly, Setup options through ASUS WMI, each read back after a snapshot of every store; Ai Tweaker, CBS, PBS
  shown read-only.
- Per-core Curve Optimizer grid, search, snapshots, profiles, HWiNFO readings, portable data folder.
