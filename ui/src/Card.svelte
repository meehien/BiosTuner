<script>
  // One overview card, drawn from data (App.svelte's cardOf): title row, headline (label, big value, caption), the
  // details as one group centred between the headline and the footer, and a footer line. Every size comes from the
  // variables on .card (size B), so all cards share one layout.
  //   c = { id, icon, title, src?, open?(), label?, big?, unit?, cap?, pend?, rows?: [{k, v, pend?, tip?, mono?}],
  //         list?: { items: [{k, v, go(), tip?}], more?: {n, go()} }, co?: { vals, ccd }, foot: [[text, bold?]],
  //         dot?: "ok"|"warn", act?: { label?, icon?, tip?, go(), busy? } }
  import Icon from "./Icon.svelte";
  let { c, onpress, onremove } = $props();
  const sign = (v) => (v > 0 ? `+${v}` : `${v}`);
</script>

<section class="card">
  <!-- Grip and title: press and drag to move the card. -->
  <span class="grip" role="presentation" title="Drag to move" onpointerdown={onpress}><Icon name="grip" size={12} /></span>
  <h3 title="Drag to move" onpointerdown={onpress}>
    <Icon name={c.icon} size={13} />
    <span class="ctitle" title={c.title}>{c.title}</span>
    {#if c.src}<span class="src" title={c.srcTip ?? ""}>{c.src}</span>{/if}
    <span class="hgap"></span>
    {#if c.open}<button class="link" onclick={c.open}>Open</button>{/if}
    <!-- Close: its own slot at the right edge of the title row, shown while the pointer is over the card. -->
    <button class="close" title="Remove from the overview" aria-label="Remove {c.title} from the overview" onclick={onremove}><Icon name="x" size={12} /></button>
  </h3>

  <div class="cbody">
    {#if c.label !== undefined}
      <div class="hl">
        <div class="lbl">{c.label}</div>
        <div class="big" class:pend={c.pend}>{c.big}{#if c.unit}<small>{c.unit}</small>{/if}</div>
        {#if c.cap}<div class="cap" title={c.cap}>{c.cap}</div>{/if}
      </div>
    {/if}
    {#if c.list}
      <div class="fill" data-fill={c.id}>
        <div class="rows">
          {#each c.list.items as it (it.k)}
            <button class="lrow fline" onclick={it.go} title={it.tip ?? ""}><span class="k">{it.k}</span><span class="v">{it.v}</span></button>
          {/each}
          {#if c.list.more}<button class="lrow fline more" onclick={c.list.more.go}><span class="k">+{c.list.more.n} more</span><span class="v"></span></button>{/if}
        </div>
      </div>
    {:else}
      <div class="sp"></div>
      {#if c.rows}
        <div class="rows">
          {#each c.rows as r (r.k)}<span class="k" title={r.tip ?? ""}>{r.k}</span><span class="v" class:pend={r.pend} class:mono={r.mono}>{r.v}</span>{/each}
        </div>
      {/if}
      {#if c.co}
        <!-- Curve Optimizer: one row of bars per CCD, from a zero line: orange above, blue below. -->
        <div class="co" class:pend={c.co.pend} class:wide={c.co.wide}>
          {#each c.co.ccd as group, g}
            <div class="brow" style="--n:{group.length}">
              <span class="ccd">CCD{g}</span>
              {#each group as [k, v]}
                <div class="bcell" title="Core {k}: {v ?? '?'}">
                  <div class="btrack">{#if v}<i class:neg={v < 0} style="height:{(Math.abs(v) / c.co.max) * 50}%; {v < 0 ? 'top' : 'bottom'}:50%"></i>{/if}<span class="bzero"></span></div>
                  <b class:neg={v < 0} class:posv={v > 0}>{v === undefined ? "?" : sign(v)}</b>
                  <span>{k}</span>
                </div>
              {/each}
            </div>
          {/each}
        </div>
      {/if}
      <div class="sp"></div>
    {/if}
  </div>

  <div class="cardfoot">
    {#if c.dot}<span class="dot {c.dot}"></span>{/if}
    <span class="ftext">{#each c.foot as [t, b]}{#if b}<b>{t}</b>{:else}{t}{/if}{/each}</span>
    {#if c.act}
      {#if c.act.icon}<button class="iconbtn act" title={c.act.tip ?? ""} aria-label={c.act.tip ?? c.act.label} disabled={c.act.busy} onclick={c.act.go}><Icon name={c.act.icon} size={12} /></button>
      {:else}<button class="link act" onclick={c.act.go}>{c.act.label}</button>{/if}
    {/if}
  </div>
</section>

<style>
  /* Size B. Title row on top; the body indented to the title text (icon + gap); the footer starts at the icon. */
  .card {
    --pad-x: 12px; --pad-t: 9px; --title: 11px; --title-h: 18px; --icon: 13px; --icon-gap: 8px; --lbl: 11px;
    --big: 20px; --big-lh: 24px; --unit: 12px; --row: 12px; --row-lh: 15px; --row-gap: 2px; --block: 8px;
    --foot-h: 28px; --foot: 11.5px;
    position: relative; height: 100%; box-sizing: border-box; overflow: hidden; display: flex; flex-direction: column;
    padding: var(--pad-t) var(--pad-x) 0; background: var(--panel); border: 1px solid var(--line-2); border-radius: 8px; min-width: 0;
  }
  h3 { margin: 0; height: var(--title-h); display: flex; align-items: center; gap: var(--icon-gap); font-size: var(--title); font-weight: 600; color: var(--muted); text-transform: uppercase; letter-spacing: 0.06em; cursor: grab; user-select: none; touch-action: none; white-space: nowrap; }
  h3 :global(svg) { flex: none; }
  .ctitle { overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .src { font-size: 10px; text-transform: none; letter-spacing: 0; font-weight: 400; color: var(--faint); border: 1px solid var(--line-2); border-radius: 8px; padding: 0 6px; flex: none; }
  .hgap { flex: 1; }
  .link { all: unset; color: var(--accent-2); cursor: pointer; font-size: calc(var(--title) + 1px); text-transform: none; letter-spacing: 0; font-weight: 400; flex: none; }
  .link:hover { text-decoration: underline; }
  /* The grip sits in the left padding, level with the title; it is the drag handle (as is the title). */
  .grip { position: absolute; left: 1px; top: calc(var(--pad-t) + 3px); width: 12px; height: 12px; display: grid; place-items: center; color: var(--faint); cursor: grab; opacity: 0; transition: opacity 0.1s; touch-action: none; }
  .card:hover .grip { opacity: 1; }
  .grip:hover { color: var(--accent-2); }
  .close { flex: none; width: 18px; height: 18px; margin-right: -3px; border: 0; border-radius: 4px; background: transparent; color: var(--muted); display: grid; place-items: center; cursor: pointer; padding: 0; opacity: 0; transition: opacity 0.1s; }
  .card:hover .close, .close:focus-visible { opacity: 1; }
  .close:hover { background: var(--hover); color: var(--text); }
  .iconbtn { border: 0; background: transparent; color: var(--muted); display: grid; place-items: center; cursor: pointer; padding: 0; }
  .iconbtn:hover { background: var(--hover); color: var(--text); }

  .cbody { flex: 1; min-height: 0; display: flex; flex-direction: column; padding-left: calc(var(--icon) + var(--icon-gap)); }
  .sp { flex: 1; min-height: var(--block); }
  .hl { margin-top: var(--block); min-width: 0; }
  .lbl, .cap { font-size: var(--lbl); line-height: 1.35; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .big { font-size: var(--big); line-height: var(--big-lh); color: var(--strong); font-weight: 600; letter-spacing: -0.01em; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .big small { font-size: var(--unit); font-weight: 400; color: var(--muted); letter-spacing: 0; margin-left: 5px; }
  .pend { color: var(--pending) !important; }
  .mono { font-family: var(--mono, ui-monospace, monospace); }
  /* Rows: the labels set the first column, values fill the rest, right-aligned and never cut. */
  .rows { display: grid; grid-template-columns: auto 1fr; gap: var(--row-gap) 16px; font-size: var(--row); line-height: var(--row-lh); }
  .k { color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; text-align: left; }
  .v { color: var(--text); white-space: nowrap; text-align: right; }
  /* A list (profiles, a pinned page): every row is one element spanning both columns (subgrid), so no rule can
     treat alternate rows differently; it fills the space under the headline and is cut by whole rows. */
  .fill { flex: 1; min-height: 0; overflow: hidden; display: flex; flex-direction: column; justify-content: center; margin: var(--block) 0; }
  .fill .rows { grid-template-columns: minmax(0, 1fr) auto; }
  .lrow { all: unset; display: grid; grid-column: 1 / -1; grid-template-columns: subgrid; cursor: pointer; }
  .lrow .k { color: var(--text); }
  .lrow:hover .k, .lrow:hover .v { color: var(--strong); }
  .lrow.more .k { color: var(--accent-2); }

  /* Curve Optimizer: thin bars from a zero line, one row per CCD. */
  .co { display: flex; flex-direction: column; }
  /* Two cells wide: the two CCD rows side by side. */
  .co.wide { flex-direction: row; gap: 16px; }
  .co.wide .brow { flex: 1; }
  .co.wide .brow + .brow { margin-top: 0; }
  /* One row per CCD, its name in the first column (the body's indent stays the left edge). */
  .brow { display: grid; grid-template-columns: 30px repeat(var(--n), 1fr); gap: 2px; align-items: center; }
  .brow + .brow { margin-top: 6px; }
  .ccd { font-size: 10px; color: var(--faint); align-self: center; }
  .bcell { display: flex; flex-direction: column; align-items: center; gap: 1px; min-width: 0; }
  .btrack { position: relative; width: 3px; height: 24px; background: #1d1d1d; border-radius: 2px; }
  .btrack i { position: absolute; left: 0; right: 0; background: var(--pos); border-radius: 2px; }
  .btrack i.neg { background: var(--neg); }
  .bzero { position: absolute; left: -7px; right: -7px; top: 50%; height: 1px; background: var(--line-2); }
  .bcell b { font-size: 11px; font-weight: 600; line-height: 13px; margin-top: 2px; color: var(--muted); }
  .bcell b.neg { color: var(--neg); } .bcell b.posv { color: var(--pos); }
  .co.pend .bcell b { color: var(--pending); }
  .bcell span { font-size: 9.5px; line-height: 11px; color: var(--faint); }

  .cardfoot { height: var(--foot-h); flex: none; display: flex; align-items: center; gap: 8px; margin: 0 calc(-1 * var(--pad-x)); padding: 0 var(--pad-x); border-top: 1px solid var(--line); font-size: var(--foot); color: var(--muted); white-space: nowrap; overflow: hidden; }
  .ftext { overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .ftext b { color: var(--text); font-weight: 600; }
  .act { margin-left: auto; flex: none; }
  .iconbtn.act { width: 20px; height: 20px; border-radius: 4px; }
  .dot { width: 6px; height: 6px; border-radius: 3px; flex: none; }
  .dot.ok { background: var(--ok); } .dot.warn { background: var(--warn); }

  /* Natural height (the grid measures it to set the row height): no stretching. */
  :global(.grid.measuring) .card { height: auto; }
  :global(.grid.measuring) .fill { flex: none; }
</style>
