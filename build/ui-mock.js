// Stand-in for the Tauri backend so the built UI can be checked in a browser (build/ui-shots.js). The catalogue is
// the real one of BIOS 1805, the values are this PC's (build/mock-values.json, made with
// `BiosTuner-cli values --nvram <snapshot>`), CPU readings look like this 9950X3D at the desktop.
let cbs = {}, n = 0;
const fetchText = (u) => fetch(u).then((r) => r.text());
let values = null;
const snaps = [
  { name: "2026-12-19_14-05-36", time: 1797689136, bios: "1805", reason: "before applying changes", stores: new Array(31).fill("x") },
  { name: "2026-12-19_13-12-27", time: 1797685947, bios: "1805", reason: "taken by hand", stores: new Array(31).fill("x") },
];
const profiles = [
  { name: "oc200co", created: 1797600000, bios: "1805", note: "+200, per-core undervolt", values: { "aod/0x9F": 999999999 } },
  { name: "Stock", created: 1797500000, bios: "1805", note: "", values: { "aod/0x9F": 0 } },
];
window.mockApplied = null;
// Events: the page's listen() registers a callback id; mockEmit delivers a payload to every listener of an event.
const listeners = {};
window.mockEmit = (event, payload) => { for (const h of listeners[event] ?? []) cbs[h]?.({ event, id: 0, payload }); };
// Answers that arrive late, so the loading layout can be measured (ui-shots.js sets MOCK_SLOW before the page loads).
const late = (v) => (window.MOCK_SLOW ? new Promise((r) => setTimeout(() => r(v), window.MOCK_SLOW)) : v);
window.__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  transformCallback: (cb) => { const id = ++n; cbs[id] = cb; return id; },
  unregisterCallback: () => {},
  invoke: async (cmd, args) => {
    if (cmd === "plugin:event|listen") { (listeners[args.event] ??= []).push(args.handler); return args.handler; }
    if (cmd.startsWith("plugin:") && cmd !== "plugin:dialog|open") return cmd.includes("is_maximized") ? false : null;
    switch (cmd) {
      case "info": return { system: { bios: "1805", bios_date: "09/18/2026", board: "ROG STRIX X870-I GAMING WIFI", vendor: "ASUSTeK COMPUTER INC.", admin: true },
        bios_matches: window.MOCK_BIOS ? false : true, catalogue_bios: "1805", catalogue_board: "ROG STRIX X870-I GAMING WIFI", data_dir: "D:\\Tools\\BiosTuner\\BiosTunerData", nvram_error: null, unreadable: [], catalogues: ["1805", "1817"], changes_hidden: !!window.MOCK_HIDDEN };
      case "catalog": return fetchText("/catalog.json");
      case "values": if (!values) values = JSON.parse(await fetchText("/mock-values.json")); return values;
      case "live_now": return { note: "", package_w: 47.3, core_w: [1.3, 0.2, 0.1, 0.1, 0.1, 0.1, 0.3, 0.1, 0.9, 3.1, 0.5, 2.0, 4.4, 5.2, 1.5, 0.3], core_mhz: [5303, 3597, 3282, 3671, 3901, 4309, 5466, 2960, 4667, 5417, 4456, 4979, 5661, 5585, 5074, 4578], utility_pct: 4.8, perf_limit_pct: 100, samples: 12 };
      case "apply_changes": {
        window.mockApplied = args.changes;
        for (const c of args.changes) values.numbers[c.id] = c.value;
        return { snapshot: "2026-12-19_15-02-11", outcomes: args.changes.map((c) => ({ id: c.id, prompt: c.id, from: 0, to: c.value, ok: true, message: "written" })) };
      }
      case "snapshots": return late(snaps);
      case "snapshot_diff": return [["aod/0x9F", 400000, 999999999], ["aod/0xA6", 900, 1000], ["aod/0xAF", 1, 0]];
      case "snapshot_changes": return [{ id: "aod/0x9F", value: 400000 }];
      case "profiles": return late(profiles);
      case "profile_changes": return [{ id: "aod/0x9F", value: 230000 }];
      case "set_changes_hidden": window.mockHidden = args.hidden; return null;
      case "fw_status": return late(await window.__TAURI_INTERNALS__.invoke("fw_status_now"));
      case "fw_status_now": {
        const target = { via: "BootOrder", option: { name: "Boot0004", description: "UEFI OS", partition: "fb7e0867-1f54-46bd-be93-d296bfac5600" }, volume: "\\\\?\\Volume{fb7e0867-1f54-46bd-be93-d296bfac5600}\\", location: "disk 1, partition 1" };
        return { installed: "1805", staged: { ...(window.mockStaged ?? { files: [], version: null, elsewhere: ["disk 0, partition 1: \\EFI\\UpdateCapsule\\BiosTuner-1817.cap"], old_request: false }), target }, staged_error: null, last: null, bitlocker: "off or suspended",
          cleanup: window.mockStaged ? null : { installed: "1805", removed: ["disk 1, partition 1: \\BiosTuner\\ROG-STRIX-X870-I-GAMING-WIFI-ASUS-1805.CAP"], waiting: null }, cleanup_error: null };
      }
      case "fw_releases": return [
        { version: "1817", date: "2026/12/10", release: false, size: "21.4 MBytes", description: "Beta version\nUpdated AGESA to ComboAM5PI 1.3.0.1e", url: "https://dlcdnets.asus.com/x.zip", sha256: "b210c670" },
        { version: "1805", date: "2026/09/18", release: true, size: "21.3 MBytes", description: "Improved system stability", url: "https://dlcdnets.asus.com/y.zip", sha256: "a71cb8dc" },
        { version: "1654", date: "2026/05/02", release: true, size: "20.9 MBytes", description: "Improved DRAM compatibility", url: "https://dlcdnets.asus.com/z.zip", sha256: "00" },
      ];
      case "fw_download": return { version: args.release.version, path: "D:\\Tools\\BiosTuner\\BiosTunerData\\firmware\\1817\\1817.cap", size: 33556480, sha256: "b210c670" + "0".repeat(56), sha256_matches: true, cap_sha256: "c".repeat(64), capsule_ok: true, board_in_capsule: "ROG-STRIX-X870-I-GAMING-WIFI", board_matches: true, project: "A5573", notes: [] };
      case "fw_stage": window.mockStaged = { files: [`\\BiosTuner\\ROG-STRIX-X870-I-GAMING-WIFI-ASUS-${args.checked.version}.CAP`], version: args.checked.version, elsewhere: [], old_request: false }; return window.mockStaged;
      case "fw_cancel": window.mockStaged = { files: [], version: null, elsewhere: [], old_request: false }; return window.mockStaged;
      case "plugin:dialog|open": return "D:\\Profiles\\oc200co.CMO";
      case "cmo_open": {
        const mags = [30, 30, 30, 30, 26, 26, 26, 26, 25, 15, 30, 15, 5, 0, 20, 26];
        const changes = [{ id: "aod/0xAF", value: 2 }].concat(mags.map((m, k) => ({ id: `aod/percore-magnitude-${k}`, value: m })).filter((c) => c.value));
        return { file: "oc200co.CMO", board: "ROG-STRIX-X870-I-GAMING-WIFI", board_matches: true, plan: { changes, translated: changes.map((c) => c.id), locked: [] } };
      }
      case "cmo_to_profile": profiles.unshift({ name: args.name, created: 1797700000, bios: "1805", note: "from oc200co.CMO", values: {} }); return null;
      default: return null;
    }
  },
};
