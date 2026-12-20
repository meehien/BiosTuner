// Unit tests of ui/src/layout.js (card placement): node build/layout-test.mjs. Exits 1 on the first failure.
import { normalise, move, fromReadingOrder, occupancy, rowsOf, readingOrder } from "../ui/src/layout.js";

const wide = (id) => id === "w";
const narrow = () => false;
let n = 0;
const eq = (what, a, b) => {
  n++;
  const norm = (x) => (x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort()) : x);
  if (JSON.stringify(norm(a)) !== JSON.stringify(norm(b))) { console.error(`FAIL ${what}\n  got  ${JSON.stringify(a)}\n  want ${JSON.stringify(b)}`); process.exit(1); }
};
const noOverlap = (what, l, cols, w) => {
  const seen = {};
  for (const [id, [r, c]] of Object.entries(l)) for (const k of w(id) && cols > 1 ? [`${r},${c}`, `${r},${c + 1}`] : [`${r},${c}`]) {
    if (seen[k]) { console.error(`FAIL ${what}: ${id} and ${seen[k]} share ${k}`); process.exit(1); }
    seen[k] = id;
  }
  n++;
};

// New cards fill reading order; valid cells are kept; an empty cell stays empty.
eq("fill", normalise({}, ["a", "b", "c", "d"], 3, narrow), { a: [0, 0], b: [0, 1], c: [0, 2], d: [1, 0] });
eq("keep gap", normalise({ a: [0, 0], b: [0, 2], c: [2, 1] }, ["a", "b", "c"], 3, narrow), { a: [0, 0], b: [0, 2], c: [2, 1] });
eq("new card into the gap", normalise({ a: [0, 0], b: [0, 2] }, ["a", "b", "x"], 3, narrow), { a: [0, 0], b: [0, 2], x: [0, 1] });
// Outside the columns or overlapping: moved to the first free cell.
eq("outside", normalise({ a: [0, 3], b: [0, 0] }, ["a", "b"], 3, narrow), { b: [0, 0], a: [0, 1] });
eq("overlap", normalise({ a: [0, 0], b: [0, 0] }, ["a", "b"], 3, narrow), { a: [0, 0], b: [0, 1] });
// Wide card: two cells, never past the last column.
eq("wide at the end wraps", normalise({}, ["a", "b", "w"], 3, wide), { a: [0, 0], b: [0, 1], w: [1, 0] });
noOverlap("wide", normalise({ w: [0, 1], a: [0, 2] }, ["w", "a"], 3, wide), 3, wide);
eq("wide in one column is narrow", normalise({}, ["w", "a"], 1, wide), { w: [0, 0], a: [1, 0] });

// Moves: to an empty cell (the old cell stays empty), a swap, a new row, a wide card.
const L = { a: [0, 0], b: [0, 1], c: [0, 2], d: [1, 0] };
eq("to empty cell", move(L, "d", 1, 2, 3, narrow), { a: [0, 0], b: [0, 1], c: [0, 2], d: [1, 2] });
eq("swap", move(L, "a", 0, 2, 3, narrow), { b: [0, 1], a: [0, 2], c: [0, 0], d: [1, 0] });
eq("new row", move(L, "b", 2, 1, 3, narrow), { a: [0, 0], c: [0, 2], d: [1, 0], b: [2, 1] });
const W = { w: [0, 0], a: [0, 2], b: [1, 0], c: [1, 1] };
noOverlap("wide onto two cards", move(W, "w", 1, 0, 3, wide), 3, wide);
eq("wide onto two cards: they take its cells", move(W, "w", 1, 0, 3, wide), { a: [0, 2], w: [1, 0], b: [0, 0], c: [0, 1] });
eq("wide clamped to the columns", move(W, "w", 2, 2, 3, wide).w, [2, 1]);
noOverlap("card onto wide", move(W, "b", 0, 1, 3, wide), 3, wide);

// Another column count: reading order of the other layout.
eq("3 to 2 columns", fromReadingOrder({ a: [0, 0], b: [0, 2], c: [1, 1] }, ["c", "b", "a"], 2, narrow), { a: [0, 0], b: [0, 1], c: [1, 0] });
eq("rows", rowsOf({ a: [0, 0], b: [3, 1] }), 4);
eq("reading order", readingOrder({ a: [1, 0], b: [0, 2], c: [0, 1] }), ["c", "b", "a"]);
eq("occupancy", occupancy({ w: [0, 1] }, 3, wide), { "0,1": "w", "0,2": "w" });

// Random moves never overlap and never leave the columns.
let seed = 7;
const rnd = (k) => ((seed = (seed * 1103515245 + 12345) % 2147483648) % k);
for (const cols of [1, 2, 3]) {
  const ids = ["w", "a", "b", "c", "d", "e"];
  let l = normalise({}, ids, cols, wide);
  for (let i = 0; i < 500; i++) {
    l = move(l, ids[rnd(ids.length)], rnd(5), rnd(cols), cols, wide);
    noOverlap(`random ${cols} columns, step ${i}`, l, cols, wide);
    for (const [id, [, c]] of Object.entries(l)) if (c < 0 || c + (wide(id) && cols > 1 ? 1 : 0) >= cols) { console.error(`FAIL ${id} outside at step ${i}`); process.exit(1); }
  }
}
console.log(`layout: ${n} checks passed`);
