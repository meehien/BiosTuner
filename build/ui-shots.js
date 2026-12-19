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
  ["01-overview", async (p) => { await p.waitForSelector(".bars .barcol"); await p.waitForSelector(".card .note:has-text('Ai Tweaker')"); await p.waitForSelector(".card:has-text('47.3 W')"); if (await p.locator("text=HWiNFO").count()) throw new Error("HWiNFO still shown"); if (await p.locator("text=ryzen-smu").count()) throw new Error("ryzen-smu still shown"); }],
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
  ["06-search", async (p) => { await p.fill(".search input", "trfc"); await p.waitForSelector(".setting .path"); }],
  ["07-apply-dialog", async (p) => {
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')");
    const ppt = p.locator('input[aria-label="PPT Limit [mW]"]'); await ppt.fill("230000"); await ppt.press("Enter");
    await p.locator('select[aria-label="Precision Boost Overdrive Scalar"]').selectOption({ label: "8X" });
    await p.click(".tbtn.write"); await p.waitForSelector(".dialog:has-text('Write 2 settings')");
  }],
  ["08-written", async (p) => {
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')");
    const ppt = p.locator('input[aria-label="PPT Limit [mW]"]'); await ppt.fill("230000"); await ppt.press("Enter");
    await p.click(".tbtn.write"); await p.click(".dialog .btn.primary");
    await p.waitForSelector(".result:has-text('1 setting written')");
    const a = await p.evaluate(() => window.mockApplied);
    if (!a || a.length !== 1 || a[0].value !== 230000) throw new Error("applied " + JSON.stringify(a));
  }],
  ["09-boot-setup", async (p) => { await nav(p, "Boot"); await p.click(".subform:has-text('Boot Configuration')"); await p.waitForSelector(".setting:has-text('Bootup NumLock State')"); }],
  ["10-ai-tweaker", async (p) => { await nav(p, "Ai Tweaker"); await p.waitForSelector(".banner.info"); }],
  ["11-snapshots", async (p) => { await nav(p, "Snapshots"); await p.waitForSelector(".row"); await p.locator(".row", { hasText: "before applying" }).locator("text=Compare").click(); await p.waitForSelector(".diff .drow"); }],
  ["12-profiles", async (p) => { await nav(p, "Profiles"); await p.waitForSelector(".row:has-text('oc200co')"); }],
  ["13-settings", async (p) => { await nav(p, "Settings"); await p.waitForSelector(".row:has-text('CPU readings')"); if (await p.locator("text=ryzen-smu").count()) throw new Error("ryzen-smu still shown"); }],
  ["14-narrow", async (p) => { await p.setViewportSize({ width: 1080, height: 680 }); await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')"); await p.waitForSelector(".setting"); }],
  ["15-changes-hidden", async (p) => {
    await p.click('.tbtn[aria-label="Hide the changes"]');
    if (await p.locator("aside.changes").count()) throw new Error("the changes panel is still shown");
    await nav(p, "AMD Overclocking"); await p.click(".subform:has-text('Precision Boost Overdrive')");
    const ppt = p.locator('input[aria-label="PPT Limit [mW]"]'); await ppt.fill("230000"); await ppt.press("Enter");
    await p.waitForSelector(".tbtn.write:not([disabled]):has-text('Write 1')");
    await p.waitForSelector('.tbtn[aria-label="Show the changes"] .n');
    if (await p.evaluate(() => window.mockHidden) !== true) throw new Error("hidden state not saved");
  }],
  ["16-bios-update", async (p) => {
    await nav(p, "BIOS update"); await p.waitForSelector(".rel:has-text('1817')");
    await p.waitForSelector(".kv:has-text('UEFI OS, disk 1, partition 1')"); await p.waitForSelector(".banner.warn:has-text('disk 0, partition 1')"); await p.waitForSelector(".banner.info:has-text('BootNext removed')");
    await p.locator(".rel", { hasText: "1817" }).locator("text=Download and check").click();
    await p.waitForSelector(".checked:has-text('passed every check')");
    await p.click("text=Install at the next restart…"); await p.waitForSelector(".dialog:has-text('Install BIOS 1817')");
    await p.click(".dialog .btn.primary"); await p.waitForSelector(".card:has-text('Installs BIOS 1817')"); await p.waitForSelector(".note:has-text('disk 1, partition 1')"); await p.waitForSelector(".note:has-text('BootNext = Boot0004')");
    if (await p.locator(".banner.warn").count()) throw new Error("the old capsule warning stays after staging");
  }],
  ["17-open-cmo", async (p) => {
    await nav(p, "Profiles"); await p.click("text=Open an ASUS profile (.CMO)…");
    await p.waitForSelector(".dialog:has-text('ASUS profile oc200co.CMO')");
    await p.screenshot({ path: path.join(out, "17-open-cmo-dialog.png") });
    await p.click(".dialog .btn.primary:has-text('Add 16 to the changes')");
    const n = await p.locator(".crow").count(); if (n !== 16) throw new Error(`expected 16 changes, got ${n}`);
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
];

srv.listen(0, async () => {
  const port = srv.address().port;
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM || "/usr/bin/chromium", args: ["--no-sandbox"] });
  let failed = 0;
  for (const [name, act] of views) {
    const ctx = await browser.newContext({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: scale, colorScheme: "dark" });
    const p = await ctx.newPage();
    const errors = [];
    p.on("pageerror", (e) => errors.push(String(e)));
    p.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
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
