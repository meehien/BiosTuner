<script>
  // One setting: its name and help on the left, the control on the right. A pending change shows a bar on the
  // left edge and the value it replaces; a value that differs from the BIOS default can be set back to it.
  import Icon from "./Icon.svelte";
  import { optionsOf, labelOf, unitOf, promptOf, fmtNum, matchParts } from "./lib.js";

  let { item, value, pending, get, greyed = false, onchange, query = "", path = "", onpath = null } = $props();

  const readonly = $derived(item.route === "readonly" || item.kind === "string" || item.kind === "password");
  const shown = $derived(pending !== undefined ? pending : value);
  const opts = $derived(optionsOf(item, get));
  const seg = $derived((item.kind === "oneof" || item.kind === "check") && opts.length >= 2 && opts.length <= 3 && opts.every((o) => o.label.length <= 14) && opts.some((o) => o.value === shown));
  const unit = $derived(unitOf(item));
  const isDefault = $derived(item.default === null || item.default === undefined || shown === item.default);
  const disabled = $derived(readonly || greyed || value === undefined);
  let draft = $state(null);
  let error = $state("");

  function pick(v) {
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

  const parts = $derived(matchParts(promptOf(item), query));
  const range = $derived(item.kind === "numeric" && item.max !== null && item.max < 4_000_000_000 ? `${(item.min ?? 0).toLocaleString("en-GB")} – ${item.max.toLocaleString("en-GB")}${item.step > 1 ? `, step ${item.step}` : ""}` : "");
</script>

<div class="setting" class:pending={pending !== undefined} class:ro={readonly} class:grey={greyed}>
  <div class="text">
    <div class="name">
      <span>{#if parts}{parts[0]}<mark>{parts[1]}</mark>{parts[2]}{:else}{promptOf(item)}{/if}</span>
      {#if readonly}<span class="lockicon" title="The firmware does not let Windows change this: change it in the BIOS setup"><Icon name="lock" size={12} /></span>{/if}
      {#if !isDefault && pending === undefined}<span class="chip" title="BIOS default: {labelOf(item, item.default)}">changed</span>{/if}
    </div>
    {#if path}<button class="path" onclick={onpath}>{path}</button>{/if}
    {#if item.help}<div class="help">{item.help}</div>{/if}
    {#if pending !== undefined}<div class="was">now <b>{labelOf(item, value)}</b> · used after the next restart</div>{/if}
    {#if greyed && !readonly}<div class="was muted">The BIOS greys this out with the current settings.</div>{/if}
    {#if error}<div class="err">{error}</div>{/if}
  </div>

  <div class="ctl">
    {#if item.kind === "string"}
      <span class="value mono">{get.text?.(item.id) ?? ""}</span>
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
      <div class="hint">{#if unit === "mW" || unit === "mA"}{fmtNum(item, shown)}{:else}{range}{/if}</div>
    {:else}
      <span class="value muted">{item.kind}</span>
    {/if}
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
  .setting { display: grid; grid-template-columns: minmax(0, 1fr) 260px 28px; gap: 16px; align-items: center; padding: 10px 12px 10px 16px; background: var(--panel); border-bottom: 1px solid var(--line); position: relative; }
  .setting:last-child { border-bottom: 0; }
  @media (max-width: 1240px) { .setting { grid-template-columns: minmax(0, 1fr) 210px 28px; gap: 12px; } }
  .setting:hover { background: #282829; }
  .setting.pending::before { content: ""; position: absolute; left: 0; top: 6px; bottom: 6px; width: 3px; border-radius: 0 2px 2px 0; background: var(--pending); }
  .text { min-width: 0; }
  .name { color: var(--strong); display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .ro .name { color: var(--text); }
  .grey .name { color: var(--muted); }
  .lockicon { color: var(--faint); display: grid; }
  mark { background: #613214; color: var(--strong); border-radius: 2px; }
  .help { color: var(--muted); font-size: 12px; margin-top: 2px; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .setting:hover .help { -webkit-line-clamp: 6; line-clamp: 6; }
  .was { font-size: 12px; color: var(--pending); margin-top: 4px; }
  .was b { font-weight: 600; }
  .was.muted { color: var(--muted); }
  .err { font-size: 12px; color: var(--bad); margin-top: 4px; }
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
  .num .input { flex: 1; text-align: right; }
  .num:has(.unit) .input { border-top-right-radius: 0; border-bottom-right-radius: 0; }
  .unit { height: 28px; display: grid; place-items: center; padding: 0 8px; border: 1px solid var(--line-2); border-left: 0; border-radius: 0 4px 4px 0; color: var(--muted); font-size: 12px; background: var(--panel-2); }
  .hint { font-size: 11px; color: var(--faint); text-align: right; min-height: 15px; }
  .value { text-align: right; color: var(--text); }
  .acts { display: grid; place-items: center; }
  .iconbtn { border: 0; background: transparent; color: var(--muted); width: 26px; height: 26px; display: grid; place-items: center; border-radius: 4px; cursor: pointer; }
  .iconbtn:hover { background: var(--hover); color: var(--text); }
</style>
