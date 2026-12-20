// Screenshots of the built UI (ui/dist) against build/ui-mock.js, with Chromium: node build/ui-shots.js <out folder>
// [scale], after `npm install` in ui/. Fails on any error in the page or a check that does not hold.
const { chromium } = require(require("path").join(__dirname, "..", "ui", "node_modules", "playwright-core"));
const http = require("http"), fs = require("fs"), path = require("path");
const root = path.join(__dirname, "..", "ui", "dist");
const files = {
  "/mock.js": [path.join(__dirname, "ui-mock.js"), "text/javascript"],
  "/catalog.json": [path.join(__dirname, "..", "catalog", "1805", "catalog.json"), "application/json"],
  "/mock-values.json": [path.join(__dirname, "mock-values.json"), "application/json"],
};
const out = process.argv[2] || ".";
const scale = Number(process.argv[3] || 1);
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" };

const srv = http.createServer((q, r) => {
  const u = q.url.split("?")[0];
  if (files[u]) { r.writeHead(200, { "Content-Type": files[u][1] }); r.end(fs.readFileSync(files[u][0])); return; }
  const f = path.join(root, u === "/" ? "index.html" : u);
  fs.readFile(f, (e, d) => {
    if (e) { r.writeHead(404); r.end(); return; }
    if (f.endsWith("index.html")) d = Buffer.from(String(d).replace("<head>", '<head><script src="/mock.js"></script>'));
    r.writeHead(200, { "Content-Type": types[path.extname(f)] || "application/octet-stream" });
    r.end(d);
  });
});

const nav = async (p, label) => { await p.click(`.side .navbtn:has-text("${label}")`); };
const views = [
  ["01-overview", async (p) => { await p.waitForSelector(".co .bcell"); await p.waitForSelector(".cardfoot:has-text('Curve Optimizer: Disabled')"); await p.waitForSelector(".card:has-text('47.3 W')"); if (await p.locator("text=HWiNFO").count()) throw new Error("HWiNFO still shown"); if (await p.locator("text=ryzen-smu").count()) throw new Error("ryzen-smu still shown"); }],
  ["02-amd-overclocking", async (p) => { await nav(p, "AMD Overclocking"); await p.waitForSelector(".subform"); }],
  ["03-pbo", async (p) => { await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')"); await p.waitForSelector(".setting"); }],
  ["04-per-core-co", async (p) => {
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')"); await p.click(".subform:has(.t:text-is('Curve Optimizer'))");
    await p.locator('select[aria-label="Curve Optimizer"]').selectOption({ label: "Per Core" });
    await p.waitForSelector('input[aria-label="Core 15 Curve Optimizer"]');
    // Core 3 from -30 (Negative 30 in the snapshot: sign 1) to +12: sign and magnitude change.
    const c3 = p.locator('input[aria-label="Core 3 Curve Optimizer"]');
    await c3.fill("+12"); await c3.press("Enter");
    await p.waitForSelector(".crow:has-text('Core 3 Curve Optimizer Magnitude')");
    await p.locator('button[aria-label="Core 5 one lower"]').click();
    const n = await p.locator(".crow").count();
    if (n !== 4) throw new Error(`expected 4 pending changes, got ${n}`);
  }],
  ["05-memory-timings", async (p) => { await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('DDR and Infinity Fabric')"); await p.click(".subform:has-text('DDR Options')"); await p.click(".subform:has-text('DDR Timing Configuration')"); await p.click(".subform:has-text('DDR SPD Timing')"); await p.waitForSelector(".setting:has-text('Trfc1')"); }],
  ["06-search", async (p) => {
    // Settings with the text in their name come before those that have it only in the help (#23).
    await p.fill(".search input", "curve optimizer"); await p.waitForSelector(".setting .path");
    const names = (await p.locator(".setting .name > span:first-child").allInnerTexts()).map((t) => t.toLowerCase());
    const k = names.findIndex((n) => !n.includes("curve optimizer"));
    if (k === 0 || (k > 0 && names.slice(k).some((n) => n.includes("curve optimizer")))) throw new Error(`search order: ${names.join(" | ")}`);
    await p.fill(".search input", "trfc"); await p.waitForSelector(".setting .path");
  }],
  ["07-save-dialog", async (p) => {
    await p.waitForSelector(".seedchip[aria-label='Load (now: BIOS 1805)']");
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')");
    const ppt = p.locator('input[aria-label="PPT Limit [mW]"]'); await ppt.fill("230000"); await ppt.press("Enter");
    await p.locator('select[aria-label="Precision Boost Overdrive Scalar"]').selectOption({ label: "8X" });
    await p.click(".tbtn.write:has(.n:text-is('2'))"); await p.waitForSelector(".dialog:has-text('Save as an ASUS profile')");
    await p.waitForSelector(".dialog .btn.primary[disabled]");
    await p.fill('input[aria-label="Profile name"]', "too long a name"); await p.waitForSelector(".dialog .btn.primary[disabled]");
    await p.fill('input[aria-label="Profile name"]', "oc230"); await p.waitForSelector(".dialog .dlgpath:has-text('oc230.CMO')");
  }],
  ["08-saved", async (p) => {
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')");
    const ppt = p.locator('input[aria-label="PPT Limit [mW]"]'); await ppt.fill("230000"); await ppt.press("Enter");
    await p.click(".tbtn.write"); await p.fill('input[aria-label="Profile name"]', "oc230"); await p.click(".dialog .btn.primary");
    await p.waitForSelector(".result:has-text('oc230.CMO')");
    const w = await p.evaluate(() => window.mockWritten);
    if (!w || w.name !== "oc230" || w.edits.length !== 1 || w.edits[0].value !== 230000) throw new Error("written " + JSON.stringify(w));
    if (await p.locator(".crow").count()) throw new Error("changes still listed after saving");
  }],
  ["09-boot-setup", async (p) => { await nav(p, "Boot"); await p.click(".subform:has-text('Boot Configuration')"); await p.waitForSelector(".setting:has-text('Bootup NumLock State')"); }],
  ["10-ai-tweaker-timings", async (p) => {
    // Ai Tweaker is editable now: a DRAM timing text field changes with its number partner.
    await nav(p, "Ai Tweaker"); await p.waitForSelector(".subform");
    await p.fill(".search input", "tcl"); await p.waitForSelector(".setting:has-text('Tcl')");
    const tcl = p.locator('input[aria-label="Tcl"]').first(); await tcl.fill("32"); await tcl.press("Enter");
    await p.waitForSelector(".crow:has-text('Tcl')");
    await p.fill(".search input", "dram vdd voltage"); await p.waitForSelector(".setting:has-text('DRAM VDD Voltage')");
    if (await p.locator('.setting:has-text("DRAM VDD Voltage") input:not([readonly])').count()) throw new Error("a voltage text field is editable");
  }],
  ["11-snapshots", async (p) => { await nav(p, "Snapshots"); await p.waitForSelector(".row"); await p.locator(".row", { hasText: "before the BIOS update" }).locator("text=Compare").click(); await p.waitForSelector(".diff .drow"); }],
  ["12-profiles", async (p) => {
    await nav(p, "Profiles"); await p.waitForSelector(".row:has-text('oc200co')");
    const before = await p.evaluate(() => window.mockCalls.profiles);
    await p.click("button:has-text('Read again')"); await p.waitForSelector("button:has-text('Read again'):not([disabled])");
    if (await p.evaluate(() => window.mockCalls.profiles) !== before + 1) throw new Error("Read again did not read the profiles");
    await p.locator(".row", { hasText: "oc200co" }).locator("text=Start from it").click();
    await p.waitForSelector(".seedchip[aria-label='Load (now: oc200co.CMO)']");
  }],
  ["13-settings", async (p) => {
    await nav(p, "Settings"); await p.waitForSelector(".row:has-text('Drive for profiles')"); if (await p.locator("text=CPU readings").count()) throw new Error("boilerplate row still shown");
    const sel = p.locator('select[aria-label="Drive for profiles and BIOS files"]');
    if (await sel.inputValue() !== "F:") throw new Error("drive " + await sel.inputValue());
    await sel.selectOption("C:"); await p.waitForSelector(".row .badc:has-text('C: is NTFS')");
    if (await p.evaluate(() => window.mockDrive) !== "C:") throw new Error("drive choice not saved");
    await sel.selectOption("F:");
  }],
  ["14-narrow", async (p) => { await p.setViewportSize({ width: 1080, height: 680 }); await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')"); await p.waitForSelector(".setting"); }],
  ["15-changes-hidden", async (p) => {
    await p.click('.tbtn[aria-label="Hide the changes"]');
    if (await p.locator("aside.changes").count()) throw new Error("the changes panel is still shown");
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')");
    const ppt = p.locator('input[aria-label="PPT Limit [mW]"]'); await ppt.fill("230000"); await ppt.press("Enter");
    await p.waitForSelector(".tbtn.write:not([disabled]):has(.n:text-is('1'))");
    await p.waitForSelector('.tbtn[aria-label="Show the changes"] .n');
    if (await p.evaluate(() => window.mockHidden) !== true) throw new Error("hidden state not saved");
  }],
  ["16-bios-update", async (p) => {
    await nav(p, "BIOS update"); await p.waitForSelector(".rel:has-text('1817')");
    await p.waitForSelector(".card:has-text('ROG-STRIX-X870-I-GAMING-WIFI-ASUS-1805.CAP')");
    await p.locator(".rel", { hasText: "1817" }).locator("text=Download and check").click();
    await p.waitForSelector(".checked:has-text('passed every check')");
    await p.click("text=Put on F:…"); await p.waitForSelector(".dialog");
    await p.click(".dialog .btn.primary"); await p.waitForSelector(".banner.info:has-text('ROG-STRIX-X870-I-GAMING-WIFI-ASUS-1817.CAP')");
    await p.waitForSelector(".card:has-text('ROG-STRIX-X870-I-GAMING-WIFI-ASUS-1817.CAP')"); await p.waitForSelector(".steps:has-text('ASUS EZ Flash 3 Utility')"); await p.waitForSelector("button:has-text('Restart into the BIOS')");
  }],
  ["17-start-from-cmo", async (p) => {
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')");
    const ppt = p.locator('input[aria-label="PPT Limit [mW]"]'); await ppt.fill("230000"); await ppt.press("Enter");
    await p.click(".seedchip"); await p.waitForSelector(".dialog:has-text('Start from')");
    await p.click(".choice:has-text('An ASUS profile')"); await p.waitForSelector(".dialog:has-text('Discard 1 change')");
    await p.screenshot({ path: path.join(out, "17-start-from-cmo-discard.png") });
    await p.click(".dialog .btn.danger"); await p.waitForSelector(".seedchip[aria-label='Load (now: oc200co.CMO)']");
    if (await p.locator(".crow").count()) throw new Error("changes kept after a new starting point");
  }],
  ["18-copy-ai-tweaker", async (p) => {
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')"); await p.click(".subform:has(.t:text-is('Curve Optimizer'))");
    await p.locator('select[aria-label="Curve Optimizer"]').selectOption({ label: "Per Core" });
    await p.waitForSelector(".core .now:has-text('Ai Tweaker -30')");
    await p.click("text=Copy Ai Tweaker's values");
    await p.waitForSelector('input[aria-label="Core 0 Curve Optimizer"]');
    const v = await p.locator('input[aria-label="Core 4 Curve Optimizer"]').inputValue();
    if (v !== "-26") throw new Error(`core 4 shows ${v}`);
    const t = await p.locator(".crow .t").allTextContents();
    if (t.length !== 16) throw new Error(`expected 16 changes, got ${t.length}: ${t.join(", ")}`);
  }],
  ["20-copy-a-name", async (p) => {
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')");
    const row = p.locator(".setting", { hasText: "PPT Limit" }).first();
    await row.hover(); await row.locator(".copy").click();
    await p.waitForSelector(".setting .copy.done");
    const t = await p.evaluate(() => navigator.clipboard.readText());
    if (!t.startsWith("PPT Limit")) throw new Error("clipboard: " + t);
    await p.hover(".pagehead h1"); await p.click(".pagehead .copy");
    if (await p.evaluate(() => navigator.clipboard.readText()) !== "Precision Boost Overdrive") throw new Error("page title not copied");
  }],
  ["21-pin-a-page", async (p) => {
    await nav(p, "Ai Tweaker"); await p.click(".subform:has-text('DRAM Timing Control')");
    await p.click("button:has-text('Pin to overview')"); await p.waitForSelector("button.pinbtn:has-text('Pinned')");
    const on = await p.locator(".side .navrow.on").allTextContents();
    if (on.length !== 1 || !on[0].includes("DRAM Timing Control")) throw new Error("highlighted in the tree: " + JSON.stringify(on));
    const o = await p.evaluate(() => window.mockOverview);
    if (!o || !o.cards.some((c) => c.startsWith("form:"))) throw new Error("not saved: " + JSON.stringify(o));
    await nav(p, "Overview");
    const card = p.locator(".cell", { has: p.locator(".ctitle", { hasText: "DRAM Timing Control" }) });
    await card.locator(".lrow").first().waitFor();
    await card.locator("text=Open").click(); await p.waitForSelector("h1:has-text('DRAM Timing Control')");
  }],
  ["22-move-a-card", async (p) => {
    // With the pointer, by the grip: the card follows the pointer, empty cells show as slots; dropped on an empty
    // cell it goes there (its old cell stays empty), dropped on a card the two swap, dropped on the new row it opens one.
    await p.setViewportSize({ width: 1360, height: 1700 });
    await p.waitForSelector(".cell[data-card=profiles] h3");
    const box = (sel) => p.locator(sel).boundingBox();
    async function drag(id, x, y) {
      const g = await box(`.cell[data-card=${id}] h3`), c0 = await box(`.cell[data-card=${id}]`);
      const gx = g.x + 40, gy = g.y + g.height / 2;
      await p.mouse.move(gx, gy); await p.mouse.down();
      await p.mouse.move(gx + 20, gy + 20, { steps: 3 });
      await p.mouse.move(x, y, { steps: 8 });
      // The lifted card stays under the pointer, held at the point where it was grabbed.
      const l = await box(".cell.lifted");
      if (!l) throw new Error("no lifted card");
      if (Math.abs(l.x + (gx - c0.x) - x) > 6 || Math.abs(l.y + (gy - c0.y) - y) > 6) throw new Error(`lifted card not under the pointer: ${l.x},${l.y} for ${x},${y}`);
      if (!(await p.locator(".slot").count())) throw new Error("no slots while dragging");
      await p.mouse.up();
    }
    // Any column count: the grid geometry from the page, the free cell from the cards' places.
    const cols = await p.evaluate(() => getComputedStyle(document.querySelector(".grid")).gridTemplateColumns.split(" ").length);
    const grid = await box(".grid"), colW = (grid.width - 12 * (cols - 1)) / cols, rowH = (await box(".cell[data-card=bios]")).height;
    const at = (r, c) => [grid.x + c * (colW + 12) + colW / 2, grid.y + r * (rowH + 12) + rowH / 2];
    const places = async () => p.$$eval(".cell[data-card]", (es) => Object.fromEntries(es.map((e) => { const [r] = e.style.gridRow.split("/").map(Number); const g = e.style.gridColumn.split("/"); const c = Number(g[0]); const w = /span 2/.test(e.style.gridColumn) ? 2 : 1; return [e.dataset.card, [r - 1, c - 1, w]]; })));
    const free = (pl) => { const used = new Set(); let rows = 0; for (const [r, c, w] of Object.values(pl)) { for (let k = 0; k < w; k++) used.add(`${r},${c + k}`); rows = Math.max(rows, r + 1); } for (let r = 0; r < rows + 1; r++) for (let c = 0; c < cols; c++) if (!used.has(`${r},${c}`)) return [r, c]; };
    let pl = await places(); const f = free(pl), from = pl.bios;
    await drag("bios", ...at(f[0], f[1]));
    pl = await places();
    if (pl.bios[0] !== f[0] || pl.bios[1] !== f[1]) throw new Error(`bios to the empty cell ${f}: ${pl.bios}`);
    if (Object.values(pl).some(([r, c]) => r === from[0] && c === from[1])) throw new Error("the cell bios left is not empty");
    // Swap: cpu onto bios.
    const cpu0 = pl.cpu; await drag("cpu", ...at(pl.bios[0], pl.bios[1]));
    pl = await places();
    if (pl.cpu[0] !== f[0] || pl.cpu[1] !== f[1] || pl.bios[0] !== cpu0[0] || pl.bios[1] !== cpu0[1]) throw new Error(`swap: cpu ${pl.cpu}, bios ${pl.bios}`);
    // New row: memory below the last row.
    const last = Math.max(...Object.values(pl).map(([r]) => r));
    await drag("memory", ...at(last + 1, 0));
    pl = await places();
    if (pl.memory[0] !== last + 1 || pl.memory[1] !== 0) throw new Error(`memory to a new row: ${pl.memory}`);
    // The wide Curve Optimizer: while moving it, the target covers two cells and both cells it left are outlined.
    if (cols > 1) {
      const g = await box(".cell[data-card=co] h3"), c0 = await box(".cell[data-card=co]");
      await p.mouse.move(g.x + 40, g.y + g.height / 2); await p.mouse.down();
      await p.mouse.move(g.x + 70, g.y + 30, { steps: 3 }); await p.mouse.move(...at(last + 2, 0), { steps: 6 });
      const t = await box(".target"), origins = await p.locator(".slot.origin").count();
      await p.mouse.up();
      if (!t || Math.abs(t.width - (2 * colW + 12)) > 3) throw new Error("two-cell target: " + JSON.stringify(t));
      if (origins !== 2) throw new Error(`origin cells outlined: ${origins}`);
      void c0;
    }
    // The layout is kept for this column count.
    const o = await p.evaluate(() => window.mockOverview);
    if (JSON.stringify(o.layouts[String(cols)].memory) !== JSON.stringify([last + 1, 0])) throw new Error("not saved: " + JSON.stringify(o));
  }],
  ["23-remove-and-add-a-card", async (p) => {
    const cpu = p.locator(".cell[data-card=cpu]");
    await cpu.hover(); await cpu.locator("h3 .close").click();
    if (await p.locator(".cell[data-card=cpu]").count()) throw new Error("the CPU card is still there");
    await p.click(".addcard"); await p.click(".dialog .choice:has-text('CPU')");
    await p.waitForSelector(".cell[data-card=cpu]");
    const o = await p.evaluate(() => window.mockOverview);
    if (o.cards[o.cards.length - 1] !== "cpu") throw new Error("order " + JSON.stringify(o));
  }],
  ["24-snapshot-folder", async (p) => {
    await nav(p, "Snapshots"); await p.click(".folderline >> text=Change…");
    await p.waitForSelector(".folderline:has-text('E:\\\\BiosTuner snapshots')");
    if (await p.evaluate(() => window.mockSnapDir) !== "E:\\BiosTuner snapshots") throw new Error("not saved");
    await nav(p, "Settings"); await p.waitForSelector(".row:has-text('Snapshots folder') button:has-text('Default')");
  }],
  ["25-import-a-catalogue", async (p) => {
    await nav(p, "Settings"); await p.waitForSelector(".row:has-text('Available: BIOS 1805')");
    await p.click(".row:has-text('Settings catalogue') button:has-text('Import…')");
    await p.waitForSelector(".dialog:has-text('Catalogue for BIOS 1805 imported')"); await p.waitForSelector(".dialog button:has-text('Start BiosTuner again')");
    if (!(await p.evaluate(() => window.mockImported)).endsWith("settings-catalogue.json")) throw new Error("import path");
  }],
  ["26-guide", async (p) => {
    await p.waitForSelector(".guide:has-text('Load from USB')");
    await p.click(".guide .gclose");
    if (await p.locator(".guide").count()) throw new Error("guide still shown");
    if (await p.evaluate(() => window.mockGuideHidden) !== true) throw new Error("not saved");
  }],
  ["29-title-bar", async (p) => {
    for (const width of [1080, 1360, 1920]) {
      await p.setViewportSize({ width, height: 800 });
      const [l, s, r] = [await p.locator(".titlebar .app").boundingBox(), await p.locator(".titlebar .search").boundingBox(), await p.locator(".titlebar .seedchip").boundingBox()];
      if (s.x - (l.x + l.width) < 11.5 || r.x - (s.x + s.width) < 11.5) throw new Error(`${width}: search ${s.x}-${s.x + s.width}, title ends ${l.x + l.width}, Load starts ${r.x}`);
    }
    if ((await p.locator(".tbtn.write span").innerText()).trim() !== "Save") throw new Error("Save label");
    // Load and Save have one size, and the icon and label of each sit in the middle as a group.
    for (const width of [1080, 1360]) {
      await p.setViewportSize({ width, height: 800 });
      const boxes = [];
      for (const b of [".titlebar .seedchip", ".titlebar .tbtn.write"]) {
        const box = await p.locator(b).boundingBox(), svg = await p.locator(`${b} svg`).boundingBox(), span = await p.locator(`${b} span`).boundingBox();
        const left = svg.x - box.x, right = box.x + box.width - (span.x + span.width);
        if (Math.abs(left - right) > 1.5) throw new Error(`${b}: content off centre, ${left} left and ${right} right`);
        if (Math.abs((svg.y + svg.height / 2) - (span.y + span.height / 2)) > 1.5) throw new Error(`${b}: icon and label not on one line`);
        boxes.push(box);
      }
      if (Math.abs(boxes[0].width - boxes[1].width) > 0.5 || Math.abs(boxes[0].height - boxes[1].height) > 0.5) throw new Error(`Load ${boxes[0].width}x${boxes[0].height}, Save ${boxes[1].width}x${boxes[1].height}`);
    }
  }],
  ["27-card-grid", async (p) => {
    // The card layout's promises, at three and at two columns, with a pinned page: every card the same height, cards
    // in a row start at the same y, titles at the same offset inside, nothing cut off or overflowing.
    await nav(p, "Ai Tweaker"); await p.click(".subform:has-text('DRAM Timing Control')"); await p.click("button:has-text('Pin to overview')");
    await nav(p, "Overview"); await p.waitForSelector(".cell[data-card^='form:'] .lrow");
    for (const [width, hide] of [[1360, false], [1100, false], [1600, true]]) {
      await p.setViewportSize({ width, height: 860 });
      if (hide) await p.click('.tbtn[aria-label="Hide the changes"]');
      await p.waitForTimeout(200);
      const m = await p.$$eval(".grid .cell", (cells) => cells.map((c) => {
        const card = c.querySelector(".card"), r = card.getBoundingClientRect(), h3 = card.querySelector("h3").getBoundingClientRect();
        const over = [...card.querySelectorAll(".rows, .fill, .co, .big")].some((e) => e.scrollHeight > e.clientHeight + 1 || e.getBoundingClientRect().bottom > r.bottom - 8);
        return { id: c.dataset.card, top: Math.round(r.top), h: Math.round(r.height), title: Math.round(h3.top - r.top), over };
      }));
      const hs = new Set(m.map((x) => x.h)), ts = new Set(m.map((x) => x.title));
      if (hs.size !== 1) throw new Error(`${width}: card heights ${JSON.stringify(m.map((x) => [x.id, x.h]))}`);
      if (ts.size !== 1) throw new Error(`${width}: title offsets ${[...ts]}`);
      const rows = [...new Set(m.map((x) => x.top))].sort((a, b) => a - b);
      if (rows.some((t, k) => k && t - rows[k - 1] !== m[0].h + 12)) throw new Error(`${width}: row tops ${rows}`);
      const cut = await p.$$eval(".grid .cell", (cells) => cells.filter((c) => [...c.querySelectorAll(".cardfoot .ftext, .cbody .v, .big")].some((e) => e.scrollWidth > e.clientWidth + 1)).map((c) => c.dataset.card));
      if (cut.length) throw new Error(`${width}: values or footers cut in ${cut}`);
      const bad = m.filter((x) => x.over).map((x) => x.id);
      if (bad.length) throw new Error(`${width}: content cut off in ${bad}`);
    }
  }],
  ["28-card-footers", async (p) => {
    // Each card's footer line from the mocked BIOS, ASUS list, snapshots and profiles.
    const want = {
      bios: "Newer: 1817 beta", cpu: "Peak 47.3 W · 5.66 GHz", pbo: "Max boost 5.90 GHz · rated 5.70",
      co: "mean −22 · range −30…0 · AMD Overclocking Curve Optimizer: Disabled", memory: "EXPO I · Ai Tweaker", snapshots: "3 differ from now",
      profiles: "BIOS = oc200co.CMO",
    };
    for (const [id, t] of Object.entries(want)) await p.waitForSelector(`.cell[data-card=${id}] .cardfoot:has-text("${t}")`);
    await p.waitForSelector(`.cell[data-card=co] .big:has-text("Per Core")`);
    // The body starts under the title text, the footer at the icon: the same two x in every card.
    const xs = await p.$$eval(".grid .cell", (cs) => cs.map((c) => { const L = c.getBoundingClientRect().left, ic = c.querySelector("h3 svg").getBoundingClientRect(), t = c.querySelector("h3 .ctitle").getBoundingClientRect(), b = c.querySelector(".cbody .hl, .cbody .co"), f = c.querySelector(".cardfoot > :first-child"); return [Math.round(t.left - L), Math.round(b.getBoundingClientRect().left - L), Math.round(ic.left - L), Math.round(f.getBoundingClientRect().left - L)]; }));
    for (const x of xs) if (x[0] !== x[1] || x[2] !== x[3] || x[0] !== xs[0][0] || x[2] !== xs[0][2]) throw new Error("left edges (title, body, icon, footer) " + JSON.stringify(xs));
    // On hover the close button does not cover the Open link.
    const pbo = p.locator(".cell[data-card=pbo]"); await pbo.hover();
    const [x, o] = [await pbo.locator("h3 .close svg").boundingBox(), await pbo.locator("h3 .link").boundingBox()];
    if (x.x < o.x + o.width && x.x + x.width > o.x && x.y < o.y + o.height && x.y + x.height > o.y) throw new Error("close icon over Open");
  }],
  // Layout stability: nothing may move or change size on hover, on a change, on live samples or when data arrives.
  ["19-layout-stability", async (p) => {
    // Positions in the page's content (main's scroll added back), so scrolling to reach an element is not a "move".
    const rects = (sel) => p.$$eval(sel, (els) => { const sc = document.querySelector("main")?.scrollTop ?? 0; return els.map((e) => { const r = e.getBoundingClientRect(); return [Math.round(r.x * 2) / 2, Math.round((r.y + sc) * 2) / 2, Math.round(r.width * 2) / 2, Math.round(r.height * 2) / 2]; }); });
    const same = (what, a, b) => {
      if (a.length !== b.length) throw new Error(`${what}: ${a.length} elements, then ${b.length}`);
      a.forEach((r, i) => { if (r.some((v, k) => Math.abs(v - b[i][k]) > 0.5)) throw new Error(`${what} #${i} moved: ${r} -> ${b[i]}`); });
    };
    // Overview, measured while snapshots and profiles are still loading (MOCK_SLOW), then after, then during live samples.
    await p.waitForSelector(".card");
    const cards = ".grid .card, .grid .card .big, .grid .card .rows > span, .grid .card .lrow";
    const before = await rects(".grid .card");
    await p.waitForSelector(".card:has-text('before the BIOS update')");
    same("overview cards after loading", before, await rects(".grid .card"));
    const live0 = await rects(cards);
    const samples = [
      { package_w: 47.3, core_mhz: [5303], utility_pct: 4.8 }, { package_w: 151.9, core_mhz: [3000, 5711], utility_pct: 100.0 },
      { package_w: 8.1, core_mhz: [599], utility_pct: 0.4 }, { package_w: 199.8, core_mhz: [5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5800], utility_pct: 61.2, perf_limit_pct: 87 },
    ];
    for (const x of samples) {
      await p.evaluate((x) => window.mockEmit("live", { note: "", core_w: new Array(16).fill(1.1), perf_limit_pct: 100, samples: 2, ...x }), x);
      await p.waitForTimeout(60);
      same(`overview with package ${x.package_w} W`, live0, await rects(cards));
    }
    // Setting rows: hover each, then change values; no row may move.
    for (const [page, sub] of [["AMD Overclocking", "Manual CPU Overclocking"], ["AMD Overclocking", "Precision Boost Overdrive"], ["Boot", "Boot Configuration"]]) {
      await nav(p, page);
      if (sub) await p.click(`.subform:has-text('${sub}')`);
      await p.waitForSelector(".setting");
      await p.waitForTimeout(100);
      const rows = await rects(".setting");
      for (const r of await p.$$(".setting")) {
        await r.hover();
        same(`${sub ?? page} rows while hovering`, rows, await rects(".setting"));
      }
      await p.mouse.move(0, 0);
      if (sub === "Precision Boost Overdrive") {
        const ppt = p.locator('input[aria-label="PPT Limit [mW]"]'); await ppt.fill("230000"); await ppt.press("Enter");
        await p.locator('select[aria-label="Precision Boost Overdrive Scalar"]').selectOption({ label: "8X" });
        const tdc = p.locator('input[aria-label="TDC Limit [mA]"]'); await tdc.fill("abc"); await tdc.press("Enter");
        same("PBO rows after changes and an input error", rows, await rects(".setting"));
      }
    }
    // Per-core grid: an input error keeps the grid in place.
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')"); await p.click(".subform:has(.t:text-is('Curve Optimizer'))");
    await p.locator('select[aria-label="Curve Optimizer"]').selectOption({ label: "Per Core" });
    await p.waitForSelector(".core");
    const coreRects = await rects(".core");
    const c3 = p.locator('input[aria-label="Core 3 Curve Optimizer"]'); await c3.fill("+99"); await c3.press("Enter");
    same("per-core grid after an input error", coreRects, await rects(".core"));
    // BIOS update: the two cards keep their size while the status loads, and release rows on hover.
    await nav(p, "BIOS update");
    await p.waitForSelector(".top .card");
    const top0 = await rects(".top .card");
    await p.waitForSelector(".card:has-text('1805.CAP')");
    same("BIOS update cards after the status arrived", top0, await rects(".top .card"));
    await p.waitForSelector(".rel");
    const rel = await rects(".rel");
    for (const r of await p.$$(".rel")) { await r.hover(); same("release rows while hovering", rel, await rects(".rel")); }
  }, { slow: 300 }],
];

srv.listen(0, async () => {
  const port = srv.address().port;
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM || "/usr/bin/chromium", args: ["--no-sandbox"] });
  let failed = 0;
  for (const [name, act, opts] of views) {
    const ctx = await browser.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: scale, colorScheme: "dark", permissions: ["clipboard-read", "clipboard-write"] });
    const p = await ctx.newPage();
    const errors = [];
    p.on("pageerror", (e) => errors.push(String(e)));
    p.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
    if (opts?.slow) await p.addInitScript((ms) => { window.MOCK_SLOW = ms; }, opts.slow);
    try {
      await p.goto(`http://127.0.0.1:${port}/`);
      await p.waitForSelector(".side .navbtn");
      await act(p);
      await p.waitForTimeout(150);
      await p.screenshot({ path: path.join(out, `${name}.png`) });
      if (errors.length) throw new Error(errors.join("\n"));
      console.log("ok  ", name);
    } catch (e) {
      failed++;
      console.log("FAIL", name, String(e).split("\n").slice(0, 4).join(" | "));
      await p.screenshot({ path: path.join(out, `${name}-failed.png`) }).catch(() => {});
    }
    await ctx.close();
  }
  await browser.close();
  srv.close();
  process.exit(failed ? 1 : 0);
});
