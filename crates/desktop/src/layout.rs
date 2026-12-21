//! Overview card placement: every card has a cell (row, column) in a grid of `cols` columns; a wide card takes its
//! cell and the one to its right. The user decides the cells; empty cells stay empty. One layout is kept per column
//! count. All functions are pure: they take a layout and return a new one.

use std::collections::{BTreeMap, HashMap};

/// card id -> (row, column)
pub type Layout = BTreeMap<String, (usize, usize)>;

/// Whether a card takes two columns (it does only when cols > 1).
pub fn is_wide(id: &str) -> bool {
    id == "co"
}

fn width(id: &str, cols: usize) -> usize {
    if is_wide(id) && cols > 1 { 2 } else { 1 }
}

/// The cells a card at (r, c) covers.
fn cells_of(id: &str, r: usize, c: usize, cols: usize) -> Vec<(usize, usize)> {
    (0..width(id, cols)).map(|k| (r, c + k)).collect()
}

/// The occupied cells of a layout: cell -> id.
pub fn occupancy(layout: &Layout, cols: usize) -> HashMap<(usize, usize), String> {
    let mut occ = HashMap::new();
    for (id, &(r, c)) in layout {
        for k in cells_of(id, r, c, cols) {
            occ.insert(k, id.clone());
        }
    }
    occ
}

/// Whether a card fits at (r, c): inside the columns and on cells that are free (or its own).
fn fits(occ: &HashMap<(usize, usize), String>, id: &str, r: usize, c: usize, cols: usize) -> bool {
    if c + width(id, cols) > cols {
        return false;
    }
    cells_of(id, r, c, cols).iter().all(|k| occ.get(k).is_none_or(|o| o == id))
}

/// The first cell in reading order where a card fits.
pub fn first_free(occ: &HashMap<(usize, usize), String>, id: &str, cols: usize) -> (usize, usize) {
    for r in 0.. {
        for c in 0..cols {
            if fits(occ, id, r, c, cols) {
                return (r, c);
            }
        }
    }
    unreachable!()
}

/// A valid layout for `ids` (in this order): cards keep their cells when those are valid and free; the others (new
/// cards, cards outside the columns, overlaps) go to the first free cell in reading order, in the order of `ids`.
pub fn normalise(layout: &Layout, ids: &[String], cols: usize) -> Layout {
    let mut out = Layout::new();
    let mut occ = HashMap::new();
    let mut later = vec![];
    let put = |out: &mut Layout, occ: &mut HashMap<(usize, usize), String>, id: &str, (r, c): (usize, usize)| {
        out.insert(id.to_string(), (r, c));
        for k in cells_of(id, r, c, cols) {
            occ.insert(k, id.to_string());
        }
    };
    for id in ids {
        match layout.get(id) {
            Some(&(r, c)) if fits(&occ, id, r, c, cols) => put(&mut out, &mut occ, id, (r, c)),
            _ => later.push(id),
        }
    }
    for id in later {
        let p = first_free(&occ, id, cols);
        put(&mut out, &mut occ, id, p);
    }
    out
}

/// A layout for a column count that has none yet: the cards of another layout in its reading order, each in the
/// first free cell.
pub fn from_reading_order(other: &Layout, ids: &[String], cols: usize) -> Layout {
    let mut order: Vec<(usize, &String)> = ids.iter().enumerate().collect();
    order.sort_by_key(|(k, id)| (other.get(*id).map(|p| (0, p.0, p.1)).unwrap_or((1, 0, 0)), *k));
    let ids: Vec<String> = order.into_iter().map(|(_, id)| id.clone()).collect();
    normalise(&Layout::new(), &ids, cols)
}

/// Moves card `id` to (r, c). A wide card is kept inside the columns. Cards on the target cells go to the cell the
/// moved card left when they fit there (a swap), else to the first free cell in reading order.
pub fn move_card(layout: &Layout, id: &str, r: usize, c: usize, cols: usize) -> Layout {
    let c = c.min(cols - width(id, cols));
    let from = layout.get(id).copied();
    let mut rest = layout.clone();
    rest.remove(id);
    let target = cells_of(id, r, c, cols);
    let hit: Vec<String> = rest.iter().filter(|(o, p)| cells_of(o, p.0, p.1, cols).iter().any(|k| target.contains(k))).map(|(o, _)| o.clone()).collect();
    let mut out = rest;
    out.insert(id.to_string(), (r, c));
    for o in &hit {
        out.remove(o);
    }
    let mut occ = occupancy(&out, cols);
    for o in &hit {
        let p = match from {
            Some((fr, fc)) if fits(&occ, o, fr, fc, cols) => (fr, fc),
            _ => first_free(&occ, o, cols),
        };
        out.insert(o.clone(), p);
        for k in cells_of(o, p.0, p.1, cols) {
            occ.insert(k, o.clone());
        }
    }
    out
}

/// Rows in use (the last occupied row + 1).
pub fn rows_of(layout: &Layout) -> usize {
    layout.values().map(|p| p.0 + 1).max().unwrap_or(0)
}

/// Columns of the overview: as many as fit at 230 px or more, 12 px apart.
pub fn cols_for(width: f32) -> usize {
    (((width + 12.0) / (230.0 + 12.0)).floor() as usize).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// No two cards on one cell, every card inside the columns.
    fn valid(l: &Layout, cols: usize) -> bool {
        let mut seen = std::collections::HashSet::new();
        l.iter().all(|(id, &(r, c))| c + width(id, cols) <= cols && cells_of(id, r, c, cols).into_iter().all(|k| seen.insert(k)))
    }

    #[test]
    fn default_layout_and_moves() {
        let cards = ids(&["bios", "cpu", "pbo", "co", "memory", "snapshots", "profiles"]);
        let l = normalise(&Layout::new(), &cards, 3);
        assert_eq!(l["bios"], (0, 0));
        assert_eq!(l["co"], (1, 0));
        assert_eq!(l["memory"], (1, 2));
        assert!(valid(&l, 3));
        // Swap: the card on the target cell takes the moved card's cell.
        let m = move_card(&l, "bios", 0, 2, 3);
        assert_eq!(m["bios"], (0, 2));
        assert_eq!(m["pbo"], (0, 0));
        // A new row below the last.
        let m = move_card(&l, "profiles", 3, 1, 3);
        assert_eq!(m["profiles"], (3, 1));
        assert_eq!(rows_of(&m), 4);
        // A wide card is kept inside the columns.
        let m = move_card(&l, "co", 2, 2, 3);
        assert_eq!(m["co"], (2, 1));
        assert!(valid(&m, 3));
        // One column: the wide card is one cell.
        let one = from_reading_order(&l, &cards, 1);
        assert!(valid(&one, 1));
        assert_eq!(one["co"], (3, 0));
    }

    /// 1500 random moves at 1 to 5 columns never put two cards on one cell (as build/layout-test.mjs did for the Tauri UI).
    #[test]
    fn random_moves_stay_valid() {
        let cards = ids(&["bios", "cpu", "pbo", "co", "memory", "snapshots", "profiles", "form:a", "form:b"]);
        let mut seed: u64 = 0x9e3779b97f4a7c15;
        let mut rnd = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for cols in 1..=5 {
            let mut l = normalise(&Layout::new(), &cards, cols);
            for _ in 0..300 {
                let id = &cards[rnd(cards.len())];
                let (r, c) = (rnd(rows_of(&l) + 1), rnd(cols));
                l = move_card(&l, id, r, c, cols);
                assert!(valid(&l, cols), "cols {cols}: {l:?}");
                assert_eq!(l.len(), cards.len());
                l = normalise(&l, &cards, cols);
                assert!(valid(&l, cols));
            }
        }
    }

    #[test]
    fn columns() {
        assert_eq!(cols_for(728.0), 3);
        assert_eq!(cols_for(484.0), 2);
        assert_eq!(cols_for(200.0), 1);
    }
}
