<script>
  // A small copy button: puts `text` on the clipboard (to search a setting's name online) and shows a tick.
  import Icon from "./Icon.svelte";
  let { text, label = "Copy the name" } = $props();
  let done = $state(false);
  let timer;
  async function copy(e) {
    e.stopPropagation();
    try {
      await navigator.clipboard.writeText(text);
      done = true;
      clearTimeout(timer);
      timer = setTimeout(() => (done = false), 1200);
    } catch {
      done = false;
    }
  }
</script>

<button class="copy" class:done title={done ? "Copied" : label} aria-label={label} onclick={copy}><Icon name={done ? "check" : "copy"} size={12} /></button>

<style>
  .copy { flex: none; width: 20px; height: 20px; padding: 0; border: 0; border-radius: 4px; background: transparent; color: var(--faint); display: inline-grid; place-items: center; cursor: pointer; opacity: 0; transition: opacity 0.1s; }
  .copy:hover { color: var(--text); background: var(--hover); }
  .copy:focus-visible, .copy.done { opacity: 1; }
  .copy.done { color: var(--ok); }
  :global(.copyhost:hover) .copy { opacity: 1; }
</style>
