// Overview card placement: every card has a cell (row, column) in a grid of `cols` columns; a wide card takes its
// cell and the one to its right. The user decides the cells; empty cells stay empty. One layout is kept per column
// count. All functions are pure: they take a layout and return a new one.
//
// A layout is { [id]: [row, col] }. `wide(id)` says whether a card takes two columns (only when cols > 1).

const key = (r, c) => `${r},${c}`;

// The cells a card at (r, c) covers.
function cellsOf(id, r, c, cols, wide) {
  return wide(id) && cols > 1 ? [key(r, c), key(r, c + 1)] : [key(r, c)];
}

// The occupied cells of a layout: cell key -> id.
export function occupancy(layout, cols, wide) {
  const occ = {};
  for (const [id, [r, c]] of Object.entries(layout)) for (const k of cellsOf(id, r, c, cols, wide)) occ[k] = id;
  return occ;
}

// Whether a card fits at (r, c): inside the columns and on cells that are free (or its own).
function fits(occ, id, r, c, cols, wide) {
  if (r < 0 || c < 0 || c + (wide(id) && cols > 1 ? 1 : 0) >= cols) return false;
  return cellsOf(id, r, c, cols, wide).every((k) => !occ[k] || occ[k] === id);
}

// The first cell in reading order where a card fits.
export function firstFree(occ, id, cols, wide) {
  for (let r = 0; ; r++) for (let c = 0; c < cols; c++) if (fits(occ, id, r, c, cols, wide)) return [r, c];
}

// A valid layout for `ids` (in this order): cards keep their cells when those are valid and free; the others (new
// cards, cards outside the columns, overlaps) go to the first free cell in reading order, in the order of `ids`.
export function normalise(layout, ids, cols, wide) {
  const out = {};
  const occ = {};
  const put = (id, r, c) => { out[id] = [r, c]; for (const k of cellsOf(id, r, c, cols, wide)) occ[k] = id; };
  const later = [];
  for (const id of ids) {
    const p = layout?.[id];
    if (p && fits(occ, id, p[0], p[1], cols, wide)) put(id, p[0], p[1]);
    else later.push(id);
  }
  for (const id of later) put(id, ...firstFree(occ, id, cols, wide));
  return out;
}

// A layout for a column count that has none yet: the cards of another layout in its reading order, each in the
// first free cell.
export function fromReadingOrder(other, ids, cols, wide) {
  const order = [...ids].sort((a, b) => {
    const pa = other?.[a] ?? [Infinity, 0], pb = other?.[b] ?? [Infinity, 0];
    return pa[0] - pb[0] || pa[1] - pb[1] || ids.indexOf(a) - ids.indexOf(b);
  });
  return normalise({}, order, cols, wide);
}

// Moves card `id` to (r, c). A wide card is kept inside the columns. Cards on the target cells go to the cell the
// moved card left when they fit there (a swap), else to the first free cell in reading order.
export function move(layout, id, r, c, cols, wide) {
  const w = wide(id) && cols > 1;
  c = Math.max(0, Math.min(c, cols - (w ? 2 : 1)));
  const from = layout[id];
  const rest = { ...layout };
  delete rest[id];
  const target = new Set(cellsOf(id, r, c, cols, wide));
  const hit = Object.keys(rest).filter((o) => cellsOf(o, ...rest[o], cols, wide).some((k) => target.has(k)));
  const out = { ...rest, [id]: [r, c] };
  for (const o of hit) delete out[o];
  const occ = occupancy(out, cols, wide);
  for (const o of hit) {
    const p = from && fits(occ, o, from[0], from[1], cols, wide) ? from : firstFree(occ, o, cols, wide);
    out[o] = p;
    for (const k of cellsOf(o, p[0], p[1], cols, wide)) occ[k] = o;
  }
  return out;
}

// Rows in use (the last occupied row + 1).
export function rowsOf(layout) {
  return Object.values(layout).reduce((n, [r]) => Math.max(n, r + 1), 0);
}

// Reading order of a layout (row, then column).
export function readingOrder(layout) {
  return Object.keys(layout).sort((a, b) => layout[a][0] - layout[b][0] || layout[a][1] - layout[b][1]);
}
