//! The BIOS's own SuppressIf / GrayOutIf / DisableIf expressions, in postfix order as the setup forms store them:
//! ["eq", item, v] ["in", item, [v..]] ["eqid", a, b] ["ref", item] ["const", v] ["true"] ["false"] ["one"] ["zero"]
//! ["ones"] ["not"] ["and"] ["or"] ["=="] ["!="] [">="] [">"] ["<="] ["<"] ["&"] ["|"].
//! An item that is not in any store the program can read counts as 0, as an unset variable does in the setup.

use serde_json::Value;

use crate::catalog::{Cond, Item};

/// Evaluates one expression; `get` gives an item's current value.
pub fn eval(e: &[Value], get: &dyn Fn(&str) -> Option<u64>) -> bool {
    let mut st: Vec<u64> = Vec::new();
    let val = |v: &Value| get(v.as_str().unwrap_or("")).unwrap_or(0);
    for op in e {
        let Some(a) = op.as_array() else { continue };
        let name = a.first().and_then(|v| v.as_str()).unwrap_or("");
        let pop = |st: &mut Vec<u64>| st.pop().unwrap_or(0);
        match name {
            "eq" => {
                let v = a.get(2).and_then(|v| v.as_u64()).unwrap_or(0);
                st.push((val(&a[1]) == v) as u64)
            }
            "in" => {
                let x = val(&a[1]);
                let any = a.get(2).and_then(|v| v.as_array()).is_some_and(|l| l.iter().any(|v| v.as_u64() == Some(x)));
                st.push(any as u64)
            }
            "eqid" => st.push((val(&a[1]) == val(&a[2])) as u64),
            "ref" => st.push(val(&a[1])),
            "const" => st.push(a.get(1).and_then(|v| v.as_u64()).unwrap_or(0)),
            "true" | "one" => st.push(1),
            "false" | "zero" => st.push(0),
            "ones" => st.push(u64::MAX),
            "not" => {
                let x = pop(&mut st);
                st.push((x == 0) as u64)
            }
            "and" | "or" | "==" | "!=" | ">=" | ">" | "<=" | "<" | "&" | "|" => {
                let b = pop(&mut st);
                let x = pop(&mut st);
                st.push(match name {
                    "and" => (x != 0 && b != 0) as u64,
                    "or" => (x != 0 || b != 0) as u64,
                    "==" => (x == b) as u64,
                    "!=" => (x != b) as u64,
                    ">=" => (x >= b) as u64,
                    ">" => (x > b) as u64,
                    "<=" => (x <= b) as u64,
                    "<" => (x < b) as u64,
                    "&" => x & b,
                    _ => x | b,
                })
            }
            _ => st.push(0),
        }
    }
    st.last().copied().unwrap_or(0) != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Visibility {
    /// The setup screen would not show it.
    pub hidden: bool,
    /// Shown, not changeable in the setup screen.
    pub greyed: bool,
    /// An empty slot (hidden too).
    pub unused: bool,
    /// Data of the firmware (hidden too).
    pub internal: bool,
}

pub fn visibility(conds: &[Cond], get: &dyn Fn(&str) -> Option<u64>) -> Visibility {
    let mut v = Visibility::default();
    for c in conds {
        if eval(&c.e, get) {
            match c.t.as_str() {
                "grayout" => v.greyed = true,
                _ => v.hidden = true,
            }
        }
    }
    v
}

pub fn item_visibility(item: &Item, get: &dyn Fn(&str) -> Option<u64>) -> Visibility {
    let mut v = visibility(&item.cond, get);
    v.unused = item.unused_if_zero.as_deref().is_some_and(|k| get(k).unwrap_or(0) == 0);
    v.internal = item.internal;
    v.hidden |= v.unused || v.internal;
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn postfix() {
        let get = |id: &str| match id {
            "a" => Some(2),
            "b" => Some(5),
            _ => None,
        };
        assert!(eval(json!([["eq", "a", 2]]).as_array().unwrap(), &get));
        assert!(!eval(json!([["eq", "a", 2], ["not"]]).as_array().unwrap(), &get));
        assert!(eval(json!([["in", "b", [4, 5]], ["eq", "a", 1], ["or"]]).as_array().unwrap(), &get));
        assert!(eval(json!([["ref", "b"], ["const", 4], [">="]]).as_array().unwrap(), &get));
        assert!(!eval(json!([["ref", "b"], ["const", 4], ["<"]]).as_array().unwrap(), &get));
        assert!(eval(json!([["eq", "missing", 0]]).as_array().unwrap(), &get));
        assert!(eval(json!([["true"]]).as_array().unwrap(), &get));
    }
}
