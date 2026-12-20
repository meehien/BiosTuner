// Catalogue helpers for the UI: the BIOS's conditions (the same postfix language as crates/core/src/cond.rs),
// value labels, menu paths and formatting.

/** Evaluates one postfix expression; get(id) gives an item's value (undefined counts as 0). */
export function evalExpr(e, get) {
  const st = [];
  const val = (id) => get(id) ?? 0;
  const pop = () => (st.length ? st.pop() : 0);
  for (const a of e) {
    switch (a[0]) {
      case "eq": st.push(val(a[1]) === a[2] ? 1 : 0); break;
      case "in": st.push(a[2].includes(val(a[1])) ? 1 : 0); break;
      case "eqid": st.push(val(a[1]) === val(a[2]) ? 1 : 0); break;
      case "ref": st.push(val(a[1])); break;
      case "const": st.push(a[1]); break;
      case "true": case "one": st.push(1); break;
      case "false": case "zero": st.push(0); break;
      case "ones": st.push(Number.MAX_SAFE_INTEGER); break;
      case "not": st.push(pop() ? 0 : 1); break;
      default: {
        const b = pop(), x = pop();
        const r = { and: x && b, or: x || b, "==": x === b, "!=": x !== b, ">=": x >= b, ">": x > b, "<=": x <= b, "<": x < b, "&": x & b, "|": x | b }[a[0]];
        st.push(r === undefined ? 0 : Number(r));
      }
    }
  }
  return !!(st.length ? st[st.length - 1] : 0);
}

/** {hidden, greyed} of a condition list. */
export function visibility(conds, get) {
  let hidden = false, greyed = false;
  for (const c of conds ?? []) {
    if (evalExpr(c.e, get)) {
      if (c.t === "grayout") greyed = true;
      else hidden = true;
    }
  }
  return { hidden, greyed };
}

/** The options an item shows now (options can have their own conditions). */
export function optionsOf(item, get) {
  return (item.options ?? []).filter((o) => !o[2] || !visibility(o[2], get).hidden).map((o) => ({ value: o[0], label: o[1] }));
}

export function labelOf(item, v) {
  if (v === undefined || v === null) return "–";
  if (typeof v === "string") return v;
  const o = (item.options ?? []).find((o) => o[0] === v);
  if (o) return o[1];
  return fmtNum(item, v);
}

/** A unit in the prompt ("PPT Limit [mW]") */
export function unitOf(item) {
  const m = /\[(mW|mA|mV|MHz|W|A|V|%|ns|C|°C|KHz|kHz)\]\s*$/.exec(item.prompt);
  return m ? m[1] : "";
}

export function fmtNum(item, v) {
  const u = unitOf(item);
  if (u === "mW" && v >= 1000) return v >= 999_000_000 ? "unlimited" : `${(v / 1000).toLocaleString("en-GB", { maximumFractionDigits: 1 })} W`;
  if (u === "mA" && v >= 1000) return v >= 999_000_000 ? "unlimited" : `${(v / 1000).toLocaleString("en-GB", { maximumFractionDigits: 1 })} A`;
  return v.toLocaleString("en-GB") + (u ? ` ${u}` : "");
}

export function promptOf(item) {
  return item.prompt.replace(/\s*\[(mW|mA|mV|MHz|W|A|V|%|ns|C|°C|KHz|kHz)\]\s*$/, "").trim();
}

export function fmtTime(t) {
  return new Date(t * 1000).toLocaleString("en-GB", { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function fmtAgo(t) {
  const s = Date.now() / 1000 - t;
  if (s < 90) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400 * 2) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86400)} days ago`;
}

/** Splits text for highlighting a search match: [[before, match, after]] or null. */
export function matchParts(text, q) {
  if (!q) return null;
  const i = text.toLowerCase().indexOf(q.toLowerCase());
  return i < 0 ? null : [text.slice(0, i), text.slice(i, i + q.length), text.slice(i + q.length)];
}
