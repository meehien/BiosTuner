<script>
  // AMD Overclocking's per-core Curve Optimizer as one signed number per core (-12 = Negative 12), the way it is
  // tuned, instead of 32 separate sign and magnitude lines. Shows another menu's stored value (ref) next to each core.
  let { signs, mags, values, pending, ref = [], refLabel = "", disabled = false, onchange } = $props();

  const cur = (it) => (it.id in pending ? pending[it.id] : values[it.id]);
  function signed(k) {
    const s = cur(signs[k]), m = cur(mags[k]);
    if (s === undefined || m === undefined) return undefined;
    return s === 1 ? -m : m;
  }
  const changed = (k) => signs[k].id in pending || mags[k].id in pending;
  let drafts = $state({});
  let errors = $state({});

  function commit(k) {
    const t = drafts[k];
    delete drafts[k];
    drafts = { ...drafts };
    if (t === undefined) return;
    const v = Number(String(t).trim().replace(/^\+/, "").replace("−", "-"));
    const max = mags[k].max ?? 60;
    if (!Number.isInteger(v) || Math.abs(v) > max) { errors = { ...errors, [k]: `−${max} to +${max}` }; return; }
    errors = { ...errors, [k]: "" };
    onchange(signs[k].id, v < 0 ? 1 : 0);
    onchange(mags[k].id, Math.abs(v));
  }
  function step(k, d) {
    const v = signed(k) ?? 0;
    const max = mags[k].max ?? 60;
    const n = Math.max(-max, Math.min(max, v + d));
    onchange(signs[k].id, n < 0 ? 1 : 0);
    onchange(mags[k].id, Math.abs(n));
  }
</script>

<div class="cogrid">
  {#each signs as _, k}
    {@const v = signed(k)}
    <div class="core" class:pending={changed(k)}>
      <div class="head"><span class="cn">Core {k}</span>{#if ref[k] !== undefined}<span class="now" title="{refLabel}'s stored value">{refLabel} {ref[k] > 0 ? `+${ref[k]}` : ref[k]}</span>{/if}</div>
      <div class="edit">
        <button class="stp" {disabled} aria-label="Core {k} one lower" onclick={() => step(k, -1)}>−</button>
        <input class="input mono" {disabled} aria-label="Core {k} Curve Optimizer"
          value={drafts[k] ?? (v === undefined ? "" : v > 0 ? `+${v}` : String(v))}
          oninput={(e) => (drafts = { ...drafts, [k]: e.currentTarget.value })}
          onblur={() => commit(k)}
          onkeydown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "ArrowUp") { e.preventDefault(); step(k, 1); } if (e.key === "ArrowDown") { e.preventDefault(); step(k, -1); } }} />
        <button class="stp" {disabled} aria-label="Core {k} one higher" onclick={() => step(k, 1)}>+</button>
      </div>
      {#if errors[k]}<div class="err">{errors[k]}</div>{/if}
    </div>
  {/each}
</div>

<style>
  .cogrid { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; }
  .core { background: var(--panel); border: 1px solid var(--line-2); border-radius: 6px; padding: 8px 10px 10px; position: relative; }
  .core.pending { border-color: #6b5a3a; }
  .core.pending::before { content: ""; position: absolute; left: -1px; top: 8px; bottom: 8px; width: 3px; border-radius: 0 2px 2px 0; background: var(--pending); }
  .head { display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 6px; }
  .cn { color: var(--strong); font-size: 12px; font-weight: 600; }
  .now { color: var(--faint); font-size: 11px; }
  .edit { display: flex; height: 28px; }
  .edit .input { flex: 1; text-align: center; border-radius: 0; border-left: 0; border-right: 0; width: 0; }
  .stp { width: 28px; border: 1px solid var(--line-2); background: var(--panel-2); color: var(--muted); cursor: pointer; font-size: 14px; line-height: 1; padding: 0; }
  .stp:first-child { border-radius: 4px 0 0 4px; }
  .stp:last-child { border-radius: 0 4px 4px 0; }
  .stp:hover:not(:disabled) { background: var(--hover); color: var(--text); }
  .stp:disabled { cursor: default; opacity: 0.5; }
  .pending .input { color: var(--pending); }
  .err { font-size: 11px; color: var(--bad); margin-top: 4px; }
</style>
