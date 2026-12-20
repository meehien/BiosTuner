// Stand-in for the Tauri backend so the built UI can be checked in a browser (build/ui-shots.js). The catalogue is
// the real one of BIOS 1805, the values are this PC's (build/mock-values.json, made with
// `BiosTuner-cli values --nvram <snapshot>`), CPU readings look like this 9950X3D at the desktop.
let cbs = {}, n = 0;
const fetchText = (u) => fetch(u).then((r) => r.text());
let values = null;
const snaps = [
  { name: "2026-12-19_14-05-36", time: 1797689136, bios: "1805", reason: "before the BIOS update to 1817", stores: new Array(31).fill("x") },
  { name: "2026-12-19_13-12-27", time: 1797685947, bios: "1805", reason: "taken by hand", stores: new Array(31).fill("x") },
];
const profiles = [
  { name: "oc200co", path: "F:\\oc200co.CMO", place: "drive", size: 23434, modified: 1796457420, board: "ROG-STRIX-X870-I-GAMING-WIFI", readable: true, differs_from_bios: 0 },
  { name: "default", path: "F:\\default.CMO", place: "drive", size: 23356, modified: 1794994320, board: "ROG-STRIX-X870-I-GAMING-WIFI", readable: true, differs_from_bios: 214 },
];
const drives = [
  { letter: "C:", label: "Windows", fs: "NTFS", kind: "fixed", size: 1999e9, free: 800e9 },
  { letter: "F:", label: "", fs: "FAT32", kind: "removable", size: 15986589696, free: 15952863232 },
];
window.mockWritten = null;
window.mockOverview = null;
window.mockSnapDir = null;
window.mockCalls = {};
window.mockDrive = window.MOCK_NO_DRIVE ? null : "F:";
const onDrive = [["ROG-STRIX-X870-I-GAMING-WIFI-ASUS-1805.CAP", 33558528]];
// Events: the page's listen() registers a callback id; mockEmit delivers a payload to every listener of an event.
const listeners = {};
window.mockEmit = (event, payload) => { for (const h of listeners[event] ?? []) cbs[h]?.({ event, id: 0, payload }); };
// Answers that arrive late, so the loading layout can be measured (ui-shots.js sets MOCK_SLOW before the page loads).
const late = (v) => (window.MOCK_SLOW ? new Promise((r) => setTimeout(() => r(v), window.MOCK_SLOW)) : v);
const seedOf = (kind, label, path, differs) => ({ kind, label, path, read_at: 1797700000, board: kind === "cmo" ? "ROG-STRIX-X870-I-GAMING-WIFI" : null, board_matches: true, differs_from_bios: differs });
let seed = seedOf("bios", "BIOS 1805", null, 0);
// ASUS text fields with a number partner in this PC's values (Ai Tweaker DRAM timings).
const textEditable = ["setup/0x302E", "setup/0x300E", "setup/0x3011", "setup/0x300F", "setup/0x3010", "setup/0x3012", "setup/0x3013", "setup/0x3014", "setup/0x3015", "setup/0x3016", "setup/0x3017", "setup/0x3018", "setup/0x3019", "setup/0x301A", "setup/0x301B", "setup/0x301C", "setup/0x301D", "setup/0x301E", "setup/0x301F", "setup/0x3020", "setup/0x3021", "setup/0x3022", "setup/0x3023", "setup/0x3024", "setup/0x3025", "setup/0x3026", "setup/0x3027", "setup/0x3028", "setup/0x3029", "setup/0x302A", "setup/0x302B", "setup/0x302C", "setup/0x302F", "setup/0x3030", "setup/0x3031", "setup/0x3032"];
async function seedValues() {
  if (!values) values = JSON.parse(await fetchText("/mock-values.json"));
  return { seed, values, text_editable: textEditable };
}
window.__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  transformCallback: (cb) => { const id = ++n; cbs[id] = cb; return id; },
  unregisterCallback: () => {},
  invoke: async (cmd, args) => {
    window.mockCalls[cmd] = (window.mockCalls[cmd] ?? 0) + 1;
    if (cmd === "plugin:event|listen") { (listeners[args.event] ??= []).push(args.handler); return args.handler; }
    if (cmd.startsWith("plugin:") && cmd !== "plugin:dialog|open") return cmd.includes("is_maximized") ? false : null;
    switch (cmd) {
      case "info": return { system: { bios: "1805", bios_date: "09/18/2026", board: "ROG STRIX X870-I GAMING WIFI", vendor: "ASUSTeK COMPUTER INC.", cpu: "AMD Ryzen 9 9950X3D 16-Core Processor", admin: true },
        bios_matches: window.MOCK_BIOS ? false : true, catalogue_bios: "1805", catalogue_board: "ROG STRIX X870-I GAMING WIFI", data_dir: "D:\\Tools\\BiosTuner\\BiosTunerData", nvram_error: null, unreadable: [], catalogues: ["1805", "1817"],
        changes_hidden: !!window.MOCK_HIDDEN, drive: window.mockDrive,
        catalogue_source: "built in", catalogue_template: true,
        snapshot_dir: window.mockSnapDir ?? "D:\\Tools\\BiosTuner\\BiosTunerData\\snapshots", snapshot_custom: !!window.mockSnapDir,
        overview: window.MOCK_OVERVIEW ?? null, guide_hidden: false,
        profile_stores: ["AMD_PBS_SETUP", "AMITSESetup", "AmdSetupRPL", "AodSetupRpl", "AsusHwmSetupOneof", "AsusQFanSetupData", "NetworkStackVar", "Setup", "SetupLedData", "UsbSupport", "VARSTORE_OCMR_SETTINGS_NAME"] };
      case "catalog": return fetchText("/catalog.json");
      case "values": return seedValues();
      case "seed_bios": seed = seedOf("bios", "BIOS 1805", null, 0); return seedValues();
      case "seed_cmo": seed = seedOf("cmo", args.path.split("\\").pop(), args.path, 3); return seedValues();
      case "seed_snapshot": seed = seedOf("snapshot", `snapshot ${args.name}`, null, 2); return seedValues();
      case "write_cmo": {
        window.mockWritten = { name: args.name, edits: args.edits, replace: args.replace };
        const path = `${window.mockDrive}\\${args.name}.CMO`;
        if (!profiles.some((p) => p.path === path)) profiles.unshift({ name: args.name, path, place: "drive", size: 23434, modified: 1797700100, board: "ROG-STRIX-X870-I-GAMING-WIFI", readable: true });
        return { path, copy: `D:\\Tools\\BiosTuner\\BiosTunerData\\profiles\\${args.name}.CMO`, size: 23434, template: "BiosTuner's template of BIOS 1805", differs_from_bios: args.edits.length };
      }
      case "profiles": return late(window.mockDrive ? profiles : profiles.filter((p) => p.place !== "drive"));
      case "drives": return drives;
      case "set_drive": window.mockDrive = args.drive; return null;
      case "live_now": return { note: "", package_w: 47.3, core_w: [1.3, 0.2, 0.1, 0.1, 0.1, 0.1, 0.3, 0.1, 0.9, 3.1, 0.5, 2.0, 4.4, 5.2, 1.5, 0.3], core_mhz: [5303, 3597, 3282, 3671, 3901, 4309, 5466, 2960, 4667, 5417, 4456, 4979, 5661, 5585, 5074, 4578], utility_pct: 4.8, perf_limit_pct: 100, samples: 12 };
      case "snapshots": return late(snaps);
      case "snapshot_diff": return [["aod/0x9F", 400000, 999999999], ["aod/0xA6", 900, 1000], ["aod/0xAF", 1, 0]];
      case "set_changes_hidden": window.mockHidden = args.hidden; return null;
      case "fw_status": return late({ installed: "1805", on_drive: window.mockDrive ? onDrive : [], drive: window.mockDrive, drive_error: window.mockDrive ? null : "choose a drive in Settings first", last: null, bitlocker: "off or suspended" });
      case "fw_releases": return [
        { version: "1817", date: "2026/12/10", release: false, size: "21.4 MBytes", description: "Beta version\nUpdated AGESA to ComboAM5PI 1.3.0.1e", url: "https://dlcdnets.asus.com/x.zip", sha256: "b210c670" },
        { version: "1805", date: "2026/09/18", release: true, size: "21.3 MBytes", description: "Improved system stability", url: "https://dlcdnets.asus.com/y.zip", sha256: "a71cb8dc" },
        { version: "1654", date: "2026/05/02", release: true, size: "20.9 MBytes", description: "Improved DRAM compatibility", url: "https://dlcdnets.asus.com/z.zip", sha256: "00" },
      ];
      case "fw_download": return { version: args.release.version, path: "D:\\Tools\\BiosTuner\\BiosTunerData\\firmware\\1817\\1817.cap", size: 33556480, sha256: "b210c670" + "0".repeat(56), sha256_matches: true, cap_sha256: "c".repeat(64), cap_name: `ROG-STRIX-X870-I-GAMING-WIFI-ASUS-${args.release.version}.CAP`, capsule_ok: true, board_in_capsule: "ROG-STRIX-X870-I-GAMING-WIFI", board_matches: true, project: "A5573", notes: [] };
      case "fw_put": { const name = args.checked.cap_name; if (!onDrive.some((f) => f[0] === name)) onDrive.push([name, 33558528]); return `${window.mockDrive}\\${name}`; }
      case "fw_remove": { const k = onDrive.findIndex((f) => f[0] === args.name); if (k >= 0) onDrive.splice(k, 1); return null; }
      case "plugin:dialog|open": {
        const o = args.options ?? {};
        if (o.directory) return "E:\\BiosTuner snapshots";
        if ((o.filters ?? []).some((f) => f.extensions.includes("json"))) return "C:\\Users\\User\\Downloads\\rog-strix-x870-i-gaming-wifi-bios-1817-settings-catalogue.json";
        return "F:\\oc200co.CMO";
      }
      case "catalogues": return [{ bios: "1805", board: "ROG STRIX X870-I GAMING WIFI", source: "built in", items: 2926, template: true }, { bios: "1817", board: "ROG STRIX X870-I GAMING WIFI", source: "built in", items: 2926, template: true }];
      case "catalogue_import": window.mockImported = args.path; return { bios: "1805", board: "ROG STRIX X870-I GAMING WIFI", items: 2926, path: "D:\\Tools\\BiosTuner\\BiosTunerData\\catalogues\\rog-strix-x870-i-gaming-wifi-bios-1805-settings-catalogue.json", for_this_bios: true };
      case "set_snapshot_dir": window.mockSnapDir = args.path; return args.path ?? "D:\\Tools\\BiosTuner\\BiosTunerData\\snapshots";
      case "set_overview": window.mockOverview = args.cards; return null;
      case "set_guide_hidden": window.mockGuideHidden = args.hidden; return null;
      default: return null;
    }
  },
};
