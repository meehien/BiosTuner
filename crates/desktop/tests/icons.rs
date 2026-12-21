//! Every icon stays inside its 16x16 box: each point a path command reaches, followed as SVG does (relative
//! commands count from the current point, `z` goes back to the start of the part). A part that starts with a
//! relative move after another part once put the handle of the magnifier outside the box (#24).

/// The points a path reaches, from its commands (M L H V A C S Q T Z, absolute and relative; arcs by their end
/// points, curves with their control points).
fn points(d: &str) -> Vec<(f64, f64)> {
    let mut toks: Vec<String> = vec![];
    let mut num = String::new();
    for ch in d.chars() {
        if ch.is_ascii_alphabetic() {
            if !num.is_empty() {
                toks.push(std::mem::take(&mut num));
            }
            toks.push(ch.to_string());
        } else if ch == '-' {
            if !num.is_empty() && !num.ends_with('e') {
                toks.push(std::mem::take(&mut num));
            }
            num.push(ch);
        } else if ch == '.' && num.contains('.') {
            toks.push(std::mem::take(&mut num));
            num.push(ch);
        } else if ch.is_ascii_digit() || ch == '.' {
            num.push(ch);
        } else if !num.is_empty() {
            toks.push(std::mem::take(&mut num));
        }
    }
    if !num.is_empty() {
        toks.push(num);
    }
    let (mut x, mut y, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0);
    let mut out = vec![];
    let mut cmd = 'M';
    let mut k = 0;
    let n = |k: &mut usize| -> f64 {
        let v = toks[*k].parse::<f64>().unwrap_or_else(|_| panic!("number {:?} in {d}", toks[*k]));
        *k += 1;
        v
    };
    while k < toks.len() {
        if toks[k].chars().all(|c| c.is_ascii_alphabetic()) {
            cmd = toks[k].chars().next().unwrap();
            k += 1;
            if cmd == 'z' || cmd == 'Z' {
                x = sx;
                y = sy;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let (bx, by) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                x = bx + n(&mut k);
                y = by + n(&mut k);
                sx = x;
                sy = y;
                // Further pairs after a move are lines.
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                x = bx + n(&mut k);
                y = by + n(&mut k);
            }
            'H' => x = bx + n(&mut k),
            'V' => y = by + n(&mut k),
            'A' => {
                for _ in 0..5 {
                    n(&mut k);
                }
                x = bx + n(&mut k);
                y = by + n(&mut k);
            }
            // Curves: their control points count too.
            'C' | 'S' | 'Q' | 'T' => {
                let pairs = match cmd.to_ascii_uppercase() {
                    'C' => 3,
                    'S' | 'Q' => 2,
                    _ => 1,
                };
                for _ in 0..pairs - 1 {
                    out.push((bx + n(&mut k), by + n(&mut k)));
                }
                x = bx + n(&mut k);
                y = by + n(&mut k);
            }
            c => panic!("command {c} in {d}"),
        }
        out.push((x, y));
    }
    out
}

fn check(name: &str, d: &str) {
    for (x, y) in points(d) {
        assert!((-0.01..=16.01).contains(&x) && (-0.01..=16.01).contains(&y), "{name}: ({x}, {y}) outside the box in {d}");
    }
}

#[test]
fn icons_stay_in_their_box() {
    let slint = include_str!("../ui/icons.slint");
    let mut n = 0;
    for line in slint.lines() {
        if let Some(rest) = line.trim().strip_prefix("out property <string> ") {
            let (name, d) = rest.split_once(": \"").unwrap();
            check(name, d.trim_end_matches("\";"));
            n += 1;
        }
    }
    let rs = include_str!("../src/app.rs");
    for line in rs.lines() {
        if let Some(rest) = line.strip_prefix("const ICON_") {
            let (name, d) = rest.split_once(": &str = \"").unwrap();
            check(name, d.trim_end_matches("\";"));
            n += 1;
        }
    }
    assert!(n > 50, "{n} icons read");
}

#[test]
fn the_old_magnifier_fails() {
    let old = "M2.5 7.0a4.5 4.5 0 1 0 9.0 0a4.5 4.5 0 1 0 -9.0 0z m10.4 10.4 3.8 3.8";
    assert!(std::panic::catch_unwind(|| check("search", old)).is_err());
}
