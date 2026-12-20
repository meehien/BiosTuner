<script>
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Icon from "./Icon.svelte";
  import Setting from "./Setting.svelte";
  import CoreGrid from "./CoreGrid.svelte";
  import Firmware from "./Firmware.svelte";
  import Copy from "./Copy.svelte";
  import { open as openFile } from "@tauri-apps/plugin-dialog";
  import { visibility, labelOf, promptOf, fmtNum, fmtTime, fmtAgo } from "./lib.js";

  const win = getCurrentWindow();
  let maximized = $state(false);

  let info = $state(null);
  let cat = $state(null);
  let values = $state({ numbers: {}, texts: {} });
  let live = $state(null);              // latest CPU sample from Windows' counters (the "live" event, once a second)
  let loadError = $state("");
  let pending = $state({});            // item id -> new value
  let view = $state({ kind: "overview" });
  let query = $state("");
  let showHidden = $state(false);
  let filter = $state("all");          // all | changed | pending
  let expanded = $state({ "aod/0x100": true });
  let busy = $state("");
  let saved = $state(null);             // the last .CMO written: {path, copy, size, template, differs_from_bios}
  let dialog = $state(null);           // {kind: "save"|"seed"|"discard"|"restart"|"delsnap"|"error", ...}
  let snaps = $state(null);            // null until read: the cards keep their layout with placeholders
  let profiles = $state(null);
  let snapDiff = $state({});           // snapshot name -> [[id, then, now]]
  let seed = $state(null);             // where the values come from: {kind, label, path, read_at, board, board_matches, differs_from_bios}
  let textEditable = $state(new Set()); // ASUS text fields that can be changed (they have a number partner)
  let saveName = $state("");
  let saveReplace = $state(false);
  let drivesList = $state(null);
  let changesHidden = $state(false);
  let searchEl = $state(null);
  let cards = $state([]);              // the overview's cards in their order (see CARDS; "form:<id>" = a pinned page)
  let guideHidden = $state(false);
  let dragId = $state(null);
  let dropAt = $state(null);           // {id, after}: where a dragged card would land
  let catalogsList = $state(null);
  let profilesReading = $state(false);
  let ready = $state(false);           // the first snapshots and profiles are read
  let asusNewest = $state(undefined);  // ASUS's newest BIOS for this board ({version, release}), null when unreadable
  let peak = $state(null);             // highest package power and core clock since start or reset
  let lastDiff = $state(null);         // settings that differ between the newest snapshot and the BIOS now

  // ---- catalogue indexes
  const byId = $derived(cat ? Object.fromEntries(cat.items.map((i) => [i.id, i])) : {});
  const forms = $derived(cat ? Object.fromEntries(cat.forms.map((f) => [f.id, f])) : {});
  const kids = $derived.by(() => {
    const k = {};
    for (const f of cat?.forms ?? []) if (f.parent) (k[f.parent] ??= []).push(f.id);
    return k;
  });
  const itemsOf = $derived.by(() => {
    const m = {};
    for (const i of cat?.items ?? []) if (i.form) (m[i.form] ??= []).push(i);
    return m;
  });

  const getv = (id) => (id in pending ? pending[id] : values.numbers[id]);
  getv.text = (id) => values.texts[id];
  const vis = (item) => visibility(item.cond, getv);
  const formHidden = (fid) => visibility(forms[fid]?.cond ?? [], getv).hidden;

  function subtree(fid, seen = new Set()) {
    if (seen.has(fid)) return [];
    seen.add(fid);
    let out = [fid];
    for (const k of kids[fid] ?? []) out = out.concat(subtree(k, seen));
    return out;
  }
  function itemsUnder(fid) {
    return subtree(fid).flatMap((f) => itemsOf[f] ?? []);
  }
  function shownItems(fid) {
    return (itemsOf[fid] ?? []).filter((i) => showHidden || !vis(i).hidden);
  }
  function countShown(fid) {
    return subtree(fid).filter((f) => showHidden || !formHidden(f)).reduce((n, f) => n + shownItems(f).length, 0);
  }
  function pendingUnder(fid) {
    const ids = new Set(itemsUnder(fid).map((i) => i.id));
    return Object.keys(pending).filter((id) => ids.has(id)).length;
  }
  function childForms(fid) {
    return (kids[fid] ?? []).filter((k) => (showHidden || !formHidden(k)) && countShown(k) > 0);
  }
  function crumbs(fid) {
    const out = [];
    let f = fid, guard = 0;
    while (f && forms[f] && guard++ < 20) {
      out.unshift(f);
      if (ROOTS.includes(f)) break;
      f = forms[f].parent;
    }
    return out;
  }
  function pathText(item) {
    return crumbs(item.form).map((f) => forms[f]?.title ?? "").join(" › ");
  }

  // ---- navigation
  const ROOTS = ["aod/0x100", "setup/0x2715", "setup/0x2718", "setup/0x2716", "setup/0x2719", "setup/0x2714", "cbs/0x7000", "pbs/0xB"];
  const nav = [
    { title: "", entries: [
      { kind: "overview", label: "Overview", icon: "overview" },
    ] },
    { title: "BIOS setup", entries: [
      { form: "setup/0x2714", label: "Ai Tweaker", icon: "sliders" },
      { form: "aod/0x100", label: "AMD Overclocking", icon: "chip" },
      { form: "setup/0x2715", label: "Advanced", icon: "advanced" },
      { form: "cbs/0x7000", label: "AMD CBS", icon: "layers" },
      { form: "pbs/0xB", label: "AMD PBS", icon: "layers" },
      { form: "setup/0x2718", label: "Boot", icon: "boot" },
      { form: "setup/0x2716", label: "Monitor", icon: "monitor" },
      { form: "setup/0x2719", label: "Tool", icon: "tool" },
    ] },
    { title: "Manage", entries: [
      { kind: "firmware", label: "BIOS update", icon: "download" },
      { kind: "profiles", label: "Profiles", icon: "bookmark" },
      { kind: "snapshots", label: "Snapshots", icon: "history" },
      { kind: "settings", label: "Settings", icon: "gear" },
    ] },
  ];

  // One line under each top menu's title: what the menu is for.
  const ROOT_NOTES = {
    "setup/0x2714": "ASUS's overclocking menu: CPU and memory ratios, EXPO, DRAM timings, voltages, DIGI+ VRM and power.",
    "aod/0x100": "AMD's overclocking menu: PBO, Curve Optimizer, memory and Infinity Fabric. An active value here overrides the matching Ai Tweaker or AMD CBS setting.",
    "setup/0x2715": "Platform settings: CPU features, onboard devices, PCIe, storage, USB, network and power management.",
    "cbs/0x7000": "AMD's low-level settings for the CPU, memory controller, Infinity Fabric and I/O. Mostly left on Auto.",
    "pbs/0xB": "AMD's platform settings for PCIe lanes, clocks and onboard controllers.",
    "setup/0x2718": "Boot order, fast boot, CSM, Secure Boot and start-up behaviour.",
    "setup/0x2716": "Temperatures, voltages and fan control (Q-Fan).",
    "setup/0x2719": "ASUS's tools: EZ Flash, user profiles and SPD information.",
  };

  // ---- overview cards: built-in ones and pinned pages, in the user's order, kept in settings.json
  const CARDS = { bios: "BIOS", cpu: "CPU now", pbo: "PBO", co: "Curve Optimizer", memory: "Memory", snapshots: "Snapshots", profiles: "Profiles" };
  const WIDE = new Set(["co"]);
  const DEFAULT_CARDS = Object.keys(CARDS);
  const hiddenCards = $derived(DEFAULT_CARDS.filter((c) => !cards.includes(c)));
  function saveCards(c) {
    cards = c;
    invoke("set_overview", { cards: c }).catch(() => {});
  }
  const pinned = (fid) => cards.includes(`form:${fid}`);
  function togglePin(fid) {
    saveCards(pinned(fid) ? cards.filter((c) => c !== `form:${fid}`) : [...cards, `form:${fid}`]);
  }
  // Cards move with the pointer (pointer events: WebView2 under Tauri does not deliver HTML drag and drop).
  let press = null;                    // {id, x, y} while the button is down on a card's title
  function cardDown(e, id) {
    if (e.button !== 0 || e.target.closest("button, a, input")) return;
    press = { id, x: e.clientX, y: e.clientY };
    e.currentTarget.setPointerCapture(e.pointerId);
  }
  function cardMove(e) {
    if (!press) return;
    if (!dragId && Math.hypot(e.clientX - press.x, e.clientY - press.y) < 5) return;
    dragId = press.id;
    const cell = document.elementsFromPoint(e.clientX, e.clientY).map((el) => el.closest?.(".cell[data-card]")).find((c) => c && c.dataset.card !== dragId);
    if (!cell) { dropAt = null; return; }
    const r = cell.getBoundingClientRect();
    dropAt = { id: cell.dataset.card, after: e.clientX > r.left + r.width / 2 };
  }
  function cardUp() {
    if (dragId && dropAt) dropCard(dropAt.id, dropAt.after);
    press = null; dragId = null; dropAt = null;
  }
  function dropCard(target, after) {
    if (!dragId || dragId === target) return;
    const c = cards.filter((x) => x !== dragId);
    const k = c.indexOf(target);
    c.splice(after ? k + 1 : k, 0, dragId);
    saveCards(c);
  }
  // Card layout (columns: as many as fit at 300 px or more; one rule set, recomputed only when the cards, the data behind their line count, the grid's width or
  // the fonts change; live CPU values never change it):
  //  1. Every card is one grid row tall: the row height is the tallest natural height among the cards with a fixed
  //     number of lines (all but Profiles and pinned pages), so those cards always fit and titles line up.
  //  2. Inside a card the lines spread over the free height (key/value rows evenly, Curve Optimizer bars grow).
  //  3. Profiles and pinned pages show as many whole lines as the row height leaves room for, then "+N more".
  //  4. Placement: each card in the user's order takes the first free slot in reading order (CSS grid dense
  //     packing), so a gap left by a two-column card is filled by the next card that fits.
  let gridEl = $state(null);
  let rowH = $state(0);
  let fitN = $state({});              // card id -> lines that fit (Profiles, pinned pages)
  const VARIABLE = (id) => id === "profiles" || id.startsWith("form:");
  function layoutCards() {
    if (!gridEl) return;
    gridEl.classList.add("measuring");
    const hs = [...gridEl.querySelectorAll(".cell[data-fixed='true'] > .card")].map((c) => c.getBoundingClientRect().height);
    gridEl.classList.remove("measuring");
    const h = Math.ceil(Math.max(0, ...hs)) || 320;
    if (h !== rowH) rowH = h;
    tick().then(fitLines);
  }
  // Rule 3: lines that fit in each variable card's fill area, from the height of one line.
  function fitLines() {
    if (!gridEl) return;
    const n = { ...fitN };
    let changed = false;
    for (const f of gridEl.querySelectorAll("[data-fill]")) {
      const line = f.querySelector(".fline");
      const pitch = line ? line.getBoundingClientRect().height + 4 : 24;
      const k = Math.max(1, Math.floor((f.clientHeight + 4) / pitch));
      if (n[f.dataset.fill] !== k) { n[f.dataset.fill] = k; changed = true; }
    }
    if (changed) fitN = n;
  }
  // Up to `n` lines; when more exist, one line less and a "+N more".
  const fitList = (id, list) => {
    const n = fitN[id] ?? 4;
    return list.length <= n ? { shown: list, more: 0 } : { shown: list.slice(0, Math.max(0, n - 1)), more: list.length - Math.max(0, n - 1) };
  };
  let gridW = 0;
  let gridCols = $state(3);            // columns that fit at 300 px or more; a two-column card spans 2 only when there are 2
  const colsFor = (w) => Math.max(1, Math.floor((w + 12) / (300 + 12)));
  function gridWatch(node) {
    const ro = new ResizeObserver(([e]) => {
      const w = Math.round(e.contentRect.width);
      if (w !== gridW) { gridW = w; gridCols = colsFor(w); tick().then(layoutCards); }
    });
    ro.observe(node);
    document.fonts?.ready.then(layoutCards);
    return { destroy: () => ro.disconnect() };
  }
  $effect(() => {
    // The card set and what decides line counts: profiles, snapshots, the pinned pages' settings.
    cards.join(); profiles; snaps; ready; showHidden;
    tick().then(layoutCards);
  });
  // A pinned page: its settings with changes first, then those not at their default, then the rest.
  function pinnedRows(fid) {
    const rank = (i) => (i.id in pending ? 0 : i.default != null && getv(i.id) !== undefined && getv(i.id) !== i.default ? 1 : 2);
    return shownItems(fid).filter((i) => i.kind !== "string" || values.texts[i.id] !== undefined).map((i, k) => ({ i, k, r: rank(i) })).sort((a, b) => a.r - b.r || a.k - b.k).map((x) => x.i);
  }
  function notDefault(fid) {
    return itemsUnder(fid).filter((i) => !vis(i).hidden && i.default != null && getv(i.id) !== undefined && getv(i.id) !== i.default).length;
  }

  function go(v) {
    view = v;
    query = "";
    if (v.kind === "form") {
      for (const f of crumbs(v.form)) expanded[f] = true;
    }
    if (v.kind === "snapshots") loadSnaps();
    if (v.kind === "profiles") loadProfiles();
    if (v.kind === "settings") { loadDrives(); loadCatalogs(); }
    document.querySelector("main")?.scrollTo(0, 0);
  }
  // Standard tree selection: only the open page is highlighted; the menus above it show stronger text.
  const isOn = (e) => (e.kind ? view.kind === e.kind : view.kind === "form" && view.form === e.form);
  const inPath = (e) => !!e.form && view.kind === "form" && view.form !== e.form && crumbs(view.form)[0] === e.form;

  // ---- data
  async function load() {
    try {
      const [i, c] = await Promise.all([invoke("info"), invoke("catalog")]);
      info = i;
      changesHidden = !!i.changes_hidden;
      cards = i.overview ?? DEFAULT_CARDS;
      guideHidden = !!i.guide_hidden;
      cat = JSON.parse(c);
      applySeed(await invoke("values"));
      loadError = "";
    } catch (e) {
      loadError = String(e);
    }
  }
  // The starting point: what the values shown (and saved) come from.
  function applySeed(r) {
    values = r.values;
    seed = r.seed;
    textEditable = new Set(r.text_editable);
    pending = {};
    saved = null;
  }
  async function useSeed(cmd, args) {
    try { applySeed(await invoke(cmd, args)); dialog = null; } catch (e) { dialog = { kind: "error", title: "Could not read it", text: String(e) }; }
  }
  function startFrom(cmd, args) {
    if (pendingList.length) dialog = { kind: "discard", cmd, args };
    else useSeed(cmd, args);
  }
  async function openCmo() {
    let path;
    try { path = await openFile({ title: "Start from an ASUS profile", defaultPath: info?.drive ? `${info.drive}\\` : undefined, filters: [{ name: "ASUS BIOS profile", extensions: ["CMO", "cmo"] }] }); }
    catch (e) { dialog = { kind: "error", text: String(e) }; return; }
    if (path) startFrom("seed_cmo", { path });
  }
  async function loadCatalogs() { try { catalogsList = await invoke("catalogues"); } catch (e) { catalogsList = []; } }
  async function rereadProfiles() {
    profilesReading = true;
    await loadProfiles();
    profilesReading = false;
  }
  async function chooseSnapDir() {
    let path;
    try { path = await openFile({ title: "Folder for snapshots", directory: true, defaultPath: info?.snapshot_dir }); }
    catch (e) { dialog = { kind: "error", text: String(e) }; return; }
    if (path) moveSnaps(path);
  }
  async function moveSnaps(path) {
    try {
      const d = await invoke("set_snapshot_dir", { path });
      info = { ...info, snapshot_dir: d, snapshot_custom: !!path };
      loadSnaps();
    } catch (e) { dialog = { kind: "error", title: "The snapshots were not moved", text: String(e) }; }
  }
  async function importCatalogue() {
    let path;
    try { path = await openFile({ title: "Import a settings catalogue", filters: [{ name: "BiosTuner settings catalogue", extensions: ["json"] }] }); }
    catch (e) { dialog = { kind: "error", text: String(e) }; return; }
    if (!path) return;
    try { dialog = { kind: "catimported", r: await invoke("catalogue_import", { path }) }; loadCatalogs(); }
    catch (e) { dialog = { kind: "error", title: "The catalogue was not imported", text: String(e) }; }
  }
  async function setGuide(hidden) {
    guideHidden = hidden;
    invoke("set_guide_hidden", { hidden }).catch(() => {});
  }
  async function loadDrives() { try { drivesList = await invoke("drives"); } catch (e) { drivesList = []; } }
  async function chooseDrive(d) {
    await invoke("set_drive", { drive: d || null });
    info = { ...info, drive: d || null };
    loadProfiles();
  }
  // A setting can be saved in a profile when its store is one of the profile's stores; an ASUS text field also needs
  // its number partner (then both change together).
  const profileStores = $derived(new Set(info?.profile_stores ?? []));
  const editable = (it) => profileStores.has(it.store) && it.kind !== "password" && (it.kind !== "string" || textEditable.has(it.id));
  const okLive = (l) => l && !l.note && l.samples > 0;
  const liveOk = $derived(okLive(live));
  // CPU footer: the peak since BiosTuner started (or since Reset), from the same samples as the card.
  $effect(() => {
    if (!okLive(live)) return;
    const k = live.core_mhz.reduce((b, m, i) => (m != null && (b < 0 || m > live.core_mhz[b]) ? i : b), -1);
    const p = peak ?? { w: 0, mhz: 0, core: null };
    const n = { w: Math.max(p.w, live.package_w ?? 0), mhz: p.mhz, core: p.core };
    if (k >= 0 && live.core_mhz[k] > p.mhz) { n.mhz = live.core_mhz[k]; n.core = k; }
    if (n.w !== p.w || n.mhz !== p.mhz) peak = n;
  });
  // Rated maximum boost clock (AMD's specification, MHz) of the Ryzen 9000 desktop CPUs, for the PBO footer.
  const RATED_BOOST = { "9950X3D": 5700, "9950X": 5700, "9900X3D": 5500, "9900X": 5600, "9800X3D": 5200, "9700X": 5500, "9600X": 5400, "9600": 5200 };
  const ratedBoost = $derived.by(() => {
    const m = /Ryzen \d+ (\d{4}X?3?D?)\b/.exec(info?.system?.cpu ?? "");
    return m ? RATED_BOOST[m[1]] ?? null : null;
  });
  // The active boost override: AMD Overclocking's when its control is not Disabled, signed by Positive/Negative.
  const boostOverride = $derived.by(() => {
    const ctl = aod("CPU Boost Clock Override"), mhz = aod("Max CPU Boost Clock Override(+)");
    const c = ctl ? getv(ctl.id) : undefined, v = mhz ? getv(mhz.id) ?? 0 : 0;
    return c === 1 ? v : c === 2 ? -v : 0;
  });
  async function loadFooterData() {
    invoke("fw_releases").then((r) => {
      const v = (x) => Number(x.version) || 0;
      asusNewest = r?.length ? r.reduce((a, b) => (v(b) > v(a) ? b : a)) : null;
    }).catch(() => (asusNewest = null));
  }
  async function loadLastDiff() {
    const s = snaps?.[0];
    if (!s) { lastDiff = null; return; }
    try { lastDiff = { name: s.name, n: (await invoke("snapshot_diff", { name: s.name })).length }; } catch { lastDiff = null; }
  }
  const lastSnap = $derived(snaps?.[0]);
  const busiest = $derived.by(() => {
    if (!okLive(live)) return null;
    let k = -1;
    live.core_mhz.forEach((m, i) => { if (m != null && (k < 0 || m > live.core_mhz[k])) k = i; });
    return k < 0 ? null : { core: k, mhz: live.core_mhz[k] };
  });
  const coresW = $derived(okLive(live) ? live.core_w.reduce((a, w) => a + (w ?? 0), 0) : null);
  async function loadSnaps() { try { snaps = await invoke("snapshots"); loadLastDiff(); } catch (e) { dialog = { kind: "error", text: String(e) }; } }
  async function loadProfiles() { try { profiles = await invoke("profiles"); } catch (e) { dialog = { kind: "error", text: String(e) }; } }

  onMount(() => {
    // The overview is drawn once the snapshots and profiles are read too, so no card changes size when they arrive.
    load().then(() => Promise.all([loadSnaps(), loadProfiles()])).then(() => { ready = true; loadLastDiff(); });
    loadFooterData();
    invoke("live_now").then((l) => (live = l)).catch(() => {});
    let unLive;
    listen("live", (e) => (live = e.payload)).then((u) => (unLive = u));
    win.isMaximized().then((m) => (maximized = m));
    let un;
    win.onResized(async () => (maximized = await win.isMaximized())).then((u) => (un = u));
    const key = (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") { e.preventDefault(); searchEl?.focus(); }
      if (e.key === "Escape" && dialog) dialog = null;
    };
    window.addEventListener("keydown", key);
    return () => { un?.(); unLive?.(); window.removeEventListener("keydown", key); };
  });

  // ---- changes
  function setPending(id, v) {
    const item = byId[id];
    const p = { ...pending };
    // Two questions can share a field (the same option on two pages): keep one pending change per field.
    for (const k of Object.keys(p)) {
      const o = byId[k];
      if (k !== id && o.store === item.store && o.offset === item.offset) delete p[k];
    }
    const now = typeof v === "string" ? values.texts[id] : values.numbers[id];
    if (v === undefined || v === now) delete p[id];
    else p[id] = v;
    pending = p;
    saved = null;
  }
  const pendingList = $derived(Object.entries(pending).map(([id, v]) => ({ item: byId[id], to: v, from: typeof v === "string" ? values.texts[id] : values.numbers[id] })).filter((x) => x.item));

  function openSave() {
    if (!info?.drive) {
      dialog = { kind: "error", title: "Choose a drive first", text: "No drive set. Settings › Drive for profiles and BIOS files." };
      return;
    }
    saveName = seed?.kind === "cmo" ? seed.label.replace(/\.cmo$/i, "").slice(0, 14) : "";
    saveReplace = false;
    dialog = { kind: "save" };
  }
  const nameOk = $derived(/^[A-Za-z0-9_-]{1,14}$/.test(saveName.trim()));
  async function doSave() {
    const edits = pendingList.map((p) => (typeof p.to === "string" ? { id: p.item.id, text: p.to } : { id: p.item.id, value: p.to }));
    busy = "Writing…";
    try {
      const w = await invoke("write_cmo", { name: saveName.trim(), edits, replace: saveReplace });
      // The saved file is the new starting point: the changes are in it now.
      applySeed(await invoke("seed_cmo", { path: w.path }));
      saved = w;
      dialog = null;
      changesHidden = false;
      loadProfiles();
    } catch (e) {
      dialog = { kind: "error", title: "The profile was not written", text: String(e) };
    }
    busy = "";
  }
  // Puts Ai Tweaker's stored Curve Optimizer (what applies while AMD Overclocking's is Disable) into AMD
  // Overclocking's per-core values, so the one menu holds it.
  function copyAiTweaker(perCore) {
    const ai = coOf("VARSTORE_OCMR_SETTINGS_NAME");
    if (!ai) return;
    const signs = perCore.filter((i) => i.id.includes("-sign-")), mags = perCore.filter((i) => i.id.includes("-magnitude-"));
    ai.vals.forEach((v, k) => {
      if (!signs[k] || !mags[k] || v === undefined) return;
      // The sign as Ai Tweaker stores it (a magnitude of 0 keeps its sign), so equal values make no change.
      const s = ai.mode === 2 ? getv(field("VARSTORE_OCMR_SETTINGS_NAME", `AodPerCoreCurveOptimizerSign[${k}]`)?.id) : v < 0 ? 1 : 0;
      setPending(signs[k].id, s ?? (v < 0 ? 1 : 0));
      setPending(mags[k].id, Math.abs(v));
    });
    const mode = field("AodSetupRpl", "AodCurveOptimizer");
    if (mode && getv(mode.id) !== 2) setPending(mode.id, 2);
  }
  function toggleChanges() {
    changesHidden = !changesHidden;
    invoke("set_changes_hidden", { hidden: changesHidden }).catch(() => {});
  }
  async function takeSnap() {
    try { await invoke("snapshot_take", { reason: "taken by hand" }); loadSnaps(); } catch (e) { dialog = { kind: "error", text: String(e) }; }
  }
  async function compareSnap(name) {
    if (snapDiff[name]) { const d = { ...snapDiff }; delete d[name]; snapDiff = d; return; }
    try { snapDiff = { ...snapDiff, [name]: await invoke("snapshot_diff", { name }) }; } catch (e) { dialog = { kind: "error", text: String(e) }; }
  }

  // ---- overview facts (AMD Overclocking)
  function aod(prompt) {
    return (cat?.items ?? []).find((i) => i.store === "AodSetupRpl" && i.prompt === prompt && !vis(i).hidden) ?? (cat?.items ?? []).find((i) => i.store === "AodSetupRpl" && i.prompt === prompt);
  }
  function fact(prompt) {
    const it = aod(prompt);
    return it ? { item: it, text: labelOf(it, getv(it.id)), pend: it.id in pending } : { text: "–" };
  }
  const byField = $derived(cat ? Object.fromEntries(cat.items.filter((i) => i.field).map((i) => [`${i.store}/${i.field}`, i])) : {});
  const field = (store, f) => byField[`${store}/${f}`];
  // A store's Curve Optimizer as 16 signed offsets (stored values with the changes not written yet), or null when its
  // mode is Disable/Auto. Ai Tweaker and AMD Overclocking use the same field names.
  function coOf(store) {
    const val = (f) => { const it = field(store, f); return it ? getv(it.id) : undefined; };
    const signed = (s, m) => (s === undefined || m === undefined ? undefined : s === 1 ? -m : m);
    const mode = val("AodCurveOptimizer");
    if (!mode) return null;
    const vals = Array.from({ length: 16 }, (_, k) =>
      mode === 1 ? signed(val("AodAllCoreCurveOptimizerSign"), val("AodAllCoreCurveOptimizerMagnitude"))
      : mode === 2 ? signed(val(`AodPerCoreCurveOptimizerSign[${k}]`), val(`AodPerCoreCurveOptimizerMagnitude[${k}]`))
      : signed(val(`AodPerCcdCurveOptimizerSign[${k >> 3}]`), val(`AodPerCcdCurveOptimizerMagnitude[${k >> 3}]`)));
    return { mode, vals, label: ["", "All Cores", "Per Core", "Per CCD"][mode] ?? String(mode) };
  }
  const coAod = $derived(cat ? coOf("AodSetupRpl") : null);
  const coAi = $derived(cat ? coOf("VARSTORE_OCMR_SETTINGS_NAME") : null);
  const coUsed = $derived(coAod ? { ...coAod, src: "AMD Overclocking" } : coAi ? { ...coAi, src: "Ai Tweaker" } : null);
  const coPending = $derived(cat ? ["AodCurveOptimizer", "AodAllCoreCurveOptimizerSign", "AodAllCoreCurveOptimizerMagnitude"].concat(Array.from({ length: 16 }, (_, k) => [`AodPerCoreCurveOptimizerSign[${k}]`, `AodPerCoreCurveOptimizerMagnitude[${k}]`]).flat()).some((f) => field("AodSetupRpl", f)?.id in pending) : false);
  const coMax = $derived(Math.max(30, ...(coUsed?.vals ?? []).filter((v) => v !== undefined).map((v) => Math.abs(v))));

  // ---- search
  const results = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!cat || q.length < 2) return [];
    return cat.items
      .filter((i) => (showHidden || !vis(i).hidden) && (i.prompt.toLowerCase().includes(q) || (i.help ?? "").toLowerCase().includes(q)))
      .sort((a, b) => !editable(a) - !editable(b) || a.prompt.toLowerCase().indexOf(q) - b.prompt.toLowerCase().indexOf(q))
      .slice(0, 200);
  });

  function rowsOf(fid) {
    return shownItems(fid).filter((i) => filter === "all" || (filter === "pending" ? i.id in pending : i.default != null && getv(i.id) !== undefined && getv(i.id) !== i.default));
  }
  // "1,400" (mV) -> "1.400"; anything else as it is.
  const mv = (t) => (/^[\d,]+$/.test(t ?? "") ? (Number(t.replace(/,/g, "")) / 1000).toFixed(3) : t);
  const mtUnit = (t) => (/^\d+ MTs$/.test(t ?? "") ? "MT/s" : "");
  const cap1 = (t) => (t ? t[0].toUpperCase() + t.slice(1) : t);
  const fmtSigned = (v) => (v > 0 ? `+${v}` : v < 0 ? `−${-v}` : "0");
  const fmtDay = (t) => new Date(t * 1000).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });
  function biosDate(d) {
    const m = /^(\d{2})\/(\d{2})\/(\d{4})$/.exec(d ?? "");
    return m ? new Date(Number(m[3]), Number(m[1]) - 1, Number(m[2])).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" }) : d ?? "";
  }
</script>

<div class="frame">
  <header class="titlebar" data-tauri-drag-region>
    <div class="app" data-tauri-drag-region>
      <img src="/logo.svg" width="16" height="16" alt="" />
      <span data-tauri-drag-region>BiosTuner</span>
    </div>
    <div class="center" data-tauri-drag-region>
      <label class="search">
        <Icon name="search" size={14} />
        <input bind:this={searchEl} bind:value={query} placeholder="Search settings" spellcheck="false" />
        {#if query}<button class="clear" aria-label="Clear the search" onclick={() => (query = "")}><Icon name="x" size={12} /></button>{:else}<span class="kbd">Ctrl F</span>{/if}
      </label>
    </div>
    <div class="right">
      <button class="tbtn seedchip" onclick={() => (dialog = { kind: "seed" })} title="Source of the values shown and saved."><Icon name="file" size={14} /><span class="seedlabel">{seed?.label ?? "…"}</span></button>
      <button class="tbtn write" disabled={!seed || !!busy || !!info?.nvram_error} onclick={openSave} title="Writes all settings with the changes to {info?.drive ?? 'the drive'}\NAME.CMO.">
        <Icon name="check" size={14} />{busy || (pendingList.length ? `Save .CMO · ${pendingList.length}` : "Save .CMO")}
      </button>
      <button class="tbtn" class:on={!changesHidden} aria-label={changesHidden ? "Show the changes" : "Hide the changes"} title={changesHidden ? "Show the changes" : "Hide the changes"} onclick={toggleChanges}>
        <Icon name="panel" size={16} />{#if changesHidden && pendingList.length}<b class="n">{pendingList.length}</b>{/if}
      </button>
      <div class="caps">
      <button aria-label="Minimise" onclick={() => win.minimize()}><Icon name="min" /></button>
      <button aria-label={maximized ? "Restore" : "Maximise"} onclick={() => win.toggleMaximize()}><Icon name={maximized ? "restore" : "max"} /></button>
      <button aria-label="Close" class="close" onclick={() => win.close()}><Icon name="close" /></button>
      </div>
    </div>
  </header>

  <div class="body" class:nochanges={changesHidden}>
    <!-- Sidebar: the BIOS's menus -->
    <aside class="side">
      {#each nav as sec}
        {#if sec.title}<div class="sechead">{sec.title}</div>{/if}
        {#each sec.entries as e}
          {@const open = e.form && expanded[e.form]}
          <div class="navrow" class:on={isOn(e)} class:inpath={inPath(e)}>
            <button class="navbtn" onclick={() => go(e.kind ? { kind: e.kind } : { kind: "form", form: e.form })}>
              <Icon name={e.icon} size={16} />
              <span class="lbl" title={e.label}>{e.label}</span>
              {#if e.ro}<span class="ro" title="Shown only"><Icon name="lock" size={12} /></span>{/if}
              {#if e.form && cat && pendingUnder(e.form)}<b class="n">{pendingUnder(e.form)}</b>{/if}
              {#if e.kind === "overview" && pendingList.length}<b class="n">{pendingList.length}</b>{/if}
            </button>
            {#if e.form && cat && childForms(e.form).length}
              <button class="twist" class:open aria-label={open ? "Collapse" : "Expand"} onclick={() => (expanded[e.form] = !open)}><Icon name="chevron" size={12} /></button>
            {/if}
          </div>
          {#if open && cat}
            {#snippet branch(fid, depth)}
              {#each childForms(fid) as k}
                {@const kopen = expanded[k]}
                <div class="navrow sub" class:on={view.kind === "form" && view.form === k} class:inpath={view.kind === "form" && view.form !== k && crumbs(view.form).includes(k)} style="--d:{depth}">
                  <button class="navbtn" onclick={() => go({ kind: "form", form: k })}>
                    <span class="lbl" title={forms[k].title}>{forms[k].title}</span>
                    {#if pendingUnder(k)}<b class="n">{pendingUnder(k)}</b>{/if}
                  </button>
                  {#if childForms(k).length && depth < 3}
                    <button class="twist" class:open={kopen} aria-label={kopen ? "Collapse" : "Expand"} onclick={() => (expanded[k] = !kopen)}><Icon name="chevron" size={12} /></button>
                  {/if}
                </div>
                {#if kopen && depth < 3}{@render branch(k, depth + 1)}{/if}
              {/each}
            {/snippet}
            {@render branch(e.form, 1)}
          {/if}
        {/each}
      {/each}
    </aside>

    <!-- Content -->
    <main>
      {#if loadError}
        <div class="banner bad"><Icon name="warn" /><div><b>BiosTuner could not read the BIOS settings.</b><div class="muted">{loadError}</div></div></div>
      {:else if !cat || (!ready && view.kind === "overview" && query.trim().length < 2)}
        <div class="loading muted">Reading the BIOS settings…</div>
      {:else if query.trim().length >= 2}
        <div class="page">
          <div class="pagehead"><div><h1>Search</h1><div class="sub">{results.length}{results.length === 200 ? "+" : ""} settings match “{query.trim()}”</div></div>
            <label class="toggle"><input type="checkbox" bind:checked={showHidden} /><span>Include hidden settings</span></label></div>
          {#if results.length}
            <div class="list">
              {#each results as it (it.id)}
                <Setting item={it} value={it.kind === "string" ? values.texts[it.id] : values.numbers[it.id]} pending={pending[it.id]} get={getv} greyed={vis(it).greyed} locked={!editable(it)} onchange={setPending} query={query.trim()} path={pathText(it)} onpath={() => go({ kind: "form", form: it.form })} />
              {/each}
            </div>
          {:else}<div class="emptybox">No setting matches.</div>{/if}
        </div>

      {:else if view.kind === "overview"}
        <div class="page overview">
          <div class="pagehead"><div><h1>Overview</h1><div class="sub">{info?.system?.vendor} {info?.system?.board}</div></div>
</div>
          {#if info && !info.bios_matches}
            <div class="banner warn"><Icon name="warn" /><div><b>BIOS {info.system.bios} installed, catalogue {info.catalogue_bios}. .CMO writing disabled.</b></div></div>
          {/if}
          {#if info?.nvram_error}
            <div class="banner bad"><Icon name="warn" /><div><b>Firmware variables not readable: {info.nvram_error}</b></div></div>
          {/if}
          {#if !guideHidden}
            <section class="guide" aria-label="How BiosTuner works">
              <div class="gstep"><span class="gn">1</span><div><b>Source</b><span><button class="link" onclick={() => (dialog = { kind: "seed" })}>{seed?.label ?? "…"}</button></span></div></div>
              <div class="gstep"><span class="gn">2</span><div><b>Change</b><span>menus or Ctrl F</span></div></div>
              <div class="gstep"><span class="gn">3</span><div><b>Save .CMO</b><span>to {info?.drive ?? "the drive"}</span></div></div>
              <div class="gstep"><span class="gn">4</span><div><b>BIOS</b><span>Tool › ASUS User Profile › Load from USB</span></div></div>
              <button class="iconbtn cclose gclose" title="Hide (Settings brings it back)" aria-label="Hide the guide" onclick={() => setGuide(true)}><Icon name="x" size={12} /></button>
            </section>
          {/if}
          <div class="grid" bind:this={gridEl} use:gridWatch style="--rowh:{rowH ? `${rowH}px` : 'auto'}; --cols:{gridCols}">
            {#each cards as id (id)}
              {@const fid = id.startsWith("form:") ? id.slice(5) : null}
              {#if CARDS[id] || (fid && forms[fid])}
              <div class="cell" class:span2={WIDE.has(id) && gridCols > 1} class:dragging={dragId === id} class:dropbefore={dropAt?.id === id && !dropAt.after} class:dropafter={dropAt?.id === id && dropAt.after} data-fixed={!VARIABLE(id)}
                role="listitem" data-card={id}>
              <section class="card copyhost">
                <span class="grip"><Icon name="grip" size={12} /></span>
                <!-- Title row: icon, title, Open on the right edge. Body and footer start under the title text. -->
                <h3 title="Drag to move" onpointerdown={(e) => cardDown(e, id)} onpointermove={cardMove} onpointerup={cardUp} onpointercancel={cardUp}>
                  {#if id === "bios"}<Icon name="chip" size={14} />BIOS
                  {:else if id === "cpu"}<Icon name="monitor" size={14} />CPU <span class="src" title="Windows performance counters: RAPL energy, actual frequency. 1 s interval.">Windows</span>
                  {:else if id === "pbo"}<Icon name="bolt" size={14} />PBO
                  {:else if id === "co"}<Icon name="sliders" size={14} />Curve Optimizer <span class="src">stored in the BIOS</span>
                  {:else if id === "memory"}<Icon name="memory" size={14} />Memory
                  {:else if id === "snapshots"}<Icon name="history" size={14} />Snapshots
                  {:else if id === "profiles"}<Icon name="bookmark" size={14} />Profiles
                  {:else}<Icon name="pinned" size={14} /><span class="ctitle" title={forms[fid].title}>{forms[fid].title}</span>{/if}
                  <span class="hgap"></span>
                  {#if id === "pbo"}<button class="link" onclick={() => go({ kind: "form", form: "aod/0x104" })}>Open</button>
                  {:else if id === "co"}<button class="link" onclick={() => go({ kind: "form", form: field("AodSetupRpl", "AodCurveOptimizer")?.form ?? "aod/0x104" })}>Open</button>
                  {:else if id === "memory"}<button class="link" onclick={() => go({ kind: "form", form: "aod/0x103" })}>Open</button>
                  {:else if id === "snapshots"}<button class="link" onclick={() => go({ kind: "snapshots" })}>Open</button>
                  {:else if id === "profiles"}<button class="link" onclick={() => go({ kind: "profiles" })}>Open</button>
                  {:else if fid}<button class="link" onclick={() => go({ kind: "form", form: fid })}>Open</button>{/if}
                </h3>
                <button class="iconbtn cclose cremove" title="Remove from the overview" aria-label="Remove {CARDS[id] ?? forms[fid]?.title} from the overview" onclick={() => saveCards(cards.filter((c) => c !== id))}><Icon name="x" size={12} /></button>

                <div class="cbody">
                {#if id === "bios"}
                  <div class="hl"><div class="lbl">Installed</div><div class="big">{info?.system?.bios ?? "–"} <small>{biosDate(info?.system?.bios_date)}</small></div></div>
                  <div class="kv">
                    <span>Values from</span><span title={seed?.path ?? ""}>{seed?.label ?? "–"}</span>
                    <span>Profiles go to</span><span class:badc={!info?.drive}>{info?.drive ? `${info.drive}\\` : "no drive set"}</span>
                    <span>Catalogue</span><span title={info?.catalogue_source}>{info?.catalogue_bios ?? "–"} · {info?.catalogue_source === "built in" ? "built in" : "imported"}</span>
                  </div>
                {:else if id === "cpu"}
                  <div class="hl"><div class="lbl">CPU power</div><div class="big">{liveOk ? live.package_w?.toFixed(1) : "–"} W <small>package</small></div></div>
                  <div class="kv">
                    <span>Cores</span><span>{liveOk ? `${coresW?.toFixed(1)} W` : "–"}</span>
                    <span>Fastest</span><span>{liveOk && busiest ? `${(busiest.mhz / 1000).toFixed(2)} GHz · core ${busiest.core}` : "–"}</span>
                    <span>Load</span><span>{liveOk ? `${live.utility_pct?.toFixed(1)} %` : "–"}</span>
                    <span title="% Performance Limit. Below 100: clocks held by a power, thermal or current limit.">Performance limit</span><span>{!liveOk || live.perf_limit_pct == null ? "–" : live.perf_limit_pct >= 100 ? "none" : `${live.perf_limit_pct.toFixed(0)} %`}</span>
                  </div>
                {:else if id === "pbo"}
                  {@const pbo = fact("Precision Boost Overdrive")}
                  {@const lim = [fact("PPT Limit [mW]"), fact("TDC Limit [mA]"), fact("EDC Limit [mA]")]}
                  <div class="hl"><div class="lbl">Precision Boost Overdrive</div><div class="big" class:pend={pbo.pend}>{pbo.text}</div></div>
                  <div class="kv">
                    {#if lim.every((f) => f.text === lim[0].text)}<span>PPT · TDC · EDC</span><span class:pend={lim.some((f) => f.pend)}>{lim[0].text}</span>
                    {:else}{#each [["PPT", 0], ["TDC", 1], ["EDC", 2]] as [l, k]}<span>{l}</span><span class:pend={lim[k].pend}>{lim[k].text}</span>{/each}{/if}
                    {#each [["Precision Boost Overdrive Scalar", "Scalar"], ["Platform Thermal Throttle Limit", "Thermal limit"]] as [p, l]}
                      {@const f = fact(p)}
                      <span>{l}</span><span class:pend={f.pend}>{l === "Thermal limit" && getv(aod("Platform Thermal Throttle Ctrl")?.id) === 0 ? "Auto" : f.text}{l === "Thermal limit" && getv(aod("Platform Thermal Throttle Ctrl")?.id) === 1 ? " °C" : ""}</span>
                    {/each}
                    <span>Boost override</span><span>{boostOverride > 0 ? `+${boostOverride}` : boostOverride} MHz</span>
                  </div>
                {:else if id === "co"}
                  {#if coUsed}
                    <div class="bars" class:pend={coPending}>
                      {#each coUsed.vals as v, i}
                        <div class="barcol" title="Core {i}: {v ?? '?'}">
                          <div class="bartrack">{#if v}<i class:neg={v < 0} style="height:{(Math.abs(v) / coMax) * 50}%; {v < 0 ? 'top:50%' : 'bottom:50%'}"></i>{/if}<span class="zero"></span></div>
                          <span class="bv mono" class:neg={v < 0} class:posv={v > 0}>{v === undefined ? "?" : v > 0 ? `+${v}` : v}</span>
                          <span class="bi">{i}</span>
                        </div>
                      {/each}
                    </div>
                  {:else}<div class="hl"><div class="lbl">Curve Optimizer</div><div class="big">Disabled</div></div>{/if}
                {:else if id === "memory"}
                  {@const sp = fact("Memory Target Speed")}
                  <div class="hl"><div class="lbl">Memory speed</div><div class="big" class:pend={sp.pend}>{sp.text.replace(/ MTs$/, "")} <small>{mtUnit(sp.text)}</small></div></div>
                  <div class="kv">
                    {#each [["Infinity Fabric Frequency and Dividers", "FCLK"], ["UCLK DIV1 MODE", "UCLK"]] as [p, l]}
                      {@const f = fact(p)}<span>{l}</span><span class:pend={f.pend}>{f.text}</span>
                    {/each}
                    {#if true}{@const vdd = [fact("DIMM VDD Adjust"), fact("DIMM VDDQ Adjust")]}<span>VDD · VDDQ</span><span class:pend={vdd[0].pend || vdd[1].pend}>{mv(vdd[0].text)} · {mv(vdd[1].text)} V</span>{/if}
                    <span>Timings</span><span class="mono">{["Tcl", "Trcd Rd", "Trp", "Tras"].map((p) => fact(p).text).join("-")}</span>
                  </div>
                {:else if id === "snapshots"}
                  <div class="hl"><div class="lbl">Last snapshot</div><div class="big">{lastSnap ? fmtAgo(lastSnap.time) : "None"}</div>{#if lastSnap}<div class="cap">{cap1(lastSnap.reason)}</div>{/if}</div>
                  {#if lastSnap}<div class="kv"><span>Taken</span><span>{fmtTime(lastSnap.time)}</span><span>Kept</span><span>{snaps.length}</span></div>{/if}
                {:else if id === "profiles"}
                  {@const act = seed?.kind === "cmo" ? profiles?.find((p) => p.path === seed.path) : null}
                  {@const head = act ?? profiles?.[0]}
                  {#if head}
                    <div class="hl"><div class="lbl">{act ? "Active" : "Newest"}</div><div class="big">{head.name}.CMO</div><div class="cap">{head.place === "drive" ? info?.drive : "BiosTunerData"} · {fmtTime(head.modified)}</div></div>
                    {@const fl = fitList("profiles", profiles.filter((p) => p !== head))}
                    <div class="fill kv kvfit" data-fill="profiles">{#each fl.shown as p (p.path)}<button class="pitem fline" onclick={() => startFrom("seed_cmo", { path: p.path })} title="Start from {p.name}.CMO"><span>{p.name}</span><span>{p.place === "drive" ? info?.drive : "saved"} · {fmtDay(p.modified)}</span></button>{/each}
                      {#if fl.more}<button class="pitem fline muted" onclick={() => go({ kind: "profiles" })}><span>+{fl.more} more</span><span></span></button>{/if}</div>
                  {:else}<div class="hl"><div class="lbl">Profiles</div><div class="big">None</div><div class="cap">No .CMO files on {info?.drive ?? "the drive"}.</div></div>{/if}
                {:else}
                  {@const rows = pinnedRows(fid)}
                  {@const nd = notDefault(fid)}
                  <div class="hl"><div class="lbl">Not default</div><div class="big">{nd} <small>of {countShown(fid)}</small></div></div>
                  {#if rows.length}
                    {@const fl = fitList(id, rows)}
                    <div class="fill kv kvfit" data-fill={id}>
                      {#each fl.shown as it (it.id)}
                        <span class="fline" title={promptOf(it)}>{promptOf(it)}</span><span class:pend={it.id in pending}>{it.kind === "string" ? values.texts[it.id] : labelOf(it, getv(it.id))}</span>
                      {/each}
                      {#if fl.more}<button class="link fline" onclick={() => go({ kind: "form", form: fid })}>+{fl.more} more</button><span></span>{/if}
                    </div>
                  {/if}
                {/if}
                </div>

                <!-- Footer (one line): what to act on, or what to look up otherwise. -->
                <div class="cardfoot">
                  {#if id === "bios"}
                    {#if asusNewest === undefined}<span>ASUS list: reading</span>
                    {:else if asusNewest === null}<span>ASUS list not readable</span>
                    {:else if Number(asusNewest.version) > Number(info?.system?.bios)}<span title="Newer BIOS on ASUS">Newer: <b>{asusNewest.version}</b>{asusNewest.release ? "" : " beta"}</span><button class="link act" onclick={() => go({ kind: "firmware" })}>Update</button>
                    {:else}<span>Newest on ASUS: <b>{asusNewest.version}</b></span>{/if}
                  {:else if id === "cpu"}
                    <span title={peak?.core != null ? `Clock peak on core ${peak.core}` : ""}>Peak <b>{peak ? `${peak.w.toFixed(1)} W` : "–"}</b> · <b>{peak?.mhz ? `${(peak.mhz / 1000).toFixed(2)} GHz` : "–"}</b></span><button class="link act" onclick={() => (peak = null)}>Reset</button>
                  {:else if id === "pbo"}
                    {#if ratedBoost}<span title="Rated {(ratedBoost / 1000).toFixed(2)} GHz {boostOverride >= 0 ? '+' : '−'} {Math.abs(boostOverride)} MHz override">Max boost <b>{((ratedBoost + boostOverride) / 1000).toFixed(2)} GHz</b> · rated {(ratedBoost / 1000).toFixed(2)}</span>
                    {:else}<span>Boost override <b>{boostOverride > 0 ? "+" : ""}{boostOverride} MHz</b></span>{/if}
                  {:else if id === "co"}
                    {#if coUsed}
                      {@const vs = coUsed.vals.filter((v) => v !== undefined)}
                      <span>Active: <b>{coUsed.src}</b>, {coUsed.label} · mean <b>{fmtSigned(Math.round(vs.reduce((a, v) => a + v, 0) / Math.max(1, vs.length)))}</b> · range <b>{fmtSigned(Math.min(...vs))}…{fmtSigned(Math.max(...vs))}</b></span>
                    {:else}<span>Disabled in AMD Overclocking and Ai Tweaker.</span>{/if}
                  {:else if id === "memory"}
                    {@const tuner = field("VARSTORE_OCMR_SETTINGS_NAME", "AiOcTuner")}
                    <span><b>{tuner ? labelOf(tuner, getv(tuner.id)) : "–"}</b> · Ai Tweaker</span>
                  {:else if id === "snapshots"}
                    {#if lastDiff}<span title="Settings that differ between the last snapshot and the BIOS now"><b>{lastDiff.n}</b> differ from now</span><button class="link act" onclick={() => { go({ kind: "snapshots" }); compareSnap(lastDiff.name); }}>Compare</button>
                    {:else}<span>No snapshot to compare.</span><button class="link act" onclick={takeSnap}>Take a snapshot</button>{/if}
                  {:else if id === "profiles"}
                    {@const match = profiles?.find((p) => p.differs_from_bios === 0)}
                    {#if match}<span class="dot ok"></span><span>BIOS = <b>{match.name}.CMO</b></span>
                    {:else}<span class="dot warn"></span><span>BIOS matches no profile</span>{/if}
                    <button class="iconbtn sm act" title="Read {info?.drive ?? 'the drive'} again" aria-label="Read the profiles again" disabled={profilesReading} onclick={rereadProfiles}><Icon name="restart" size={12} /></button>
                  {:else}
                    <span><b>{notDefault(fid)}</b> not default · <b>{pendingUnder(fid)}</b> changing</span>
                  {/if}
                </div>
              </section>
              </div>
              {/if}
            {/each}
          </div>
          <button class="addcard" onclick={() => (dialog = { kind: "addcard" })}><Icon name="plus" size={14} />Add a card</button>
        </div>

      {:else if view.kind === "form"}
        {@const fid = view.form}
        {@const root = crumbs(fid)[0]}
        {@const perCore = (itemsOf[fid] ?? []).filter((i) => i.id.startsWith("aod/percore-"))}
        <div class="page">
          <nav class="crumbs">
            {#each crumbs(fid) as c, k}
              {#if k}<Icon name="chevron" size={10} />{/if}
              <button class:last={c === fid} onclick={() => go({ kind: "form", form: c })}>{forms[c].title}</button>
            {/each}
          </nav>
          <div class="pagehead">
            <div class="copyhost"><div class="titlerow"><h1>{forms[fid].title}</h1><Copy text={forms[fid].title} label="Copy “{forms[fid].title}”" /></div>
              <div class="sub">{#if ROOT_NOTES[fid]}{ROOT_NOTES[fid]} {/if}{countShown(fid)} settings.</div></div>
            <div class="tools">
              <button class="btn small pinbtn" class:on={pinned(fid)} title={pinned(fid) ? "Remove this page from the overview" : "Show this page as a card on the overview"} onclick={() => togglePin(fid)}><Icon name={pinned(fid) ? "pinned" : "pin"} size={13} />{pinned(fid) ? "Pinned" : "Pin to overview"}</button>
              <div class="seg small" role="radiogroup" aria-label="Show">
                {#each [["all", "All"], ["changed", "Not default"], ["pending", "Changing"]] as [k, l]}
                  <button role="radio" aria-checked={filter === k} class:on={filter === k} onclick={() => (filter = k)}>{l}</button>
                {/each}
              </div>
              <label class="toggle"><input type="checkbox" bind:checked={showHidden} /><span>Hidden settings</span></label>
            </div>
          </div>
          {#if childForms(fid).length}
            <div class="subforms">
              {#each childForms(fid) as k}
                <button class="subform" onclick={() => go({ kind: "form", form: k })}>
                  <Icon name="folder" size={16} />
                  <span class="grow"><span class="t">{forms[k].title}</span><span class="s">{countShown(k)} settings{#if pendingUnder(k)} · <span class="pendc">{pendingUnder(k)} changing</span>{/if}</span></span>
                  <Icon name="chevron" size={12} />
                </button>
              {/each}
            </div>
          {/if}
          {#if perCore.length && (showHidden || perCore.some((i) => !vis(i).hidden))}
            <div class="sect"><h2>Per core</h2><span class="muted small grow">Negative: lower voltage-frequency curve. Applies when Curve Optimizer = Per Core.</span>
              {#if coAi}<button class="btn small" title="Copies Ai Tweaker per-core values to AMD Overclocking and sets Curve Optimizer = Per Core." onclick={() => copyAiTweaker(perCore)}>Copy Ai Tweaker's values</button>{/if}</div>
            <CoreGrid signs={perCore.filter((i) => i.id.includes("-sign-"))} mags={perCore.filter((i) => i.id.includes("-magnitude-"))} values={values.numbers} {pending} ref={coAi?.vals ?? []} refLabel="Ai Tweaker" onchange={setPending} />
            <div class="sect"><h2>Settings</h2></div>
          {/if}
          {#if rowsOf(fid).filter((i) => !i.id.startsWith("aod/percore-")).length}
            <div class="list">
              {#each rowsOf(fid).filter((i) => !i.id.startsWith("aod/percore-")) as it (it.id)}
                <Setting item={it} value={it.kind === "string" ? values.texts[it.id] : values.numbers[it.id]} pending={pending[it.id]} get={getv} greyed={vis(it).greyed} locked={!editable(it)} onchange={setPending} />
              {/each}
            </div>
          {:else if !childForms(fid).length || filter !== "all"}
            <div class="emptybox">{filter === "all" ? "No settings on this page." : filter === "pending" ? "No changes on this page." : "Everything on this page is at its BIOS default."}</div>
          {/if}
        </div>

      {:else if view.kind === "firmware"}
        <Firmware {info} onrestart={(fw) => (dialog = { kind: "restart", fw })} onerror={(t) => (dialog = { kind: "error", text: t })} />

      {:else if view.kind === "profiles"}
        <div class="page">
          <div class="pagehead"><div><h1>Profiles</h1><div class="sub">.CMO profiles on {info?.drive ?? "the drive"} and in BiosTunerData\profiles. Load: Tool › ASUS User Profile › Load from USB.</div></div>
            <div class="tools"><button class="btn" disabled={profilesReading} onclick={rereadProfiles} title="Read {info?.drive ?? 'the drive'} and the saved profiles again"><Icon name="restart" size={14} />{profilesReading ? "Reading…" : "Read again"}</button>
              <button class="btn" onclick={openCmo}><Icon name="file" size={14} />Open a .CMO…</button>
              {#if info?.drive}<button class="btn" onclick={() => invoke("open_folder", { name: "drive" }).catch((e) => (dialog = { kind: "error", text: String(e) }))}><Icon name="folder" size={14} />Open {info.drive}</button>{/if}</div></div>
          {#if profiles?.length}
            <div class="list">
              {#each profiles as p (p.path)}
                {@const current = seed?.path === p.path}
                <div class="row">
                  <span class="rowicon"><Icon name="bookmark" /></span>
                  <div class="grow"><div class="t">{p.name} {#if current}<span class="chip info">values shown</span>{/if}</div>
                    <div class="s">{p.place === "drive" ? `on ${info?.drive}` : "saved in BiosTunerData"} · {fmtTime(p.modified)} · {(p.size / 1024).toFixed(1)} KB{p.readable ? "" : " · not readable"}{p.board && p.board !== "ROG-STRIX-X870-I-GAMING-WIFI" ? ` · saved on ${p.board}` : ""}</div></div>
                  <button class="btn" disabled={!p.readable || current} onclick={() => startFrom("seed_cmo", { path: p.path })}>Start from it</button>
                </div>
              {/each}
            </div>
          {:else}<div class="emptybox">No .CMO files on {info?.drive ?? "the drive"} or in BiosTunerData\profiles.</div>{/if}
        </div>

      {:else if view.kind === "snapshots"}
        <div class="page">
          <div class="pagehead"><div><h1>Snapshots</h1><div class="sub">Copies of every BIOS settings store as Windows read them. One is taken before a BIOS file goes to the drive, because an update resets the settings. Compare one with now, or start from it and save it as a .CMO.</div></div>
            <button class="btn" onclick={takeSnap}><Icon name="plus" size={14} />Take a snapshot</button></div>
          <div class="folderline"><Icon name="folder" size={13} /><span class="mono grow" title={info?.snapshot_dir}>{info?.snapshot_dir ?? "–"}</span><button class="link" onclick={chooseSnapDir}>Change…</button><button class="link" onclick={() => invoke("open_folder", { name: "snapshots" }).catch((e) => (dialog = { kind: "error", text: String(e) }))}>Open</button></div>
          {#if snaps?.length}
            <div class="list">
              {#each snaps as s (s.name)}
                <div class="row">
                  <span class="rowicon"><Icon name="history" /></span>
                  <div class="grow"><div class="t">{fmtTime(s.time)} <span class="muted small">{fmtAgo(s.time)}</span></div><div class="s">{s.reason} · BIOS {s.bios} · {s.stores.length} stores</div></div>
                  <button class="btn" onclick={() => compareSnap(s.name)}><Icon name="compare" size={14} />{snapDiff[s.name] ? "Hide" : "Compare"}</button>
                  <button class="btn" onclick={() => startFrom("seed_snapshot", { name: s.name })}>Start from it</button>
                  <button class="iconbtn" title="Delete" aria-label="Delete snapshot" onclick={() => (dialog = { kind: "delsnap", name: s.name })}><Icon name="trash" size={14} /></button>
                </div>
                {#if snapDiff[s.name]}
                  <div class="diff">
                    {#if snapDiff[s.name].length === 0}<div class="muted">The same as now.</div>{/if}
                    {#each snapDiff[s.name].slice(0, 100) as [id, a, b]}
                      {@const it = byId[id]}
                      {#if it}<div class="drow"><span class="grow">{promptOf(it)} <span class="muted small">{pathText(it)}</span></span><span class="mono">{labelOf(it, a)}</span><Icon name="chevron" size={10} /><span class="mono">{labelOf(it, b)}</span>{#if !editable(it)}<span class="lockicon" title="Not part of a profile"><Icon name="lock" size={11} /></span>{/if}</div>{/if}
                    {/each}
                  </div>
                {/if}
              {/each}
            </div>
          {:else}<div class="emptybox">No snapshots.</div>{/if}
        </div>

      {:else if view.kind === "settings"}
        <div class="page">
          <div class="pagehead"><div><h1>Settings</h1></div></div>
          <div class="list">
            <div class="row"><div class="grow"><div class="t">Drive for profiles and BIOS files</div>
              <div class="s">FAT32 only: the BIOS reads .CMO and .CAP files from FAT32.</div></div>
              <select class="input drivesel" aria-label="Drive for profiles and BIOS files" value={info?.drive ?? ""} onchange={(e) => chooseDrive(e.currentTarget.value)}>
                <option value="">none</option>
                {#if info?.drive && !(drivesList ?? []).some((d) => d.letter === info.drive)}<option value={info.drive}>{info.drive} (not present)</option>{/if}
                {#each drivesList ?? [] as d (d.letter)}<option value={d.letter}>{d.letter}{d.label ? ` ${d.label}` : ""} · {d.fs || "?"} · {d.kind}{d.size ? ` · ${(d.size / 1e9).toFixed(1)} GB` : ""}</option>{/each}
              </select></div>
            {#if info?.drive}{@const dd = (drivesList ?? []).find((d) => d.letter === info.drive)}{#if dd && dd.fs !== "FAT32"}<div class="row"><div class="grow"><div class="s badc">{info.drive} is {dd.fs || "unreadable"}: the BIOS reads FAT32.</div></div></div>{/if}{/if}
            <div class="row"><div class="grow"><div class="t">Snapshots folder</div><div class="s">Existing snapshots are moved. <span class="mono">{info?.snapshot_dir}</span></div></div>
              {#if info?.snapshot_custom}<button class="btn" onclick={() => moveSnaps(null)} title="Move the snapshots back to BiosTunerData\snapshots">Default</button>{/if}
              <button class="btn" onclick={chooseSnapDir}><Icon name="folder" size={14} />Change…</button></div>
            <div class="row"><div class="grow"><div class="t">Settings catalogue</div>
              <div class="s">In use: BIOS {info?.catalogue_bios}, {info?.catalogue_source === "built in" ? "built in" : info?.catalogue_source}{info?.catalogue_template ? ", with a profile template" : ", no profile template"}. {cat.items.length} settings in {cat.forms.length} pages.</div>
              {#if catalogsList?.length}<div class="s">Available: {catalogsList.map((c) => `BIOS ${c.bios} (${c.source === "built in" ? "built in" : "imported"})`).join(", ")}</div>{/if}</div>
              <button class="btn" onclick={importCatalogue}><Icon name="upload" size={14} />Import…</button></div>
            <div class="row"><div class="grow"><div class="t">How-it-works strip on the overview</div></div>
              <label class="toggle"><input type="checkbox" checked={!guideHidden} onchange={(e) => setGuide(!e.currentTarget.checked)} aria-label="Show the how-it-works strip" /><span>Show</span></label></div>
            <div class="row"><div class="grow"><div class="t">Data folder</div><div class="s mono">{info?.data_dir}</div></div><button class="btn" onclick={() => invoke("open_folder", { name: "" })}><Icon name="folder" size={14} />Open</button></div>
          </div>
        </div>
      {/if}
    </main>

    <!-- Changes -->
    {#if !changesHidden}
    <aside class="changes">
      <div class="chead"><h2>Changes</h2>{#if pendingList.length}<b class="n">{pendingList.length}</b>{/if}</div>
      {#if saved}
        <div class="result"><Icon name="check" /><div><b>Saved {saved.path}</b>
          <div>{saved.differs_from_bios} {saved.differs_from_bios === 1 ? "setting differs" : "settings differ"} from the BIOS now. In the BIOS: Tool › ASUS User Profile › Load from USB, choose this file, then save and exit.</div></div></div>
      {/if}
      <div class="clist">
        {#each pendingList as p (p.item.id)}
          <div class="crow">
            <div class="grow">
              <button class="t link2" onclick={() => go({ kind: "form", form: p.item.form })}>{promptOf(p.item)}</button>
              <div class="s">{pathText(p.item)}</div>
              <div class="fromto"><span class="mono from">{labelOf(p.item, p.from)}</span><Icon name="chevron" size={10} /><span class="mono to">{labelOf(p.item, p.to)}</span></div>
            </div>
            <button class="iconbtn" aria-label="Drop this change" title="Drop this change" onclick={() => setPending(p.item.id, undefined)}><Icon name="x" size={14} /></button>
          </div>
        {:else}
          {#if !saved}<div class="cempty"><Icon name="sliders" size={28} /><p>No changes.</p></div>{/if}
        {/each}
      </div>
      {#if pendingList.length}
        <div class="cfoot">
          <button class="btn ghost grow" onclick={() => { pending = {}; saved = null; }}>Discard all</button>
          <button class="btn ghost grow" onclick={openSave}>Save .CMO…</button>
        </div>
      {/if}
    </aside>
    {/if}
  </div>

  <footer class="status">
    <div class="l">
      <span class="acc" class:idle={!info?.bios_matches}>BIOS {info?.system?.bios ?? "…"}</span>
      {#if info}<span>{info.bios_matches ? "catalogue matches" : `catalogue is for ${info.catalogue_bios}`}</span>{/if}
      {#if cat && info}<span>{cat.items.filter(editable).length} of {cat.items.length} settings in a profile</span>{/if}
    </div>
    <div class="r">
      {#if okLive(live)}<span>{live.package_w?.toFixed(0)} W{busiest ? ` · ${(busiest.mhz / 1000).toFixed(2)} GHz` : ""}</span>{/if}
      {#if pendingList.length}<span class="pendc">{pendingList.length} not saved</span>{/if}
    </div>
  </footer>

  {#if dialog}
    <div class="scrim" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) dialog = null; }}>
      <div class="dialog" role="dialog" aria-modal="true">
        {#if dialog.kind === "save"}
          <h3>Save as an ASUS profile</h3>
          <p>Every setting of <b>{seed?.label}</b>{pendingList.length ? `, with your ${pendingList.length} change${pendingList.length > 1 ? "s" : ""}` : ""}, as a .CMO the BIOS loads in Tool › ASUS User Profile › Load from USB.</p>
          <input class="input dlginput" placeholder="Name: up to 14 letters, digits, - or _" bind:value={saveName} aria-label="Profile name" />
          <div class="muted small dlgpath">{info?.drive}\{saveName.trim() || "name"}.CMO, and a copy in BiosTunerData\profiles</div>
          <label class="toggle dlgtoggle"><input type="checkbox" bind:checked={saveReplace} /><span>Replace a file with this name</span></label>
          {#if pendingList.length}<div class="dlglist">{#each pendingList.slice(0, 8) as p}<div><span class="grow">{promptOf(p.item)}</span><span class="mono">{labelOf(p.item, p.from)} → {labelOf(p.item, p.to)}</span></div>{/each}{#if pendingList.length > 8}<div class="muted">and {pendingList.length - 8} more</div>{/if}</div>{/if}
          <div class="actions"><button class="btn" onclick={() => (dialog = null)}>Cancel</button><button class="btn primary" disabled={!nameOk || !!busy} onclick={doSave}>Save</button></div>
        {:else if dialog.kind === "seed"}
          <h3>Start from</h3>
          <p>Source: <b>{seed?.label}</b>.{seed && seed.kind !== "bios" ? ` ${seed.differs_from_bios} ${seed.differs_from_bios === 1 ? "setting differs" : "settings differ"} from the BIOS.` : ""}{seed && !seed.board_matches ? ` Saved on ${seed.board}.` : ""}</p>
          <div class="choices">
            <button class="choice" onclick={() => startFrom("seed_bios", {})}><Icon name="chip" size={16} /><span class="grow"><span class="t">The BIOS now</span><span class="s">Read every setting again</span></span></button>
            <button class="choice" onclick={openCmo}><Icon name="file" size={16} /><span class="grow"><span class="t">An ASUS profile (.CMO)…</span><span class="s">Saved by the BIOS or by BiosTuner</span></span></button>
            <button class="choice" onclick={() => { dialog = null; go({ kind: "snapshots" }); }}><Icon name="history" size={16} /><span class="grow"><span class="t">A snapshot…</span><span class="s">Settings as BiosTuner read them earlier</span></span></button>
          </div>
          <div class="actions"><button class="btn" onclick={() => (dialog = null)}>Close</button></div>
        {:else if dialog.kind === "discard"}
          <h3>Discard {pendingList.length} change{pendingList.length > 1 ? "s" : ""}?</h3>
          <p>Unsaved changes are dropped.</p>
          <div class="actions"><button class="btn" onclick={() => (dialog = null)}>Keep them</button><button class="btn danger" onclick={() => useSeed(dialog.cmd, dialog.args)}>Discard</button></div>
        {:else if dialog.kind === "restart"}
          <h3>{dialog.fw ? "Restart into the BIOS setup?" : "Restart now?"}</h3>
          <p>Restarts now{dialog.fw ? " into BIOS setup" : ""}. Unsaved work in other programs is lost.</p>
          <div class="actions"><button class="btn" onclick={() => (dialog = null)}>Cancel</button><button class="btn primary" onclick={() => invoke("restart", { firmware: dialog.fw }).catch((e) => (dialog = { kind: "error", text: String(e) }))}>Restart</button></div>
        {:else if dialog.kind === "addcard"}
          <h3>Add a card</h3>
          {#if hiddenCards.length}
            <div class="choices">
              {#each hiddenCards as c}
                <button class="choice" onclick={() => { saveCards([...cards, c]); dialog = null; }}><Icon name="plus" size={14} /><span class="grow"><span class="t">{CARDS[c]}</span></span></button>
              {/each}
            </div>
          {/if}
          <p class="muted">Pages: <b>Pin to overview</b> in the page header. Move: drag the title.</p>
          <div class="actions"><button class="btn" onclick={() => (dialog = null)}>Close</button></div>
        {:else if dialog.kind === "catimported"}
          <h3>Catalogue for BIOS {dialog.r.bios} imported</h3>
          <p>{dialog.r.items} settings. Kept in <span class="mono">{dialog.r.path}</span>.{dialog.r.for_this_bios ? " It is for the installed BIOS; BiosTuner uses it after it starts again." : ` BiosTuner uses it when BIOS ${dialog.r.bios} is installed.`}</p>
          <div class="actions"><button class="btn" onclick={() => (dialog = null)}>{dialog.r.for_this_bios ? "Later" : "OK"}</button>
            {#if dialog.r.for_this_bios}<button class="btn primary" onclick={() => invoke("restart_app")}>Start BiosTuner again</button>{/if}</div>
        {:else if dialog.kind === "delsnap"}
          <h3>Delete this snapshot?</h3>
          <p>It is deleted from {info?.snapshot_dir}.</p>
          <div class="actions"><button class="btn" onclick={() => (dialog = null)}>Cancel</button>
            <button class="btn danger" onclick={() => { const d = dialog; dialog = null; invoke("snapshot_delete", { name: d.name }).then(loadSnaps).catch((e) => (dialog = { kind: "error", text: String(e) })); }}>Delete</button></div>
        {:else}
          <h3>{dialog.title ?? "Something went wrong"}</h3>
          <p class="seltext">{dialog.text}</p>
          <div class="actions"><button class="btn primary" onclick={() => (dialog = null)}>OK</button></div>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .frame { height: 100%; display: flex; flex-direction: column; }
  .titlebar { height: 32px; flex: none; display: grid; grid-template-columns: 1fr minmax(0, 520px) 1fr; align-items: center; background: var(--title); border-bottom: 1px solid var(--line); }
  .titlebar .app { display: flex; align-items: center; gap: 8px; padding: 0 10px; color: var(--strong); font-size: 12px; white-space: nowrap; }
  .center { display: flex; justify-content: center; min-width: 0; }
  .search { display: flex; align-items: center; gap: 6px; width: 100%; height: 24px; padding: 0 6px 0 8px; border: 1px solid var(--line-2); border-radius: 6px; background: #222; color: var(--muted); }
  .search:focus-within { border-color: var(--accent); background: var(--bg); }
  .search input { flex: 1; min-width: 0; border: 0; outline: 0; background: transparent; color: var(--strong); font-size: 12px; }
  .search input::placeholder { color: var(--muted); }
  .kbd { font-size: 10px; color: var(--faint); border: 1px solid var(--line-2); border-radius: 3px; padding: 0 4px; }
  .clear { border: 0; background: transparent; color: var(--muted); display: grid; place-items: center; width: 18px; height: 18px; border-radius: 3px; cursor: pointer; padding: 0; }
  .clear:hover { background: var(--hover); color: var(--text); }
  .right { display: flex; align-items: center; justify-self: end; gap: 4px; height: 32px; }
  .tbtn { height: 24px; display: inline-flex; align-items: center; gap: 6px; padding: 0 8px; border: 0; border-radius: 4px; background: transparent; color: var(--muted); font-size: 12px; cursor: pointer; position: relative; }
  .tbtn:hover:not(:disabled) { background: var(--hover); color: var(--text); }
  .tbtn.on { color: var(--text); }
  .tbtn.write { background: var(--accent); color: #fff; padding: 0 12px; margin-right: 4px; min-width: 128px; justify-content: center; }
  .tbtn.seedchip { border: 1px solid var(--line-2); color: var(--text); max-width: 220px; }
  .seedlabel { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tbtn.write:hover:not(:disabled) { background: var(--accent-2); color: #fff; }
  .tbtn.write:disabled { background: #2d2d2d; color: var(--faint); cursor: default; }
  .tbtn .n { position: absolute; top: -2px; right: -4px; }
  .caps { display: flex; height: 32px; margin-left: 4px; }
  .caps button { width: 46px; border: 0; background: transparent; display: grid; place-items: center; cursor: default; }
  .caps button:hover { background: #2d2d2d; }
  .caps button.close:hover { background: #c42b1c; color: #fff; }

  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: 256px minmax(0, 1fr) 320px; }
  .body.nochanges { grid-template-columns: 256px minmax(0, 1fr); }

  .side { background: var(--side); border-right: 1px solid var(--line); overflow-y: auto; padding: 8px 8px 16px; }
  .sechead { font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); font-weight: 600; padding: 14px 8px 6px; }
  .sechead:first-child { padding-top: 6px; }
  .navrow { display: flex; align-items: center; border-radius: 4px; position: relative; }
  .navrow:hover { background: var(--hover); }
  .navrow.on { background: var(--accent-bg); }
  .navrow.on::before { content: ""; position: absolute; left: 0; top: 6px; bottom: 6px; width: 2px; border-radius: 1px; background: var(--accent-2); }
  .navbtn { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; height: 30px; padding: 0 8px; border: 0; background: transparent; color: var(--text); font-size: 13px; cursor: pointer; text-align: left; }
  .navrow.on .navbtn { color: var(--strong); }
  .navrow.sub .navbtn { height: 26px; padding-left: calc(10px + var(--d) * 16px); font-size: 12px; color: var(--muted); }
  .navrow.sub.on .navbtn, .navrow.sub.inpath .navbtn, .navrow.inpath .navbtn { color: var(--strong); }
  .navrow :global(svg) { flex: none; }
  .lbl { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ro { color: var(--faint); display: grid; }
  .twist { width: 22px; height: 22px; margin-right: 4px; border: 0; border-radius: 4px; background: transparent; color: var(--muted); display: grid; place-items: center; cursor: pointer; padding: 0; }
  .twist:hover { color: var(--text); background: #333; }
  .twist :global(svg) { transition: transform 0.12s; }
  .twist.open :global(svg) { transform: rotate(90deg); }
  .n { font-size: 10px; line-height: 16px; min-width: 16px; text-align: center; padding: 0 5px; border-radius: 8px; background: #6b5a3a; color: #fff; font-weight: 600; }

  main { overflow-y: auto; min-width: 0; }
  .page { max-width: 1040px; margin: 0 auto; padding: 20px 28px 40px; display: flex; flex-direction: column; gap: 12px; }
  .pagehead { display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; flex-wrap: wrap; }
  h1 { margin: 0; font-size: 20px; font-weight: 600; color: var(--strong); letter-spacing: -0.01em; }
  .sub { color: var(--muted); font-size: 12px; margin-top: 2px; max-width: 680px; line-height: 1.5; }
  .tools { display: flex; align-items: center; gap: 12px; }
  .crumbs { display: flex; align-items: center; gap: 4px; color: var(--faint); flex-wrap: wrap; margin-bottom: -6px; }
  .crumbs button { all: unset; font-size: 12px; color: var(--muted); cursor: pointer; }
  .crumbs button:hover { color: var(--text); text-decoration: underline; }
  .crumbs button.last { color: var(--text); cursor: default; text-decoration: none; }
  .seg { display: flex; border: 1px solid var(--line-2); border-radius: 4px; overflow: hidden; }
  .seg button { border: 0; border-right: 1px solid var(--line-2); background: transparent; color: var(--muted); font-size: 12px; padding: 0 10px; height: 26px; cursor: pointer; }
  .seg button:last-child { border-right: 0; }
  .seg button:hover:not(.on) { background: var(--hover); color: var(--text); }
  .seg button.on { background: var(--accent-bg); color: var(--strong); }
  .toggle { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--muted); cursor: pointer; white-space: nowrap; }
  .toggle input { accent-color: var(--accent); margin: 0; }

  .list { border: 1px solid var(--line-2); border-radius: 6px; overflow: hidden; }
  .row { display: flex; gap: 12px; align-items: center; padding: 10px 12px; border-bottom: 1px solid var(--line); background: var(--panel); }
  .row:last-child { border-bottom: 0; }
  .rowicon { color: var(--muted); display: grid; }
  .grow { flex: 1; min-width: 0; }
  .t { color: var(--strong); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .s { color: var(--muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; }
  .small { font-size: 12px; }
  .wide { width: 100%; margin-top: 6px; }
  .iconbtn { border: 0; background: transparent; color: var(--muted); width: 28px; height: 28px; display: grid; place-items: center; border-radius: 4px; cursor: pointer; flex: none; }
  .iconbtn:hover { background: var(--hover); color: var(--text); }
  .emptybox { padding: 14px 16px; border: 1px dashed var(--line-2); border-radius: 6px; color: var(--muted); font-size: 12px; line-height: 1.6; }
  .banner { display: flex; gap: 10px; align-items: flex-start; padding: 10px 14px; border: 1px solid var(--line-2); border-radius: 6px; font-size: 12px; line-height: 1.5; }
  .banner :global(svg) { flex: none; margin-top: 1px; }
  .banner b { color: var(--strong); font-weight: 600; }
  .banner.warn { border-color: #6b5b00; } .banner.warn :global(svg) { color: var(--warn); }
  .banner.bad { border-color: #7a2525; } .banner.bad :global(svg) { color: var(--bad); }
  .banner.info { border-color: #1b4f7a; background: #1d2731; } .banner.info :global(svg) { color: var(--accent-2); }
  .link { all: unset; color: var(--accent-2); cursor: pointer; font-size: 12px; }
  .link:hover { text-decoration: underline; }
  .loading { height: 100%; display: grid; place-items: center; }

  .subforms { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 8px; }
  .subform { display: flex; align-items: center; gap: 12px; padding: 10px 12px; border: 1px solid var(--line-2); border-radius: 6px; background: var(--panel); text-align: left; cursor: pointer; color: var(--muted); }
  .subform:hover { background: var(--hover); border-color: #4a4a4a; color: var(--text); }
  .subform .grow { display: flex; flex-direction: column; }
  .pendc { color: var(--pending); }
  .sect { display: flex; align-items: baseline; gap: 12px; margin-top: 4px; }
  .sect h2 { margin: 0; font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); font-weight: 600; }

  /* As many columns as fit at 300 px or more (the grid's own width, so the changes panel counts). */
  .grid { display: grid; grid-template-columns: repeat(var(--cols, 3), minmax(0, 1fr)); grid-auto-rows: var(--rowh); grid-auto-flow: row dense; gap: 12px; }
  .grid.measuring { grid-auto-rows: auto; align-items: start; }
  .grid.measuring .card { height: auto; }
  .grid.measuring .kv { flex: none; }
  .grid.measuring .bars, .grid.measuring .bartrack, .grid.measuring .fill { flex: none; }
  .cell { position: relative; min-width: 0; min-height: 0; }
  .cell > .card { height: 100%; box-sizing: border-box; overflow: hidden; }
  /* Card pattern (one spacing scale): 16 px sides, 14 px top; title row 20 px; body and footer start under the title
     text (icon 14 px + gap 8 px); blocks 12 px apart, lines in a block 4 px apart; footer band 36 px. */
  .overview .card { padding: 14px 16px 0; gap: 0; }
  .overview .card h3 { height: 20px; }
  .grip { position: absolute; left: 2px; top: 18px; color: var(--faint); display: grid; opacity: 0; transition: opacity 0.1s; pointer-events: none; }
  .card:hover .grip { opacity: 1; }
  .cbody { flex: 1; min-height: 0; display: flex; flex-direction: column; padding-left: 22px; }
  .hl { margin-top: 12px; min-width: 0; }
  .lbl { font-size: 12px; line-height: 16px; color: var(--muted); }
  .hl .big { line-height: 28px; }
  .big small { font-size: 13px; font-weight: 400; color: var(--muted); letter-spacing: 0; }
  .cap { font-size: 12px; line-height: 16px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  /* Values are never cut: the value column takes its full width, a long label is cut instead. */
  /* The labels set the first column (fixed, so live values do not move them); values fill the rest, right-aligned,
     never cut. Pinned pages and profile lists cut the long label instead (kvfit). */
  .cbody .kv { margin-top: 12px; gap: 4px 16px; line-height: 16px; grid-template-columns: auto 1fr; }
  .cbody .kv > :nth-child(even) { overflow: visible; text-overflow: clip; }
  .cbody .kv.kvfit { grid-template-columns: minmax(0, 1fr) auto; }
  .cardfoot { height: 36px; flex: none; display: flex; align-items: center; gap: 8px; margin: 0 -16px; padding: 0 16px 0 38px; border-top: 1px solid var(--line); font-size: 12px; color: var(--muted); white-space: nowrap; overflow: hidden; }
  .cardfoot > span { overflow: hidden; text-overflow: ellipsis; }
  .cardfoot b { color: var(--text); font-weight: 600; }
  .cardfoot .act { margin-left: auto; flex: none; }
  .dot { width: 6px; height: 6px; border-radius: 3px; flex: none; }
  .dot.ok { background: var(--ok); } .dot.warn { background: var(--warn); }
  .kvfit .pitem { display: contents; cursor: pointer; }
  .kvfit .pitem > span:first-child { color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kvfit .pitem > span:last-child { text-align: right; white-space: nowrap; }
  .kvfit .pitem:hover > span { color: var(--strong); }
  /* Lines spread over the free height: key/value rows evenly, the bars grow, a list fills and is cut by whole lines. */
  .card .kv.kvfit { align-content: start; grid-template-columns: minmax(0, 1fr) auto; }
  .kvfit > span:nth-child(odd) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .fill { flex: 1; min-height: 0; overflow: hidden; align-content: start; }
  .cell.span2 { grid-column: span 2; }
  .cell.dragging { opacity: 0.4; }
  .cell.dragging .card h3 { cursor: grabbing; }
  .cell.dropbefore::before, .cell.dropafter::after { content: ""; position: absolute; top: 0; bottom: 12px; width: 2px; border-radius: 1px; background: var(--accent-2); }
  .cell.dropbefore::before { left: -7px; }
  .cell.dropafter::after { right: -7px; }
  .card h3 { cursor: grab; }
  .card:hover .grip { opacity: 1; }
  .hgap { flex: 1; }
  .ctitle { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .iconbtn.sm { width: 20px; height: 20px; }
  /* One close button for the cards and the guide: top-right corner, shown while the pointer is over the card. */
  .cclose { position: absolute; top: 1px; right: 1px; width: 18px; height: 18px; border-radius: 0 7px 0 4px; opacity: 0; transition: opacity 0.1s; z-index: 1; }
  .card:hover .cclose, .guide:hover .cclose, .cclose:focus-visible { opacity: 1; }
  .card h3 { touch-action: none; user-select: none; }
  .card { position: relative; }
  .cpath { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin-top: -4px; }
  .clamp1 { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .addcard { width: 100%; height: 40px; flex: none; display: flex; align-items: center; justify-content: center; gap: 8px; border: 1px dashed var(--line-2); border-radius: 8px; background: transparent; color: var(--faint); font-size: 12px; cursor: pointer; }
  .addcard:hover { color: var(--text); border-color: #4a4a4a; background: var(--hover); }
  .pitem.cur { color: var(--accent-2); }
  .guide { position: relative; display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 0; border: 1px solid var(--line-2); border-radius: 8px; background: var(--panel); padding: 12px 36px 12px 4px; }
  .gstep { display: flex; gap: 10px; padding: 0 12px; border-left: 1px solid var(--line); min-width: 0; }
  .gstep:first-child { border-left: 0; }
  .gstep > div { display: flex; flex-direction: column; gap: 2px; min-width: 0; font-size: 12px; line-height: 1.45; }
  .gstep b { color: var(--strong); font-weight: 600; }
  .gstep span { color: var(--muted); }
  .gstep .link { font-size: 12px; }
  .gn { flex: none; width: 20px; height: 20px; border-radius: 10px; display: grid; place-items: center; font-size: 11px; font-weight: 600; color: var(--accent-2); border: 1px solid #1b4f7a; background: #1d2731; }
  .titlerow { display: flex; align-items: center; gap: 6px; }
  .pinbtn.on { color: var(--accent-2); border-color: #1b4f7a; }
  .folderline { display: flex; align-items: center; gap: 10px; font-size: 12px; color: var(--muted); padding: 0 2px; }
  .folderline .mono { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text); }
  .plist { display: grid; gap: 2px; margin: 0 -6px; }
  .pitem { all: unset; display: flex; align-items: center; gap: 8px; padding: 5px 6px; border-radius: 4px; cursor: pointer; color: var(--text); font-size: 13px; }
  .pitem:hover { background: var(--hover); }
  .card { background: var(--panel); border: 1px solid var(--line-2); border-radius: 8px; padding: 14px 16px; display: flex; flex-direction: column; gap: 8px; min-width: 0; }
  .card h3 { margin: 0; font-size: 12px; font-weight: 600; color: var(--muted); display: flex; align-items: center; gap: 8px; text-transform: uppercase; letter-spacing: 0.05em; }
  .card h3 .link { margin-left: auto; text-transform: none; letter-spacing: 0; font-weight: 400; }
  .src { font-size: 10px; text-transform: none; letter-spacing: 0; font-weight: 400; color: var(--faint); border: 1px solid var(--line-2); border-radius: 8px; padding: 0 6px; }
  .big { font-size: 22px; color: var(--strong); font-weight: 600; letter-spacing: -0.01em; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .big.pend, .pend { color: var(--pending) !important; }
  .kv { display: grid; grid-template-columns: auto 1fr; gap: 4px 16px; font-size: 12px; }
  .kv > :nth-child(odd) { color: var(--muted); }
  .kv > :nth-child(even) { color: var(--text); text-align: right; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .okc { color: var(--ok) !important; }
  .chips { display: flex; gap: 6px; flex-wrap: wrap; margin-top: auto; }
  .note { font-size: 12px; color: var(--muted); line-height: 1.5; }
  .note b { color: var(--text); font-weight: 600; }
  .bars { flex: 1; min-height: 0; display: grid; grid-template-columns: repeat(16, 1fr); gap: 4px; margin-top: 12px; }
  .barcol { display: flex; flex-direction: column; align-items: center; gap: 3px; min-width: 0; }
  .bartrack { position: relative; width: 6px; flex: 1; min-height: 84px; background: #1d1d1d; border-radius: 2px; }
  .bartrack i { position: absolute; left: 0; right: 0; background: var(--pos); border-radius: 2px; }
  .bartrack i.neg { background: var(--neg); }
  .zero { position: absolute; left: 0; right: 0; top: 50%; height: 1px; background: var(--line-2); }
  .bv { font-size: 11px; color: var(--muted); }
  .bv.neg { color: var(--neg); } .bv.posv { color: var(--pos); }
  .bi { font-size: 10px; color: var(--faint); }

  .diff { border-bottom: 1px solid var(--line); background: #222223; padding: 8px 12px 10px 44px; display: grid; gap: 3px; font-size: 12px; }
  .drow { display: flex; align-items: center; gap: 8px; color: var(--faint); }
  .drow .grow { color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lockicon { color: var(--faint); display: grid; }

  .changes { background: var(--side); border-left: 1px solid var(--line); display: flex; flex-direction: column; min-height: 0; }
  .chead { display: flex; align-items: center; gap: 8px; padding: 14px 16px 10px; }
  .chead h2 { margin: 0; font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); font-weight: 600; }
  .clist { flex: 1; overflow-y: auto; padding: 0 8px; }
  .crow { display: flex; gap: 6px; align-items: flex-start; padding: 8px 8px; border-radius: 6px; }
  .crow:hover { background: var(--hover); }
  .crow .t { font-size: 12px; }
  .link2 { all: unset; cursor: pointer; display: block; color: var(--strong); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .link2:hover { text-decoration: underline; }
  .crow .s { font-size: 11px; white-space: nowrap; }
  .fromto { display: flex; align-items: center; gap: 6px; margin-top: 4px; color: var(--faint); min-width: 0; }
  .fromto .from { color: var(--muted); text-decoration: line-through; text-decoration-color: #555; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .fromto .to { color: var(--pending); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cempty { padding: 40px 16px; text-align: center; color: var(--faint); display: grid; justify-items: center; gap: 4px; }
  .cempty p { margin: 6px 0 0; color: var(--muted); font-size: 12px; line-height: 1.5; }
  .cempty p.small { color: var(--faint); margin-top: 2px; }
  .cfoot { display: flex; gap: 8px; padding: 12px 16px; border-top: 1px solid var(--line); }
  .cfoot .grow { flex: 1; }
  .bars.pend .bv { color: var(--pending); }
  .dialog .banner { margin-bottom: 12px; }
  .result { margin: 0 12px 8px; display: flex; gap: 10px; padding: 10px 12px; border: 1px solid #2f6b45; border-radius: 6px; font-size: 12px; line-height: 1.5; }
  .result :global(svg) { flex: none; color: var(--ok); margin-top: 1px; }
  .result b { color: var(--strong); font-weight: 600; }
  .result.bad { border-color: #7a2525; } .result.bad :global(svg) { color: var(--bad); }
  .cerr { margin: 0 12px 6px; font-size: 12px; color: var(--bad); }
  .cerr b { color: var(--text); font-weight: 600; }
  .restart { display: flex; gap: 8px; margin: 0 12px 10px; }
  .restart .btn { flex: 1; }

  .status { height: 22px; flex: none; display: flex; align-items: center; justify-content: space-between; background: var(--side); border-top: 1px solid var(--line); color: var(--muted); font-size: 12px; }
  .status .l, .status .r { display: flex; align-items: center; gap: 2px; height: 100%; min-width: 0; }
  .status span:not(.acc) { padding: 0 8px; white-space: nowrap; }
  .acc { background: var(--accent); color: #fff; height: 100%; display: flex; align-items: center; padding: 0 10px; white-space: nowrap; }
  .acc.idle { background: var(--line-2); color: var(--text); }

  .scrim { position: fixed; inset: 0; z-index: 50; display: grid; place-items: center; padding: 16px; background: rgba(0, 0, 0, 0.55); }
  .dialog { width: min(460px, 100%); background: var(--panel); border: 1px solid var(--line-2); border-radius: 8px; padding: 20px; box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5); }
  .dialog h3 { margin: 0 0 8px; font-size: 15px; font-weight: 600; color: var(--strong); }
  .dialog p { margin: 0 0 14px; font-size: 13px; line-height: 1.55; color: var(--text); }
  .dialog .seltext { user-select: text; white-space: pre-wrap; }
  .dlglist { display: grid; gap: 4px; margin: 0 0 16px; padding: 8px 10px; background: var(--bg); border: 1px solid var(--line); border-radius: 6px; font-size: 12px; max-height: 220px; overflow: auto; }
  .dlglist > div { display: flex; gap: 12px; }
  .dlglist .grow { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dlginput { width: 100%; margin: 0 0 6px; }
  .dlgpath { margin: 0 0 10px; overflow-wrap: anywhere; }
  .dlgtoggle { margin: 0 0 12px; }
  .choices { display: grid; gap: 6px; margin: 0 0 14px; }
  .choice { display: flex; align-items: center; gap: 12px; padding: 10px 12px; border: 1px solid var(--line-2); border-radius: 6px; background: var(--bg); color: var(--muted); text-align: left; cursor: pointer; }
  .choice:hover { background: var(--hover); color: var(--text); }
  .choice .grow { display: flex; flex-direction: column; }
  .drivesel { width: 300px; }
  .badc { color: var(--bad) !important; }
  .dialog .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 6px; }

  @media (max-width: 1240px) { .body { grid-template-columns: 232px minmax(0, 1fr) 288px; } .body.nochanges { grid-template-columns: 232px minmax(0, 1fr); } .guide { grid-template-columns: repeat(2, minmax(0, 1fr)); row-gap: 10px; } .gstep:nth-child(3) { border-left: 0; } }
</style>
