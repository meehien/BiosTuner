# BiosTuner features

What each version added, with the issue it came from.

## 0.19.0 (#35)
- The save dialog says what to check before a profile is loaded (#35), because the BIOS has no rules between two values. There is a line for a changed setting the BIOS hides because its main setting is off (e.g. PPT Limit without PBO Limits on Manual), and one if the same setting has another value in Ai Tweaker, AMD Overclocking or AMD CBS. A copy on Auto, at its default or switched off gives no line. The settings for which the BIOS runs code of its own when they are changed in the setup are named together, as a profile skips this code. `cmo write` of the CLI prints the same lines.
- The settings of Firmware Anti-rollback are locked. According to the BIOS file they can set a fuse in the CPU, which can not be undone. They are listed with the hidden settings but can not be changed in the app or the CLI, and they do not go over to a new BIOS version.

## 0.18.0 (#34)
- Settings the BIOS never shows are violet and have the mark never shown by the BIOS (#34). They are listed with the hidden settings, on their page and in the search, and pages the BIOS never shows are violet in the tree. There are 915 of these settings on 1805. Only what the BIOS file proves is marked, i.e. a condition of the setting or of a page above it hides it for every value. The app does not mark a setting the BIOS shows elsewhere, for example the number behind a text field like BCLK. If another menu has a setting of the same name, the tooltip of the mark says where.
- Settings hidden because of another setting or the hardware have no colour, since some of these conditions use values Windows can not read.
- A page with two links takes the first link the BIOS can show. HDD Password had the first of its two links, which is never shown, so the page was always hidden in the app.

## 0.17.0 (#33)
- The empty slots of DIMM Fit Pro are hidden (#33). The image has 20 of them, all called `N/A`, and a slot is empty as long as its key field is 0. The app reads this from the conditions in the catalogue, so it works for other BIOS versions too. With Include hidden settings the slots are listed with the mark not used and can not be changed. A slot the BIOS has filled is shown again, and it has the name of its memory setting if the number, place and size in the slot all fit that setting.
- The settings the image calls `N/A` have a real name now, which are the emulation types of the USB storage devices (USB storage device 1 and so on), of which the BIOS shows one for each device it found. The lists without option names are numbered, e.g. the drives of the SMART page.
- Data of the firmware is never listed, not even with the hidden settings. This is every entry without a name (326 on 1805, e.g. detected hardware and menu flags), three flags of AMD CBS and three patterns the BIOS makes its boot entries from. None of those in a profile looks useful to change, going by their field names.

## 0.16.0 (#32)
- The defaults are those the BIOS loads itself (#32). They are in StdDefaults, an AMI NVAR store in a raw file of the image, which has the default bytes of Setup, Ai Tweaker, AMD CBS, the fan and LED stores and a few more. A catalogue made from a capsule takes the default of a setting from there when its store is in it and the value is one the setting takes, so 53 defaults of 1805 and 1817 changed (23 in Setup, 19 in Ai Tweaker). AMD Overclocking, AMD PBS and the text fields keep the default of their form, as StdDefaults does not have them.
- The carry-over of #30 leaves out a setting whose value the new BIOS holds already. The firmware sets 61 settings of AMD CBS itself at boot (IOMMU Enabled and so on, which StdDefaults has as Auto), so after a flash these drop out when the new BIOS sets them the same way. A tuned profile of 1805 carried onto the same values gives nothing, and onto a BIOS holding only zeros it gives 181 settings instead of 223.

## 0.15.0 (#31)
- BiosTuner checks whether a profile it wrote is in the BIOS (#31). When it writes a .CMO it keeps the settings the profile changes against the BIOS of that moment, with both values, in a file next to the copy in BiosTunerData\profiles. The profiles page compares them with the BIOS and marks the profile with all changes in the BIOS, not loaded yet or the number in the BIOS, and Details lists the settings the BIOS holds with another value. A copy on the drive is known by its SHA-256. The profiles page counted every setting of the whole profile that differed from the BIOS until now, which mixed the changes with the rest of the stores.
- After the restart the overview has a notice with the result for the newest of these profiles, which stays until it is closed.

## 0.14.0 (#30)
- The settings of the old BIOS version go over to the new one after an update (#30). The snapshot BiosTuner takes before it puts a BIOS update on the drive was read with the catalogue of the installed version until now, which is only right as long as nothing moved. It is read with the catalogue of its own version now. Every setting the BIOS showed and that was not at the default of that version goes to the same setting of the new version (same id and prompt, else the same field of the same store, else the same prompt on a page of the same title), on top of the BIOS as it is after the flash. A choice keeps its option by name and a number has to be in the new range. The result is the starting point, and a dialog lists what went over and why the rest did not.
- After an update there is a notice on the overview with a button that takes that snapshot to the new version, and it stays until the user closes it. The CLI does the same for cmo write --from snapshot:NAME and for diff NAME.
- A tuned profile saved by 1805 goes over to the catalogue of 1817 with 223 settings, and to the one of 1681 as well, where 763 settings of the profile's stores differ from 1805. A choice holding a value that is none of its options is left out, because the firmware set it.

## 0.13.0 (#29)
- The app makes the settings catalogue of a new BIOS version itself (#29). When a downloaded capsule passed its checks and BiosTuner has no catalogue for its version, the app reads the four setup modules out of the .CAP and puts the catalogue into BiosTunerData\catalogues, so that profiles can be written after the flash. The list of checks shows the result. The same is in the CLI as `catalogue from-capsule`, which replaces the shell script and the four Python scripts that needed UEFIExtract and IFRExtractor-RS on Linux.
- On the capsules of 1681, 1805 and 1817 the Rust code gives the catalogues of the old tools, with two settings of AMD CBS more: PROM21 Chipset Specific Features, once for each PROM21. The Python script lost both of them because it took each help line beginning with a hex number and a colon (0x40: for example) for a new opcode. The built-in catalogues of 1805 and 1817 were made again with the Rust code.
- The firmware page marked only the built-in versions as ready, however it counts the imported catalogues of this board now, as well as the ones made from a capsule.

## 0.12.1 (#28)
- The move and close buttons of a card no longer flicker or hide under the pointer (#28), because the hover area of a card now holds them. They are two 24x24 px buttons at the top right which fade in, and every other button of the UI is at least 24 px as well. A test moves the pointer onto the buttons of a card and of a setting to check that they stay, and the layout test fails on any button that is smaller.

## 0.12.0 (#27)
- The UI now follows written rules for how text behaves and where things go (ui-rules.md in docs, #27). Text wraps where it used to be cut, and only the tree, the breadcrumbs and the overview cells shorten it because their width is fixed, so they show the whole text on hover. A test opens every page and dialog at three window widths and fails when a text is cut, lies on another text or leaves the window, which happened 4867 times at 1080 px before this change.
- The status bar shows where the values come from, the drive with its profiles, the changes not saved and the CPU, and it adds a warning only when something is wrong. Its items open what they name when clicked.

## 0.11.1 (#26)
- No menu of the tree is open when the app starts (#26), because AMD Overclocking was open at every start through a default that came over from the Svelte UI and pushed the other menus down. A menu still opens by itself when one of its pages is opened, so the tree shows where a page is.

## 0.11.0 (#22)
- BiosTuner.exe is the Slint app now because the Slint app became the default (#22). The Tauri crate and the Svelte UI were removed, and since their checks ran in Node and Chromium the build image no longer has those, nor does the app folder need WebView2Loader.dll. The Slint app reads the same settings.json as the Tauri app did, which keeps the settings as they were. Only the webview folder in BiosTunerData is unused now.

## 0.10.0 (#25)
- Back and forward arrows before the search box move through the pages opened, as in a browser (#25). Alt+Left and Alt+Right work as well because the arrows are far from the keyboard, and so do the side buttons of the mouse. The history keeps up to 100 pages, and opening a page after going back drops the ones ahead so that forward always leads where the user went last.

## 0.9.2 (#24)
- The magnifier of the search box has its handle again (#24). The handle was a second part that started with a relative move, which counted from the end of the ring once the parts were joined into one path and so ended outside the icon. A test now follows the path of every icon and checks that it stays inside its 16x16 box.

## 0.9.1 (#23)
- The search lists the settings with the text in their name first, followed by those that have it only in their help (#23). Before this a match in the help came first, because its position in the name counted as -1 and so sorted before every real position.

## 0.9.0 (#22)
- BiosTuner-Slint.exe is the same app with a UI in Slint (#22). The program draws the window itself, so it needs no WebView2 and runs as one process. It reads and writes the same BiosTunerData as BiosTuner.exe, which means the two can be tried on the same PC with the same settings, profiles and snapshots. The look follows the Tauri UI of tag v0.8.4 with the same sizes and colours. All the logic of the UI moved to Rust in the file app.rs of the desktop crate: the tree, the pages of settings with the conditions of the BIOS, the overview cards and their placement, the changes, the dialogs and the BIOS updates. The Svelte UI stays until the Slint one replaces it.
- The build of the Slint app needs only Rust and a linker (no Node). Its checks run in Rust on the testing backend of Slint, with the stand-in backend the old checks had in JavaScript (mock.rs), and the program `biostuner-shots` draws the views with the software renderer of Slint for the pictures.

## 0.8.4 (#21)
- Load and Save in the title bar have one size (96x24 px, the minimum width of a Fluent button) with the icon and label centred as a group. Load has an open folder icon and Save a disk icon because most editors use these two. The number of changes is a badge on Save so the label does not change. Before this Load had a border and Save had none, and Save grew with the count of changes.

## 0.8.3 (#19)
- The title bar has Load and Save as buttons (Load shows the current source of the values in its tip). The search box keeps 12 px from both sides at any window width, as it used to run into the Load button.

## 0.8.2 (#17)
- The close button of a card has its own place in the title row, after Open, and only shows on hover. The footer of the Curve Optimizer card is written in full since the card is two cells wide. When a card is moved the outline covers every cell it would take (two for the Curve Optimizer) and the cells it left are hatched.

## 0.8.1 (#16)
- The overview cards are about 25 % smaller (237x189 px instead of 320x247 px with the changes panel hidden) as the columns now start at 230 px. The Curve Optimizer card takes two cells with the two CCDs side by side, so it is no longer the card that sets the row height. The label Performance limit became Limit in the CPU card because the long label pushed the clock value out of the card.

## 0.8.0 (#15)
- All overview cards are drawn by one component (`Card.svelte`) from data with one set of sizes (title 11 px, big value 20 px, rows 12 px, footer 32 px) in order to keep them the same. The details sit as one group in the middle between the big value and the footer, so a card with few lines does not end with empty space.
- The cards stay in the cells the user puts them in (`ui/src/layout.js` keeps one layout per number of columns). Empty cells stay empty, a card dropped on another card swaps with it and dropping below the last row opens a new one. While dragging, the card follows the pointer from where it was grabbed. `build/layout-test.mjs` checks these rules with 1500 random moves, which must never put two cards on one cell.
- Every second name in the profiles card was right aligned, as the rows used styles meant for label and value pairs. Each row is now one element (CSS subgrid).
- The Curve Optimizer card shows the cores of each CCD as a row of thin bars (orange above zero, blue below).

## 0.7.0 (#13, #14)
- The catalogues lost options and conditions (#13) because `make-catalog.py` did not put the scope of an expression opcode on its stack (e.g. EqIdVal with the scope bit set), so the End of that opcode closed the condition and the next End closed the question. Ai Overclock Tuner had only Auto and Manual because of this, and now has its 11 options (EXPO I included). Regenerating 1805 and 1817 changed 26 option lists, 1347 item conditions and 72 page conditions.
- The overview cards follow one pattern (#14): a label above the big value, the details under it and one footer line with something to act on, i.e. a newer BIOS on ASUS, the CPU peak since start, the max boost from the rated clock and the override, the Curve Optimizer source and spread, the memory profile, how many settings differ from the last snapshot and which profile the BIOS holds now. Hints and dialogs use the short style of the firmware's own help.

## 0.6.2 (#12)
- All overview cards have the height of the tallest card with a fixed number of lines, which makes the rows and the titles line up. Profiles and pinned pages show the lines that fit, followed by a line with the number of the ones left out.

## 0.6.1 (#11)
- Cards are moved with the pointer events of the page because on Windows the file drop handler of Tauri took the drag events (it is off now, as BiosTuner takes no dropped files).
- The tree only highlights the open page, as tree views usually do, and the texts in Settings and in the changes panel that did not tell the user anything were removed.

## 0.6.0 (#10)
- The overview cards can be moved, removed and added again, and any BIOS page can be pinned to the overview as a card. A how-it-works strip shows the four steps from Load to the BIOS.
- AMD Overclocking is listed with the other BIOS menus. Setting names and page titles have a copy button, which helps when looking an option up.
- The snapshots folder can be chosen in Settings (the snapshots already taken are copied, compared and then moved).
- Catalogue files hold a catalogue (and a profile template when there is one) and can be imported in Settings. The CLI makes, exports, imports and compares them, and `docs/new-bios-version.md` has the steps for a new BIOS version.

## 0.5.0 (#8, #9)
- BiosTuner writes .CMO profiles instead of NVRAM. The values come from the BIOS, a .CMO or a snapshot, every setting a profile holds can be changed (Ai Tweaker included) and Save writes all of them to the chosen drive. The EfiCompress port gives back ASUS's files byte for byte.
- Ai Tweaker text fields that have a number next to them (the DRAM timings) can be changed when the starting values show the plain mapping. The voltages and BCLK stay as they are.
- The drive for profiles and BIOS files is a setting. The BIOS update page puts the checked .CAP there for EZ Flash 3.
- The text claiming that a profile only loads under its own BIOS version was removed (#9), since the 1805 and 1817 catalogues are the same for every profile field.

## 0.4.0 (#7)
- BIOS updates go through EZ Flash 3 with one copy of ASUS's .CAP, as the capsule-on-disk route of BIOS 1805 opened EZ Flash without an image. A boot that flashes by itself needs UpdateCapsule (only for kernel code or a firmware package signed by Microsoft) or the SMM flash interface of AMI (a kernel driver).

## 0.3.1 to 0.3.3 (#4, #5, #6)
- The capsule went to the EFI system partition the firmware reads, pinned with BootNext, and BiosTuner removed what it left behind after the restart (#4, #5; replaced by 0.4.0).
- Nothing in the app changes size by itself (#6): help texts stay at two lines until they are opened and every setting keeps one status line, so a change or an error does not push the rows down. `build/ui-shots.js` checks the positions to half a pixel.

## 0.3 (#2, #3)
- The CPU card reads what Windows measures once a second (package and core power from the RAPL counters of the CPU, clocks, load and the performance limit), without HWiNFO or a driver.
- zip 9.0.5 reads ASUS's BIOS ZIP files (#2), as zip 2.6.1 had advisories against it.

## 0.2 (#1)
- The changes panel can be hidden. The BIOS update page lists ASUS's versions for the board, downloads them and checks them (the SHA-256 from ASUS, the signed AMI capsule and the board name).
- The settings catalogues of BIOS 1805 and 1817 are made from ASUS's capsule (`tools/make-catalog-from-capsule.sh`).
- Only settings the BIOS stores are shown, so ryzen-smu-cli was removed (its values are gone after a restart).

## 0.1
- Every menu page of BIOS 1805 with its options, ranges, defaults and the rules for hidden settings, the per-core Curve Optimizer grid, search, snapshots and a portable data folder.
