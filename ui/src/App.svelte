<script>
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Icon from "./Icon.svelte";
  import Setting from "./Setting.svelte";
  import CoreGrid from "./CoreGrid.svelte";
  import Firmware from "./Firmware.svelte";
  import Card from "./Card.svelte";
  import { normalise, fromReadingOrder, move, occupancy, rowsOf as layoutRows } from "./layout.js";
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
  let guideHidden = $state(false);
  let dragId = $state(null);
  let dropAt = $state(null);           // {r, c}: the cell a dragged card would land in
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

  // ---- overview cards: built-in ones and pinned pages, each in a cell the user chose (layout.js), kept in
  // settings.json as { cards: [ids], layouts: { "<columns>": { id: [row, col] } } }, one layout per column count.
  const CARDS = { bios: "BIOS", cpu: "CPU", pbo: "PBO", co: "Curve Optimizer", memory: "Memory", snapshots: "Snapshots", profiles: "Profiles" };
  const DEFAULT_CARDS = Object.keys(CARDS);
  const wideCard = (id) => id === "co";   // the Curve Optimizer takes two cells side by side (one cell in one column)
  let overview = $state({ cards: DEFAULT_CARDS, layouts: {} });
  const cards = $derived(overview.cards);
  const hiddenCards = $derived(DEFAULT_CARDS.filter((c) => !cards.includes(c)));
  function saveOverview(o) {
    overview = o;
    invoke("set_overview", { cards: $state.snapshot(o) }).catch(() => {});
  }
  // Cards added or removed: every layout keeps its other cards where they are.
  function saveCards(list) {
    const layouts = {};
    for (const [n, l] of Object.entries(overview.layouts ?? {})) layouts[n] = Object.fromEntries(Object.entries(l).filter(([id]) => list.includes(id)));
    saveOverview({ cards: list, layouts });
  }
  const pinned = (fid) => cards.includes(`form:${fid}`);
  function togglePin(fid) {
    saveCards(pinned(fid) ? cards.filter((c) => c !== `form:${fid}`) : [...cards, `form:${fid}`]);
  }
  // The layout for the current column count: the stored one made valid, else the reading order of another one.
  const lay = $derived.by(() => {
    const own = overview.layouts?.[gridCols];
    if (own) return normalise(own, cards, gridCols, wideCard);
    const other = Object.values(overview.layouts ?? {})[0];
    return other ? fromReadingOrder(other, cards, gridCols, wideCard) : normalise({}, cards, gridCols, wideCard);
  });
  const gridRows = $derived(layoutRows(lay));
  // Dragging (pointer events: WebView2 under Tauri does not deliver HTML drag and drop). The card follows the
  // pointer, held where it was grabbed; the cell under the pointer is the target; release moves it there.
  let press = null;                    // {id, x, y, dx, dy, w, h} while the button is down on a grip or title
  let ghost = $state(null);            // {x, y, w, h}: where the lifted card is drawn
  function cardDown(e, id) {
    if (e.button !== 0 || e.target.closest("button, a, input")) return;
    const r = e.currentTarget.closest(".cell").getBoundingClientRect();
    press = { id, x: e.clientX, y: e.clientY, dx: e.clientX - r.left, dy: e.clientY - r.top, w: r.width, h: r.height };
    e.currentTarget.setPointerCapture(e.pointerId);
    e.currentTarget.addEventListener("pointermove", cardMove);
    e.currentTarget.addEventListener("pointerup", cardUp, { once: true });
    e.currentTarget.addEventListener("pointercancel", cardUp, { once: true });
  }
  function cellAt(x, y) {
    const g = gridEl?.getBoundingClientRect();
    if (!g || !rowH) return null;
    const colW = (g.width - 12 * (gridCols - 1)) / gridCols;
    const c = Math.floor((x - g.left + 6) / (colW + 12)), r = Math.floor((y - g.top + 6) / (rowH + 12));
    if (c < 0 || c >= gridCols || r < 0 || r > gridRows) return null;
    return { r, c };
  }
  function cardMove(e) {
    if (!press) return;
    if (!dragId && Math.hypot(e.clientX - press.x, e.clientY - press.y) < 5) return;
    dragId = press.id;
    ghost = { x: e.clientX - press.dx, y: e.clientY - press.dy, w: press.w, h: press.h };
    dropAt = cellAt(e.clientX, e.clientY);
  }
  function cardUp(e) {
    e.currentTarget.removeEventListener("pointermove", cardMove);
    if (dragId && dropAt) {
      const l = move(lay, dragId, dropAt.r, dropAt.c, gridCols, wideCard);
      saveOverview({ cards: overview.cards, layouts: { ...overview.layouts, [gridCols]: l } });
    }
    press = null; dragId = null; dropAt = null; ghost = null;
  }
  // Empty cells shown as slots while a card is dragged: every free cell of the rows in use and of one new row.
  // Where the moved card would land: its cells (two for a wide card, kept inside the columns).
  const target = $derived.by(() => {
    if (!dragId || !dropAt) return null;
    const w = wideCard(dragId) && gridCols > 1 ? 2 : 1;
    return { r: dropAt.r, c: Math.max(0, Math.min(dropAt.c, gridCols - w)), w };
  });
  const slots = $derived.by(() => {
    if (!dragId) return [];
    const occ = occupancy(Object.fromEntries(Object.entries(lay).filter(([id]) => id !== dragId)), gridCols, wideCard);
    const out = [];
    const [r0, c0] = lay[dragId] ?? [-1, -1], w = wideCard(dragId) && gridCols > 1 ? 2 : 1;
    for (let r = 0; r <= gridRows; r++) for (let c = 0; c < gridCols; c++) if (!occ[`${r},${c}`]) out.push({ r, c, origin: r === r0 && c >= c0 && c < c0 + w, fresh: r === gridRows });
    return out;
  });
  // Card layout: every card is one grid row tall; the row height is the tallest natural height among the cards with
  // a fixed number of lines (all but Profiles and pinned pages), so titles line up and those cards always fit. Lists
  // (Profiles, pinned pages) show the whole rows that fit. Columns: as many as fit at 230 px or more. Recomputed
  // when the cards, their line counts, the grid's width or the fonts change; live CPU values never change it.
  let gridEl = $state(null);
  let rowH = $state(0);
  let fitN = $state({});              // card id -> list rows that fit (Profiles, pinned pages)
  const VARIABLE = (id) => id === "profiles" || id.startsWith("form:");
  function layoutCards() {
    if (!gridEl) return;
    gridEl.classList.add("measuring");
    const hs = [...gridEl.querySelectorAll(".cell[data-fixed='true'] .card")].map((c) => c.getBoundingClientRect().height);
    gridEl.classList.remove("measuring");
    const h = Math.ceil(Math.max(0, ...hs)) || 300;
    if (h !== rowH) rowH = h;
    tick().then(fitLines);
  }
  function fitLines() {
    if (!gridEl) return;
    const n = { ...fitN };
    let changed = false;
    for (const f of gridEl.querySelectorAll("[data-fill]")) {
      const line = f.querySelector(".fline");
      const pitch = line ? line.getBoundingClientRect().height + 3 : 19;
      const k = Math.max(1, Math.floor((f.clientHeight + 3) / pitch));
      if (n[f.dataset.fill] !== k) { n[f.dataset.fill] = k; changed = true; }
    }
    if (changed) fitN = n;
  }
  // Up to `n` rows; when more exist, one row less and a "+N more".
  const fitList = (id, list) => {
    const n = fitN[id] ?? 4;
    return list.length <= n ? { shown: list, more: 0 } : { shown: list.slice(0, Math.max(0, n - 1)), more: list.length - Math.max(0, n - 1) };
  };
  let gridW = 0;
  let gridCols = $state(3);
  const colsFor = (w) => Math.max(1, Math.floor((w + 12) / (230 + 12)));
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
  // ---- the data of each overview card (drawn by Card.svelte)
  function cardOf(id) {
    const fid = id.startsWith("form:") ? id.slice(5) : null;
    const goForm = (f) => () => go({ kind: "form", form: f });
    if (id === "bios") {
      const newer = asusNewest && Number(asusNewest.version) > Number(info?.system?.bios);
      return { id, icon: "chip", title: "BIOS", label: "Installed", big: info?.system?.bios ?? "–", unit: biosDate(info?.system?.bios_date),
        rows: [{ k: "Values from", v: seed?.label ?? "–", tip: seed?.path ?? "" }, { k: "Profiles go to", v: info?.drive ? `${info.drive}\\` : "no drive set" },
          { k: "Catalogue", v: `${info?.catalogue_bios ?? "–"} · ${info?.catalogue_source === "built in" ? "built in" : "imported"}` }],
        foot: asusNewest === undefined ? [["ASUS list: reading"]] : asusNewest === null ? [["ASUS list not readable"]]
          : newer ? [["Newer: "], [asusNewest.version, 1], [asusNewest.release ? "" : " beta"]] : [["Newest on ASUS: "], [asusNewest.version, 1]],
        act: newer ? { label: "Update", go: () => go({ kind: "firmware" }) } : null };
    }
    if (id === "cpu") return { id, icon: "monitor", title: "CPU", src: "Windows", srcTip: "Windows performance counters: RAPL energy, actual frequency. 1 s interval.",
      label: "CPU power", big: `${liveOk ? live.package_w?.toFixed(1) : "–"} W`, unit: "package",
      rows: [{ k: "Cores", v: liveOk ? `${coresW?.toFixed(1)} W` : "–" }, { k: "Fastest", v: liveOk && busiest ? `${(busiest.mhz / 1000).toFixed(2)} GHz · core ${busiest.core}` : "–" },
        { k: "Load", v: liveOk ? `${live.utility_pct?.toFixed(1)} %` : "–" },
        { k: "Limit", tip: "% Performance Limit. Below 100: clocks held by a power, thermal or current limit.", v: !liveOk || live.perf_limit_pct == null ? "–" : live.perf_limit_pct >= 100 ? "none" : `${live.perf_limit_pct.toFixed(0)} %` }],
      foot: [["Peak "], [peak ? `${peak.w.toFixed(1)} W` : "–", 1], [" · "], [peak?.mhz ? `${(peak.mhz / 1000).toFixed(2)} GHz` : "–", 1]],
      act: { label: "Reset", go: () => (peak = null) } };
    if (id === "pbo") {
      const pbo = fact("Precision Boost Overdrive"), lim = [fact("PPT Limit [mW]"), fact("TDC Limit [mA]"), fact("EDC Limit [mA]")];
      const sc = fact("Precision Boost Overdrive Scalar"), th = fact("Platform Thermal Throttle Limit"), thc = getv(aod("Platform Thermal Throttle Ctrl")?.id);
      const rows = lim.every((f) => f.text === lim[0].text) ? [{ k: "PPT · TDC · EDC", v: lim[0].text, pend: lim.some((f) => f.pend) }]
        : ["PPT", "TDC", "EDC"].map((k, i) => ({ k, v: lim[i].text, pend: lim[i].pend }));
      rows.push({ k: "Scalar", v: sc.text, pend: sc.pend }, { k: "Thermal limit", v: thc === 0 ? "Auto" : `${th.text}${thc === 1 ? " °C" : ""}`, pend: th.pend },
        { k: "Boost override", v: `${fmtSigned(boostOverride)} MHz` });
      return { id, icon: "bolt", title: "PBO", open: goForm("aod/0x104"), label: "Precision Boost Overdrive", big: pbo.text, pend: pbo.pend, rows,
        foot: ratedBoost ? [["Max boost "], [`${((ratedBoost + boostOverride) / 1000).toFixed(2)} GHz`, 1], [` · rated ${(ratedBoost / 1000).toFixed(2)}`]] : [["Boost override "], [`${fmtSigned(boostOverride)} MHz`, 1]] };
    }
    if (id === "co") {
      const coForm = field("AodSetupRpl", "AodCurveOptimizer")?.form ?? "aod/0x104";
      if (!coUsed) return { id, icon: "sliders", title: "Curve Optimizer", src: "stored in the BIOS", open: goForm(coForm), label: "Active", big: "Disabled", foot: [["AMD Overclocking and Ai Tweaker: Disabled"]] };
      const vs = coUsed.vals.filter((v) => v !== undefined), per = Math.ceil(coUsed.vals.length / 2);
      const ccd = [coUsed.vals.slice(0, per).map((v, k) => [k, v]), coUsed.vals.slice(per).map((v, k) => [k + per, v])];
      const wide = gridCols > 1;
      const other = coUsed.src === "AMD Overclocking" ? (coAi ? [[` · Ai Tweaker ${wide ? "Curve Optimizer " : ""}`], ["overridden", 1]] : [])
        : [[wide ? " · AMD Overclocking Curve Optimizer: " : " · AMD OC: "], ["Disabled", 1]];
      return { id, icon: "sliders", title: "Curve Optimizer", src: "stored in the BIOS", open: goForm(coForm), label: "Active", big: coUsed.label, unit: coUsed.src,
        co: { ccd, max: coMax, pend: coPending, wide: gridCols > 1 },
        foot: [["mean "], [fmtSigned(Math.round(vs.reduce((a, v) => a + v, 0) / Math.max(1, vs.length))), 1], [" · range "], [`${fmtSigned(Math.min(...vs))}…${fmtSigned(Math.max(...vs))}`, 1], ...other] };
    }
    if (id === "memory") {
      const sp = fact("Memory Target Speed"), vdd = [fact("DIMM VDD Adjust"), fact("DIMM VDDQ Adjust")], tuner = field("VARSTORE_OCMR_SETTINGS_NAME", "AiOcTuner");
      return { id, icon: "memory", title: "Memory", open: goForm("aod/0x103"), label: "Memory speed", big: sp.text.replace(/ MTs$/, ""), unit: mtUnit(sp.text), pend: sp.pend,
        rows: [...[["Infinity Fabric Frequency and Dividers", "FCLK"], ["UCLK DIV1 MODE", "UCLK"]].map(([p, k]) => { const f = fact(p); return { k, v: f.text, pend: f.pend }; }),
          { k: "VDD · VDDQ", v: `${mv(vdd[0].text)} · ${mv(vdd[1].text)} V`, pend: vdd[0].pend || vdd[1].pend },
          { k: "Timings", v: ["Tcl", "Trcd Rd", "Trp", "Tras"].map((p) => fact(p).text).join("-"), mono: true }],
        foot: [[tuner ? labelOf(tuner, getv(tuner.id)) : "–", 1], [" · Ai Tweaker"]] };
    }
    if (id === "snapshots") return { id, icon: "history", title: "Snapshots", open: () => go({ kind: "snapshots" }), label: "Last snapshot",
      big: lastSnap ? fmtAgo(lastSnap.time) : "None", cap: lastSnap ? cap1(lastSnap.reason) : "",
      rows: lastSnap ? [{ k: "Taken", v: fmtTime(lastSnap.time) }, { k: "Kept", v: String(snaps.length) }] : null,
      foot: lastDiff ? [[String(lastDiff.n), 1], [" differ from now"]] : [["No snapshot to compare."]],
      act: lastDiff ? { label: "Compare", go: () => { go({ kind: "snapshots" }); compareSnap(lastDiff.name); } } : { label: "Take a snapshot", go: takeSnap } };
    if (id === "profiles") {
      const act = seed?.kind === "cmo" ? profiles?.find((p) => p.path === seed.path) : null, head = act ?? profiles?.[0], match = profiles?.find((p) => p.differs_from_bios === 0);
      const fl = head ? fitList(id, profiles.filter((p) => p !== head)) : null;
      return { id, icon: "bookmark", title: "Profiles", open: () => go({ kind: "profiles" }),
        label: head ? (act ? "Active" : "Newest") : "Profiles", big: head ? `${head.name}.CMO` : "None",
        cap: head ? `${head.place === "drive" ? info?.drive : "BiosTunerData"} · ${fmtTime(head.modified)}` : `No .CMO files on ${info?.drive ?? "the drive"}.`,
        list: fl ? { items: fl.shown.map((p) => ({ k: p.name, v: `${p.place === "drive" ? info?.drive : "saved"} · ${fmtDay(p.modified)}`, tip: `Start from ${p.name}.CMO`, go: () => startFrom("seed_cmo", { path: p.path }) })),
          more: fl.more ? { n: fl.more, go: () => go({ kind: "profiles" }) } : null } : null,
        dot: match ? "ok" : "warn", foot: match ? [["BIOS = "], [`${match.name}.CMO`, 1]] : [["BIOS matches no profile"]],
        act: { icon: "restart", tip: `Read ${info?.drive ?? "the drive"} again`, busy: profilesReading, go: rereadProfiles } };
    }
    const rows = pinnedRows(fid), fl = fitList(id, rows);
    return { id, icon: "pinned", title: forms[fid].title, open: goForm(fid), label: "Not default", big: String(notDefault(fid)), unit: `of ${countShown(fid)}`,
      list: { items: fl.shown.map((it) => ({ k: promptOf(it), v: it.kind === "string" ? values.texts[it.id] : labelOf(it, getv(it.id)), tip: promptOf(it), go: goForm(fid) })),
        more: fl.more ? { n: fl.more, go: goForm(fid) } : null },
      foot: [[String(notDefault(fid)), 1], [" not default · "], [String(pendingUnder(fid)), 1], [" changing"]] };
  }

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
      // Stored overview: { cards, layouts }; an older list of card ids becomes the cards in reading order.
      overview = Array.isArray(i.overview) ? { cards: i.overview, layouts: {} } : i.overview?.cards ? { cards: i.overview.cards, layouts: i.overview.layouts ?? {} } : { cards: DEFAULT_CARDS, layouts: {} };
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
    busy = "Saving…";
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
      // Matches in the name first (by where they start), then those only in the help.
      .sort((a, b) => !editable(a) - !editable(b) || namePos(a, q) - namePos(b, q))
      .slice(0, 200);
  });

  const namePos = (i, q) => { const k = i.prompt.toLowerCase().indexOf(q); return k < 0 ? Infinity : k; };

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
      <button class="tbtn seedchip" onclick={() => (dialog = { kind: "seed" })} title="Load the values from the BIOS, a .CMO or a snapshot. Now: {seed?.label ?? '…'}" aria-label="Load (now: {seed?.label ?? '…'})"><Icon name="open" size={14} /><span>Load</span></button>
      <button class="tbtn write" disabled={!seed || !!busy || !!info?.nvram_error} onclick={openSave} title="Writes all settings with the changes to {info?.drive ?? 'the drive'}\NAME.CMO.">
        <Icon name="save" size={14} /><span>{busy || "Save"}</span>{#if pendingList.length && !busy}<b class="n" aria-label="{pendingList.length} changes">{pendingList.length}</b>{/if}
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
              <div class="gstep"><span class="gn">1</span><div><b>Load</b><span><button class="link" onclick={() => (dialog = { kind: "seed" })}>{seed?.label ?? "…"}</button></span></div></div>
              <div class="gstep"><span class="gn">2</span><div><b>Change</b><span>menus or Ctrl F</span></div></div>
              <div class="gstep"><span class="gn">3</span><div><b>Save</b><span>a .CMO to {info?.drive ?? "the drive"}</span></div></div>
              <div class="gstep"><span class="gn">4</span><div><b>BIOS</b><span>Tool › ASUS User Profile › Load from USB</span></div></div>
              <button class="iconbtn cclose gclose" title="Hide (Settings brings it back)" aria-label="Hide the guide" onclick={() => setGuide(true)}><Icon name="x" size={12} /></button>
            </section>
          {/if}
          <div class="grid" class:dragging={!!dragId} bind:this={gridEl} use:gridWatch style="--rowh:{rowH ? `${rowH}px` : 'auto'}; --cols:{gridCols}">
            {#each cards as id (id)}
              {#if (CARDS[id] || (id.startsWith("form:") && forms[id.slice(5)])) && lay[id]}
                <div class="cell" class:lifted={dragId === id} data-card={id} data-fixed={!VARIABLE(id)} role="listitem"
                  style={dragId === id && ghost ? `position: fixed; left: ${ghost.x}px; top: ${ghost.y}px; width: ${ghost.w}px; height: ${ghost.h}px;` : `grid-row: ${lay[id][0] + 1}; grid-column: ${lay[id][1] + 1}${wideCard(id) && gridCols > 1 ? " / span 2" : ""};`}>
                  <Card c={cardOf(id)} onpress={(e) => cardDown(e, id)} onremove={() => saveCards(cards.filter((c) => c !== id))} />
                </div>
              {/if}
            {/each}
            {#each slots as sl (`${sl.r},${sl.c}`)}
              <div class="slot" class:origin={sl.origin} class:fresh={sl.fresh} style="grid-row: {sl.r + 1}; grid-column: {sl.c + 1};">{sl.origin ? "" : sl.fresh ? "new row" : ""}</div>
            {/each}
            {#if target}<div class="target" style="grid-row: {target.r + 1}; grid-column: {target.c + 1} / span {target.w};"></div>{/if}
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
          <button class="btn ghost grow" onclick={openSave}>Save…</button>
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
  /* The side columns are never narrower than their buttons; the search takes what is left (up to 520 px), 12 px from both. */
  .titlebar { height: 32px; flex: none; display: grid; grid-template-columns: minmax(max-content, 1fr) minmax(160px, 520px) minmax(max-content, 1fr); column-gap: 12px; align-items: center; background: var(--title); border-bottom: 1px solid var(--line); }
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
  /* Load and Save: one size (the 96 px minimum width of Fluent buttons), icon and label centred as a group. */
  .tbtn.seedchip, .tbtn.write { width: 96px; padding: 0 12px; justify-content: center; gap: 7px; border: 1px solid; line-height: 1; }
  .tbtn.seedchip :global(svg), .tbtn.write :global(svg) { flex: none; display: block; }
  .tbtn.seedchip span, .tbtn.write span { display: block; padding-bottom: 1px; }
  .tbtn.seedchip { border-color: var(--line-2); background: #313131; color: var(--strong); }
  .tbtn.seedchip:hover:not(:disabled) { background: #3a3a3a; }
  .tbtn.write { border-color: var(--accent); background: var(--accent); color: #fff; margin-right: 4px; }
  .seedlabel { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tbtn.write:hover:not(:disabled) { background: #026ec1; border-color: #026ec1; color: #fff; }
  .tbtn.write:disabled { background: #2d2d2d; border-color: var(--line-2); color: var(--faint); cursor: default; }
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

  /* Overview grid: as many columns as fit at 230 px or more (the grid's own width, so the changes panel counts); one
     row height (--rowh, see layoutCards); every card in the cell the user chose (grid-row / grid-column). */
  .grid { display: grid; grid-template-columns: repeat(var(--cols, 3), minmax(0, 1fr)); grid-auto-rows: var(--rowh); gap: 12px; }
  .grid.measuring { grid-auto-rows: auto; align-items: start; }
  .cell { position: relative; min-width: 0; min-height: 0; }
  /* The card being moved follows the pointer above the page. */
  .cell.lifted { z-index: 40; pointer-events: none; transform: rotate(-1deg); filter: drop-shadow(0 14px 28px rgba(0, 0, 0, 0.55)); opacity: 0.96; }
  .grid.dragging, .grid.dragging :global(*) { cursor: grabbing !important; }
  /* Slots: the free cells while a card is moved, the one under the pointer lit, the one it left outlined. */
  /* A card under the pointer: the moved card takes its cell and it takes the moved card's. */
  /* The cells the moved card would take (over a card there: the two swap). */
  .target { z-index: 30; border: 2px solid var(--accent-2); border-radius: 9px; background: rgba(77, 170, 252, 0.08); pointer-events: none; }
  .slot { border: 1px dashed var(--line-2); border-radius: 8px; display: grid; place-items: center; color: var(--faint); font-size: 11px; }
  .slot.fresh { border-style: dotted; }
  .slot.origin { border-color: #555; background: repeating-linear-gradient(45deg, transparent 0 6px, rgba(255, 255, 255, 0.025) 6px 12px); }
  /* The close button of the how-it-works strip (cards have the same one in Card.svelte). */
  .cclose { position: absolute; top: 0; right: 0; width: 14px; height: 11px; border-radius: 0 7px 0 4px; opacity: 0; transition: opacity 0.1s; z-index: 1; }
  .guide:hover .cclose, .cclose:focus-visible { opacity: 1; }
  .hgap { flex: 1; }
  .addcard { width: 100%; height: 40px; flex: none; display: flex; align-items: center; justify-content: center; gap: 8px; border: 1px dashed var(--line-2); border-radius: 8px; background: transparent; color: var(--faint); font-size: 12px; cursor: pointer; }
  .addcard:hover { color: var(--text); border-color: #4a4a4a; background: var(--hover); }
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
  .pend { color: var(--pending) !important; }
  .okc { color: var(--ok) !important; }
  .note { font-size: 12px; color: var(--muted); line-height: 1.5; }
  .note b { color: var(--text); font-weight: 600; }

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
