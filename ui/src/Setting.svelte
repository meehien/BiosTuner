<script>
  // One setting: its name and help on the left, the control on the right. A pending change shows a bar on the
  // left edge and the value it replaces; a value that differs from the BIOS default can be set back to it.
  // The row keeps its size whatever happens: help is two lines (expanded only by clicking "more"), and the line
  // under the control always exists and carries the range, the value being replaced or an input error.
  import Icon from "./Icon.svelte";
  import Copy from "./Copy.svelte";
  import { optionsOf, labelOf, unitOf, promptOf, fmtNum, matchParts } from "./lib.js";

  // locked: not part of a .CMO profile (or an ASUS text field without a number partner): shown only.
  let { item, value, pending, get, greyed = false, locked = false, onchange, query = "", path = "", onpath = null } = $props();

  const readonly = $derived(locked || item.kind === "password");
  const shown = $derived(pending !== undefined ? pending : value);
  const opts = $derived(optionsOf(item, get));
  const seg = $derived((item.kind === "oneof" || item.kind === "check") && opts.length >= 2 && opts.length <= 3 && opts.every((o) => o.label.length <= 14) && opts.some((o) => o.value === shown));
  const unit = $derived(unitOf(item));
  const isDefault = $derived(item.default === null || item.default === undefined || shown === item.default);
  const disabled = $derived(readonly || greyed || value === undefined);
  let draft = $state(null);
  let error = $state("");
  let open = $state(false);         // help expanded by the user
  let clamped = $state(false);      // help longer than two lines
  // Measures once the help is laid out (and when the row's width changes) whether the two-line clamp hides text.
  function measure(el) {
    const check = () => { if (!open) clamped = el.scrollHeight > el.clientHeight + 1; };
    const ro = new ResizeObserver(check);
    ro.observe(el);
    check();
    return { destroy: () => ro.disconnect() };
  }

  function pick(v) {
    error = "";
    onchange(item.id, v === value ? undefined : v);
  }

  // ASUS text fields (Ai Tweaker timings): "Auto" or a whole number; the number field beside it changes with it.
  function commitText() {
    if (draft === null) return;
    const t = String(draft).trim();
    draft = null;
    if (/^auto$/i.test(t)) { error = ""; onchange(item.id, value === "Auto" ? undefined : "Auto"); return; }
    if (!/^\d+$/.test(t)) { error = "Auto or a whole number"; return; }
    const v = String(Number(t));
    error = "";
    onchange(item.id, v === value ? undefined : v);
  }

  function commit() {
    if (draft === null) return;
    const t = String(draft).trim().replace(/[_,\s]/g, "");
    draft = null;
    if (t === "") return;
    if (!/^\d+$/.test(t)) { error = "a whole number"; return; }
    const v = Number(t);
    const lo = item.min ?? 0, hi = item.max ?? Number.MAX_SAFE_INTEGER, step = item.step ?? 0;
    if (v < lo || v > hi) { error = `${lo.toLocaleString("en-GB")} to ${hi.toLocaleString("en-GB")}`; return; }
    if (step > 1 && (v - lo) % step !== 0) { error = `in steps of ${step}`; return; }
    pick(v);
  }

  // The BIOS's help text, unless it only repeats the setting's name.
  const norm = (t) => (t ?? "").toLowerCase().replace(/[^a-z0-9]+/g, "");
  const help = $derived(norm(item.help) && norm(item.help) !== norm(item.prompt) ? item.help : "");
  const parts = $derived(matchParts(promptOf(item), query));
  const range = $derived(item.kind === "numeric" && item.max !== null && item.max < 4_000_000_000 ? `${(item.min ?? 0).toLocaleString("en-GB")} – ${item.max.toLocaleString("en-GB")}${item.step > 1 ? `, step ${item.step}` : ""}` : "");
</script>

<div class="setting copyhost" class:pending={pending !== undefined} class:ro={readonly} class:grey={greyed}>
  <div class="text">
    <div class="name">
      <span>{#if parts}{parts[0]}<mark>{parts[1]}</mark>{parts[2]}{:else}{promptOf(item)}{/if}</span>
      {#if readonly}<span class="lockicon" title={item.kind === "string" ? "Changed in the BIOS screen only (no number field to change with it)" : "Not part of a .CMO profile: change it in the BIOS screen"}><Icon name="lock" size={12} /></span>{/if}
      {#if !isDefault && pending === undefined}<span class="chip" title="BIOS default: {labelOf(item, item.default)}">changed</span>{/if}
      <Copy text={promptOf(item)} label="Copy “{promptOf(item)}”" />
    </div>
    {#if path}<button class="path" onclick={onpath}>{path}</button>{/if}
    {#if help}
      <div class="helpbox">
        <div class="help" class:open use:measure>{help}</div>
        {#if clamped || open}<button class="more" class:open onclick={() => (open = !open)}>{open ? "less" : "more"}</button>{/if}
      </div>
    {/if}
  </div>

  <div class="ctl">
    {#if item.kind === "string" && readonly}
      <span class="value mono">{value ?? ""}</span>
    {:else if item.kind === "string"}
      <input class="input mono txt" disabled={greyed} aria-label={item.prompt}
        value={draft ?? shown ?? ""}
        oninput={(e) => (draft = e.currentTarget.value)}
        onblur={commitText}
        onkeydown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") { draft = null; e.currentTarget.blur(); } }} />
    {:else if value === undefined}
      <span class="value muted">not readable</span>
    {:else if seg}
      <div class="seg" role="radiogroup" aria-label={item.prompt}>
        {#each opts as o (o.value)}
          <button role="radio" aria-checked={shown === o.value} class={{ on: shown === o.value }} {disabled} onclick={() => pick(o.value)}>{o.label}</button>
        {/each}
      </div>
    {:else if item.kind === "oneof" || item.kind === "check"}
      <select class="input sel" {disabled} value={shown} onchange={(e) => pick(Number(e.currentTarget.value))} aria-label={item.prompt}>
        {#if !opts.some((o) => o.value === shown)}<option value={shown}>{labelOf(item, shown)}</option>{/if}
        {#each opts as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
      </select>
    {:else if item.kind === "numeric"}
      <div class="num">
        <input class="input mono" {disabled} aria-label={item.prompt}
          value={draft ?? shown}
          oninput={(e) => (draft = e.currentTarget.value)}
          onblur={commit}
          onkeydown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") { draft = null; e.currentTarget.blur(); } }} />
        {#if unit}<span class="unit">{unit}</span>{/if}
      </div>
    {:else}
      <span class="value muted">{item.kind}</span>
    {/if}
    <!-- One line, always there: an input error, else the value a pending change replaces, else what the BIOS greys
         out, else the numeric range or the value in W/A. -->
    <div class="hint" class:err={!!error} class:pend={!error && pending !== undefined}
      title={pending !== undefined && !error ? `Starting point: ${labelOf(item, value)}; the new value goes into the next .CMO you save` : greyed && !readonly ? "The BIOS greys this out with the current settings" : ""}>
      {#if error}{error}{:else if pending !== undefined}was {labelOf(item, value)} · not saved{:else if greyed && !readonly}greyed out by the BIOS{:else if item.kind === "numeric" && value !== undefined}{#if unit === "mW" || unit === "mA"}{fmtNum(item, shown)}{:else}{range}{/if}{/if}
    </div>
  </div>

  <div class="acts">
    {#if pending !== undefined}
      <button class="iconbtn" title="Keep the current value" aria-label="Undo this change" onclick={() => pick(value)}><Icon name="x" size={14} /></button>
    {:else if !isDefault && !disabled}
      <button class="iconbtn" title="Set back to the BIOS default ({labelOf(item, item.default)})" aria-label="Set back to the default" onclick={() => pick(item.default)}><Icon name="undo" size={14} /></button>
    {/if}
  </div>
</div>

<style>
  .setting { --rowbg: var(--panel); display: grid; grid-template-columns: minmax(0, 1fr) 260px 28px; gap: 16px; align-items: center; padding: 10px 12px 10px 16px; background: var(--panel); border-bottom: 1px solid var(--line); position: relative; }
  .setting:last-child { border-bottom: 0; }
  @media (max-width: 1240px) { .setting { grid-template-columns: minmax(0, 1fr) 210px 28px; gap: 12px; } }
  .setting:hover { --rowbg: #282829; background: var(--rowbg); }
  .setting.pending::before { content: ""; position: absolute; left: 0; top: 6px; bottom: 6px; width: 3px; border-radius: 0 2px 2px 0; background: var(--pending); }
  .text { min-width: 0; }
  .name { color: var(--strong); display: flex; align-items: center; gap: 6px 8px; flex-wrap: wrap; min-height: 20px; }
  .ro .name { color: var(--text); }
  .grey .name { color: var(--muted); }
  .lockicon { color: var(--faint); display: grid; }
  mark { background: #613214; color: var(--strong); border-radius: 2px; }
  .help { color: var(--muted); font-size: 12px; line-height: 18px; margin-top: 2px; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .help.open { display: block; overflow: visible; }
  .helpbox { position: relative; }
  /* "more" sits over the end of the second line (no space of its own), "less" after the open text. */
  .more { all: unset; position: absolute; right: 0; bottom: 0; font-size: 11px; line-height: 18px; padding-left: 28px; color: var(--accent-2); cursor: pointer; background: linear-gradient(to right, transparent, var(--rowbg) 24px); }
  .more.open { position: static; padding-left: 0; background: none; }
  .more:hover { text-decoration: underline; }
  .path { all: unset; display: block; font-size: 11px; color: var(--accent-2); cursor: pointer; margin-top: 1px; }
  .path:hover { text-decoration: underline; }
  .ctl { display: flex; flex-direction: column; align-items: stretch; gap: 3px; }
  .sel { width: 100%; }
  .seg { display: flex; border: 1px solid var(--line-2); border-radius: 4px; overflow: hidden; height: 28px; }
  .seg button { flex: 1; border: 0; border-right: 1px solid var(--line-2); background: var(--bg); color: var(--muted); font-size: 12px; cursor: pointer; padding: 0 8px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .seg button:last-child { border-right: 0; }
  .seg button:hover:not(:disabled):not(.on) { background: var(--hover); color: var(--text); }
  .seg button.on { background: var(--accent-bg); color: var(--strong); box-shadow: inset 0 -2px 0 var(--accent); }
  .seg button:disabled { cursor: default; }
  .seg button:disabled.on { background: #2f3337; box-shadow: none; color: var(--text); }
  .num { display: flex; align-items: center; gap: 0; }
  .txt { text-align: right; }
  .num .input { flex: 1; text-align: right; }
  .num:has(.unit) .input { border-top-right-radius: 0; border-bottom-right-radius: 0; }
  .unit { height: 28px; display: grid; place-items: center; padding: 0 8px; border: 1px solid var(--line-2); border-left: 0; border-radius: 0 4px 4px 0; color: var(--muted); font-size: 12px; background: var(--panel-2); }
  .hint { font-size: 11px; line-height: 15px; height: 15px; color: var(--faint); text-align: right; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hint.pend { color: var(--pending); }
  .hint.err { color: var(--bad); }
  .value { text-align: right; color: var(--text); }
  .acts { display: grid; place-items: center; }
  .iconbtn { border: 0; background: transparent; color: var(--muted); width: 26px; height: 26px; display: grid; place-items: center; border-radius: 4px; cursor: pointer; }
  .iconbtn:hover { background: var(--hover); color: var(--text); }
</style>
