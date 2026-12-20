<script>
  // 16 px stroke icons in the style of VS Code's Codicons (GarminSync's set, plus the ones BiosTuner needs).
  let { name, size = 16 } = $props();
  const paths = {
    overview: '<rect x="2" y="2" width="5" height="5" rx="1"/><rect x="9" y="2" width="5" height="5" rx="1"/><rect x="2" y="9" width="5" height="5" rx="1"/><rect x="9" y="9" width="5" height="5" rx="1"/>',
    chip: '<rect x="4" y="4" width="8" height="8" rx="1"/><path d="M6 1.5V4M8 1.5V4M10 1.5V4M6 12v2.5M8 12v2.5M10 12v2.5M1.5 6H4M1.5 8H4M1.5 10H4M12 6h2.5M12 8h2.5M12 10h2.5"/>',
    bolt: '<path d="M9 1.5 3.5 9H8l-1 5.5L12.5 7H8z" stroke-linejoin="round"/>',
    memory: '<rect x="1.5" y="4.5" width="13" height="6" rx="0.5"/><path d="M4 10.5v2M6.5 10.5v2M9 10.5v2M11.5 10.5v2M4 7h1.5M7 7h1.5M10 7h1.5"/>',
    sliders: '<path d="M2 4h12M2 8h12M2 12h12"/><circle cx="10" cy="4" r="1.6" fill="var(--panel)"/><circle cx="5.5" cy="8" r="1.6" fill="var(--panel)"/><circle cx="9" cy="12" r="1.6" fill="var(--panel)"/>',
    advanced: '<path d="M2.5 4h7M12 4h1.5M2.5 12h2M7 12h6.5"/><circle cx="10.5" cy="4" r="1.5"/><circle cx="5.5" cy="12" r="1.5"/><path d="M2.5 8h11"/>',
    monitor: '<path d="M1 8.5h3l2-5 3 9 2-4h4"/>',
    boot: '<path d="M8 1.8v5.4"/><path d="M4.6 3.6a5.5 5.5 0 1 0 6.8 0"/>',
    tool: '<path d="M10.5 1.8a3.3 3.3 0 0 0-3.2 4.3l-5.2 5.2a1.4 1.4 0 0 0 2 2l5.2-5.2a3.3 3.3 0 0 0 4.3-3.2l-2 1.2-1.7-1-.1-2z" stroke-linejoin="round"/>',
    lock: '<rect x="3.5" y="7" width="9" height="7" rx="1"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2"/>',
    layers: '<path d="M8 2 1.8 5.2 8 8.4l6.2-3.2z" stroke-linejoin="round"/><path d="M1.8 8 8 11.2 14.2 8M1.8 10.8 8 14l6.2-3.2" stroke-linejoin="round"/>',
    bookmark: '<path d="M4 2h8v12l-4-3-4 3z" stroke-linejoin="round"/>',
    history: '<path d="M2.5 8a5.5 5.5 0 1 0 1.6-3.9"/><path d="M2 2v3h3"/><path d="M8 5v3.2l2.2 1.4"/>',
    gear: '<path d="M8.00 2.60 L9.40 0.94 L10.76 1.35 L11.00 3.51 L11.82 4.18 L13.99 4.00 L14.65 5.24 L13.30 6.95 L13.40 8.00 L15.06 9.40 L14.65 10.76 L12.49 11.00 L11.82 11.82 L12.00 13.99 L10.76 14.65 L9.05 13.30 L8.00 13.40 L6.60 15.06 L5.24 14.65 L5.00 12.49 L4.18 11.82 L2.01 12.00 L1.35 10.76 L2.70 9.05 L2.60 8.00 L0.94 6.60 L1.35 5.24 L3.51 5.00 L4.18 4.18 L4.00 2.01 L5.24 1.35 L6.95 2.70Z" stroke-linejoin="round"/><circle cx="8" cy="8" r="2.3"/>',
    search: '<circle cx="7" cy="7" r="4.5"/><path d="m10.4 10.4 3.8 3.8"/>',
    chevron: '<path d="m6 3.5 4.5 4.5L6 12.5"/>',
    chevdown: '<path d="M3.5 6 8 10.5 12.5 6"/>',
    undo: '<path d="M4 6h6.5a3.5 3.5 0 0 1 0 7H6"/><path d="M6.5 3.5 4 6l2.5 2.5"/>',
    x: '<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>',
    check: '<path d="m3 8.5 3.2 3L13 4.5"/>',
    warn: '<path d="M8 1.8 14.6 13.5H1.4z" stroke-linejoin="round"/><path d="M8 6v4M8 11.6v.6"/>',
    info: '<circle cx="8" cy="8" r="6"/><path d="M8 7.2V11.5M8 4.6v.6"/>',
    restart: '<path d="M13 8a5 5 0 1 1-1.5-3.6"/><path d="M12 1.5v3h-3"/>',
    open: '<path d="M1.5 12.5V3h4l1.5 1.5H12V7"/><path d="M1.5 12.5 3.6 7H15l-2.1 5.5z" stroke-linejoin="round"/>',
    save: '<path d="M2.5 2.5h9l2 2v9h-11z" stroke-linejoin="round"/><path d="M5 2.5V6h5V2.5M4.5 13.5v-4h7v4"/>',
    folder: '<path d="M1.5 3.5h4.5l1.5 1.5h7v8h-13z"/>',
    plus: '<path d="M8 3v10M3 8h10"/>',
    trash: '<path d="M2.5 4h11M6 4V2.5h4V4M3.8 4l.7 9.5h7l.7-9.5M6.5 6.5v5M9.5 6.5v5"/>',
    compare: '<path d="M5.5 2v12M10.5 2v12"/><path d="M2 5h3.5M2 11h3.5M10.5 8H14"/>',
    eye: '<path d="M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8 12.1 12.5 8 12.5 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/>',
    thermo: '<path d="M6.5 9.2V3a1.5 1.5 0 0 1 3 0v6.2a3 3 0 1 1-3 0z"/><path d="M8 6v5"/>',
    download: '<path d="M8 2v8M4.5 6.5 8 10l3.5-3.5M2.5 13.5h11"/>',
    file: '<path d="M4 1.5h5l3 3v10H4z" stroke-linejoin="round"/><path d="M9 1.5v3h3"/>',
    panel: '<rect x="1.5" y="2.5" width="13" height="11" rx="1"/><path d="M10 2.5v11"/>',
    copy: '<rect x="5.5" y="5.5" width="8" height="8" rx="1"/><path d="M3.5 10.5h-1v-8h8v1"/>',
    pin: '<path d="M6 2h4l-.6 4.2L12 8.5H4l2.6-2.3z" stroke-linejoin="round"/><path d="M8 8.5V14"/>',
    pinned: '<path d="M6 2h4l-.6 4.2L12 8.5H4l2.6-2.3z" stroke-linejoin="round" fill="currentColor"/><path d="M8 8.5V14"/>',
    grip: '<circle cx="6" cy="4" r=".8" fill="currentColor"/><circle cx="10" cy="4" r=".8" fill="currentColor"/><circle cx="6" cy="8" r=".8" fill="currentColor"/><circle cx="10" cy="8" r=".8" fill="currentColor"/><circle cx="6" cy="12" r=".8" fill="currentColor"/><circle cx="10" cy="12" r=".8" fill="currentColor"/>',
    upload: '<path d="M8 10.5v-8M4.5 6 8 2.5 11.5 6M2.5 13.5h11"/>',
    min: '<path d="M3 8h10"/>',
    max: '<rect x="3.5" y="3.5" width="9" height="9"/>',
    restore: '<rect x="3.5" y="5.5" width="7" height="7"/><path d="M5.5 5.5v-2h7v7h-2"/>',
    close: '<path d="M3.5 3.5l9 9M12.5 3.5l-9 9"/>',
  };
</script>

<svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true">
  {@html paths[name] ?? ""}
</svg>
