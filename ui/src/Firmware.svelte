<script>
  // BIOS update: ASUS's versions for this board, download and check (SHA-256 from ASUS, capsule header, board),
  // then "capsule on disk": the firmware flashes it at the next restart and reports the result.
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import Icon from "./Icon.svelte";

  let { info, onrestart, onerror } = $props();

  let releases = $state(null);
  let listError = $state("");
  let status = $state(null);
  let busy = $state("");            // version being downloaded / staged
  let progress = $state(null);      // [done, total]
  let checked = $state(null);
  let confirm = $state(null);
  let showAll = $state(false);
  // Release notes: two lines, expanded only by clicking "more" (no size change on hover).
  let openDesc = $state({});
  let clampedDesc = $state({});
  function measure(el, key) {
    const check = () => { if (!openDesc[key]) { const c = el.scrollHeight > el.clientHeight + 1; if (c !== !!clampedDesc[key]) clampedDesc = { ...clampedDesc, [key]: c }; } };
    const ro = new ResizeObserver(check);
    ro.observe(el);
    check();
    return { destroy: () => ro.disconnect() };
  }

  const installed = $derived(info?.system?.bios ?? "");
  const vnum = (v) => Number(v);

  async function loadStatus() {
    try { status = await invoke("fw_status"); } catch (e) { status = { staged_error: String(e) }; }
  }
  async function loadList() {
    listError = "";
    try { releases = await invoke("fw_releases"); } catch (e) { listError = String(e); releases = []; }
  }
  onMount(() => {
    loadStatus();
    loadList();
    let un;
    listen("fw-progress", (e) => (progress = e.payload)).then((u) => (un = u));
    return () => un?.();
  });

  async function download(r) {
    busy = r.version; progress = null; checked = null;
    try { checked = await invoke("fw_download", { release: r }); } catch (e) { onerror(String(e)); }
    busy = ""; progress = null;
  }
  async function stage() {
    const c = confirm; confirm = null;
    busy = c.version;
    try { await invoke("fw_stage", { checked: c }); await loadStatus(); checked = null; } catch (e) { onerror(String(e)); }
    busy = "";
  }
  async function cancel() {
    try { await invoke("fw_cancel"); await loadStatus(); } catch (e) { onerror(String(e)); }
  }
  const fwTarget = $derived(status?.staged?.target);
  const staged = $derived(status?.staged?.flag && status?.staged?.files?.length);
  const stagedVersion = $derived(status?.staged?.files?.[0]?.replace(/^BiosTuner-/, "").replace(/\.cap$/i, "") ?? "");
  const shown = $derived((releases ?? []).filter((r, k) => showAll || k < 6 || r.version === installed));
  const pct = $derived(progress && progress[1] ? Math.round((100 * progress[0]) / progress[1]) : null);
</script>

<div class="page">
  <div class="pagehead">
    <div><h1>BIOS update</h1><div class="sub">ASUS’s BIOS versions for the {info?.system?.board}, flashed by the firmware itself at the next restart</div></div>
    <button class="btn" onclick={() => { loadList(); loadStatus(); }}><Icon name="restart" size={14} />Check again</button>
  </div>

  <div class="top">
    <section class="card">
      <h3><Icon name="chip" size={14} />Installed</h3>
      <div class="big">BIOS {installed}</div>
      <div class="kv">
        <span>Settings catalogues</span><span>{info?.catalogues?.join(", ")}</span>
        <span>BitLocker</span><span>{status?.bitlocker ?? "–"}</span>
<span title="The firmware reads \EFI\UpdateCapsule from the partition of BootNext's boot option, else of the first BootOrder option on an EFI system partition">Update read from</span><span title={fwTarget ? `${fwTarget.option.name} via ${fwTarget.via}` : ""}>{fwTarget ? `${fwTarget.option.description}, ${fwTarget.location}` : "–"}</span>
        {#if status?.last}<span>Last update by the firmware</span><span class:okc={status.last.status === 0} class:badc={status.last.status !== 0}>{status.last.status_text}</span><span>When</span><span>{status.last.processed} UTC</span>{/if}
      </div>
    </section>
    <section class="card" class:ready={staged}>
      <h3><Icon name="restart" size={14} />Next restart</h3>
      {#if !status}
        <div class="big muted">Checking…</div>
        <div class="note">Reading the firmware’s update state.</div>
      {:else if staged}
        <div class="big pend">Installs BIOS {stagedVersion}</div>
        <div class="note">The capsule is in \EFI\UpdateCapsule on {status.staged.target?.location ?? "the EFI system partition"} (boot option “{status.staged.target?.option?.description}”{status.staged.boot_next ? `, pinned with BootNext = ${status.staged.boot_next}` : ""}), where the firmware looks, and the firmware is told to flash it. After the restart BiosTuner removes whatever is left. The screen stays dark or shows ASUS’s progress for a few minutes; keep the power on.</div>
        <div class="acts"><button class="btn primary" onclick={() => onrestart(false)}><Icon name="restart" size={14} />Restart now</button><button class="btn" onclick={cancel}>Cancel the update</button></div>
      {:else if status?.staged_error}
        <div class="note">{status.staged_error}</div>
      {:else}
        <div class="big muted">Nothing to install</div>
        <div class="note">Download and check a version below; then it can be installed at the next restart.</div>
      {/if}
    </section>
  </div>

  {#if status?.cleanup && (status.cleanup.removed.length || status.cleanup.boot_next_cleared || status.cleanup.waiting)}
    <div class="banner info"><Icon name="check" /><div><b>Cleaned up after the update’s restart:</b>
      {status.cleanup.removed.length ? `removed ${status.cleanup.removed.join(", ")}` : "no capsule was left"}{status.cleanup.boot_next_cleared ? "; BootNext removed" : ""}.{#if status.cleanup.waiting} {status.cleanup.waiting}.{/if}</div></div>
  {:else if status?.cleanup_error}
    <div class="banner"><Icon name="warn" /><div><b>The clean-up after the update’s restart failed:</b> {status.cleanup_error}</div></div>
  {/if}
  {#if status?.staged?.elsewhere?.length}
    <div class="banner warn"><Icon name="warn" /><div><b>Old BiosTuner capsules on another EFI system partition, where the firmware does not look:</b> {status.staged.elsewhere.join(", ")}. Installing or cancelling removes them.</div></div>
  {/if}

  {#if checked}
    {@const ok = checked.sha256_matches && checked.capsule_ok && checked.board_matches}
    <div class="checked" class:bad={!ok}>
      <div class="ch-head"><Icon name={ok ? "check" : "warn"} /><b>BIOS {checked.version} {ok ? "passed every check" : "did not pass the checks"}</b></div>
      <div class="checks">
        <span class:okc={checked.sha256_matches} class:badc={!checked.sha256_matches}><Icon name={checked.sha256_matches ? "check" : "x"} size={12} />SHA-256 matches ASUS’s</span>
        <span class:okc={checked.capsule_ok} class:badc={!checked.capsule_ok}><Icon name={checked.capsule_ok ? "check" : "x"} size={12} />AMI signed capsule, sizes right</span>
        <span class:okc={checked.board_matches} class:badc={!checked.board_matches}><Icon name={checked.board_matches ? "check" : "x"} size={12} />for {checked.board_in_capsule || "?"} ({checked.project})</span>
      </div>
      <div class="mono small muted">{checked.sha256}</div>
      {#each checked.notes as n}<div class="small badc">{n}</div>{/each}
      {#if ok}<div class="acts"><button class="btn primary" onclick={() => (confirm = checked)} disabled={!!busy}>Install at the next restart…</button><button class="btn ghost" onclick={() => (checked = null)}>Not now</button></div>{/if}
    </div>
  {/if}

  <div class="sect"><h2>Versions from ASUS</h2>{#if releases?.length > 6}<button class="link" onclick={() => (showAll = !showAll)}>{showAll ? "Show fewer" : `Show all ${releases.length}`}</button>{/if}</div>
  {#if listError}
    <div class="banner bad"><Icon name="warn" /><div><b>ASUS’s list could not be read.</b><div class="muted">{listError}</div></div></div>
  {:else if !releases}
    <div class="emptybox">Asking ASUS…</div>
  {:else}
    <div class="list">
      {#each shown as r (r.version)}
        {@const cur = r.version === installed}
        <div class="row rel">
          <div class="ver"><b>{r.version}</b><span class="muted small">{r.date.replaceAll("/", "-")}</span></div>
          <div class="grow">
            <div class="chips">
              {#if cur}<span class="chip info">installed</span>{/if}
              {#if !r.release}<span class="chip warn" title="ASUS lists it as a beta (not marked as a release)">beta</span>{/if}
              {#if info?.catalogues?.includes(r.version)}<span class="chip ok" title="BiosTuner has the settings catalogue of this version">catalogue ready</span>{:else if vnum(r.version) > vnum(installed)}<span class="chip" title="After installing it, BiosTuner shows the settings but cannot write them until it has this version's catalogue">no catalogue yet</span>{/if}
              {#if vnum(r.version) < vnum(installed)}<span class="chip">older</span>{/if}
              <span class="muted small">{r.size}</span>
            </div>
            <div class="descbox"><div class="desc" class:open={openDesc[r.version]} use:measure={r.version}>{r.description}</div>
              {#if clampedDesc[r.version] || openDesc[r.version]}<button class="more" class:open={openDesc[r.version]} onclick={() => (openDesc = { ...openDesc, [r.version]: !openDesc[r.version] })}>{openDesc[r.version] ? "less" : "more"}</button>{/if}</div>
          </div>
          {#if busy === r.version}
            <div class="prog"><span class="muted small">{pct === null ? "Downloading…" : `${pct} %`}</span><div class="bar"><i style="width:{pct ?? 5}%"></i></div></div>
          {:else}
            <button class="btn" disabled={!!busy || cur} onclick={() => download(r)}>{cur ? "Installed" : "Download and check"}</button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
  <p class="muted small foot">If an update ever fails to start, ASUS’s BIOS FlashBack restores a BIOS from a USB stick without a working BIOS (rear panel button; the file needs BIOSRenamer’s name).</p>
</div>

{#if confirm}
  <div class="scrim" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) confirm = null; }}>
    <div class="dialog" role="dialog" aria-modal="true">
      <h3>Install BIOS {confirm.version} at the next restart?</h3>
      <ul>
        <li>BiosTuner saves a snapshot and a profile “Before BIOS {confirm.version}” of the current settings first.</li>
        <li>The capsule goes to {status?.staged?.target ? `${status.staged.target.location} (boot option “${status.staged.target.option.description}”)` : "the EFI system partition"}: the firmware reads updates from the partition of BootNext’s boot option, else of its first boot option. BootNext is set to that option, so the restart uses it even if the boot order changes. If that disk is missing at the restart, nothing is flashed; BiosTuner removes the capsule and BootNext at its next start.</li>
        <li>A BIOS update sets every setting back to its default. AMD Overclocking and Setup settings come back with the profile{info?.catalogues?.includes(confirm.version) ? "" : " once BiosTuner has this version’s catalogue"}; Ai Tweaker settings (LLC, VRM, voltages) come back by loading your .CMO in the BIOS (Tool › ASUS User Profile).</li>
        <li>If BitLocker protects the system drive, it is suspended for this one restart (the update changes what the TPM measures) and resumes by itself.</li>
        <li>The firmware checks ASUS’s signature before flashing. Keep the PC powered until Windows is back.</li>
        {#if vnum(confirm.version) < vnum(installed)}<li class="badc">This is older than the installed BIOS {installed}.</li>{/if}
      </ul>
      <div class="actions"><button class="btn" onclick={() => (confirm = null)}>Cancel</button><button class="btn primary" onclick={stage}>Install at the next restart</button></div>
    </div>
  </div>
{/if}

<style>
  .page { max-width: 1040px; margin: 0 auto; padding: 20px 28px 40px; display: flex; flex-direction: column; gap: 12px; }
  .pagehead { display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; }
  h1 { margin: 0; font-size: 20px; font-weight: 600; color: var(--strong); }
  .sub { color: var(--muted); font-size: 12px; margin-top: 2px; }
  .top { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .card { background: var(--panel); border: 1px solid var(--line-2); border-radius: 8px; padding: 14px 16px; display: flex; flex-direction: column; gap: 8px; }
  .card.ready { border-color: #6b5a3a; }
  .card h3 { margin: 0; font-size: 12px; font-weight: 600; color: var(--muted); display: flex; align-items: center; gap: 8px; text-transform: uppercase; letter-spacing: 0.05em; }
  .big { font-size: 22px; color: var(--strong); font-weight: 600; }
  .big.muted { color: var(--muted); font-size: 18px; }
  .pend { color: var(--pending) !important; }
  .kv { display: grid; grid-template-columns: auto 1fr; gap: 4px 16px; font-size: 12px; }
  .kv > :nth-child(odd) { color: var(--muted); }
  .kv > :nth-child(even) { text-align: right; }
  .note { font-size: 12px; color: var(--muted); line-height: 1.5; }
  .acts { display: flex; gap: 8px; margin-top: 4px; }
  .okc { color: var(--ok) !important; }
  .badc { color: var(--bad) !important; }
  .checked { border: 1px solid #2f6b45; border-radius: 8px; padding: 12px 16px; display: flex; flex-direction: column; gap: 6px; background: #1e2620; }
  .checked.bad { border-color: #7a2525; background: #2a1d1d; }
  .ch-head { display: flex; align-items: center; gap: 8px; color: var(--strong); }
  .ch-head :global(svg) { color: var(--ok); }
  .checked.bad .ch-head :global(svg) { color: var(--bad); }
  .checks { display: flex; gap: 16px; flex-wrap: wrap; font-size: 12px; }
  .checks span { display: inline-flex; align-items: center; gap: 4px; }
  .small { font-size: 12px; }
  .sect { display: flex; align-items: baseline; justify-content: space-between; margin-top: 6px; }
  .sect h2 { margin: 0; font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); font-weight: 600; }
  .link { all: unset; color: var(--accent-2); cursor: pointer; font-size: 12px; }
  .link:hover { text-decoration: underline; }
  .list { border: 1px solid var(--line-2); border-radius: 6px; overflow: hidden; }
  .row { display: flex; gap: 16px; align-items: center; padding: 10px 12px; border-bottom: 1px solid var(--line); background: var(--panel); }
  .row:last-child { border-bottom: 0; }
  .ver { display: flex; flex-direction: column; width: 86px; flex: none; }
  .ver b { color: var(--strong); font-size: 15px; font-weight: 600; }
  .grow { flex: 1; min-width: 0; }
  .chips { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
  .desc { color: var(--muted); font-size: 12px; margin-top: 3px; white-space: pre-line; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .desc { line-height: 18px; }
  .desc.open { display: block; overflow: visible; }
  .descbox { position: relative; }
  .more { all: unset; position: absolute; right: 0; bottom: 0; font-size: 11px; line-height: 18px; padding-left: 28px; color: var(--accent-2); cursor: pointer; background: linear-gradient(to right, transparent, var(--panel) 24px); }
  .more.open { position: static; padding-left: 0; background: none; }
  .more:hover { text-decoration: underline; }
  .prog { width: 150px; display: flex; flex-direction: column; gap: 4px; align-items: flex-end; }
  .bar { width: 100%; height: 4px; background: var(--line-2); border-radius: 2px; overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent-2); transition: width 0.2s; }
  .emptybox { padding: 14px 16px; border: 1px dashed var(--line-2); border-radius: 6px; color: var(--muted); font-size: 12px; }
  .banner { display: flex; gap: 10px; padding: 10px 14px; border: 1px solid #7a2525; border-radius: 6px; font-size: 12px; line-height: 1.5; }
  .banner :global(svg) { color: var(--bad); flex: none; }
  .banner.warn { border-color: #6b5b00; }
  .banner.info { border-color: #2f6b45; }
  .banner.info :global(svg) { color: var(--ok); }
  .banner.warn :global(svg) { color: var(--warn); }
  .foot { margin: 4px 2px 0; line-height: 1.5; }
  .muted { color: var(--muted); }
  .mono { font-family: "Cascadia Mono", Consolas, monospace; overflow-wrap: anywhere; }
  .scrim { position: fixed; inset: 0; z-index: 50; display: grid; place-items: center; padding: 16px; background: rgba(0, 0, 0, 0.55); }
  .dialog { width: min(520px, 100%); background: var(--panel); border: 1px solid var(--line-2); border-radius: 8px; padding: 20px; box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5); }
  .dialog h3 { margin: 0 0 10px; font-size: 15px; font-weight: 600; color: var(--strong); }
  .dialog ul { margin: 0 0 16px; padding-left: 18px; font-size: 13px; line-height: 1.55; display: grid; gap: 6px; }
  .dialog .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
