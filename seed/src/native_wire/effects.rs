// Canonical replay over the exact exported two-value declaration.
// Changing spans or local names does not change the public contract.
use super::{array, parts, raw, text, J};
use crate::interface::ValueExport;
use std::collections::BTreeMap;

const VERSION: &str = "cinch/invocation/1";

fn var(t: &J) -> Option<&str> {
    let ("EVar", [v]) = parts(t).ok()? else {
        return None;
    };
    text(v).ok()
}

fn rule(decl: &J) -> Option<(String, String)> {
    let ("DFun", [name, clauses]) = parts(decl).ok()? else {
        return None;
    };
    let symbol = raw(text(name).ok()?).ok()?;
    let [clause] = array(clauses).ok()? else {
        return None;
    };
    let [pats, body] = array(clause).ok()? else {
        return None;
    };
    let [a, b] = array(pats).ok()? else {
        return None;
    };
    let ("PVar", [J::Str(f)]) = parts(a).ok()? else {
        return None;
    };
    let ("PVar", [J::Str(xs)]) = parts(b).ok()? else {
        return None;
    };
    if f == xs || f.is_empty() || xs.is_empty() {
        return None;
    }
    if var(body) == Some(xs) {
        return Some((symbol, "unused".into()));
    }
    Some((symbol, forwarding(body, f, xs)?))
}

fn forwarding(body: &J, f: &str, xs: &str) -> Option<String> {
    let ("EApp", [partial, last]) = parts(body).ok()? else {
        return None;
    };
    if var(last)? != xs {
        return None;
    }
    let ("EApp", [start, seed]) = parts(partial).ok()? else {
        return None;
    };
    if let Some(head) = var(start) {
        if var(seed)? == f && head != f && head != xs {
            return raw(head).ok();
        }
        return None;
    }
    let ("EApp", [head, cb]) = parts(start).ok()? else {
        return None;
    };
    let ("ELitInt", [J::Str(lit)]) = parts(seed).ok()? else {
        return None;
    };
    (lit == "0" && var(cb)? == f && raw(var(head)?).ok()? == "data/list.foldl")
        .then(|| "foldl".into())
}

pub(crate) fn section(native: &J, values: &[ValueExport]) -> Option<J> {
    let J::Obj(fields) = native else { return None };
    let defs: BTreeMap<_, _> = array(fields.get("declarations")?)
        .ok()?
        .iter()
        .filter_map(rule)
        .collect();
    let mut rows = vec![J::Str(VERSION.into())];
    let mut sorted: Vec<_> = values.iter().collect();
    sorted.sort_by_key(|v| &v.name);
    for v in sorted {
        if v.arity != 2 || v.resolved.is_none() {
            continue;
        }
        if let Some(claim) = defs.get(&v.symbol).filter(|claim| **claim != v.symbol) {
            rows.push(J::Arr(vec![
                J::Str(v.symbol.clone()),
                J::Str(claim.clone()),
            ]));
        }
    }
    (rows.len() > 1).then_some(J::Arr(rows))
}

pub(crate) fn replay(
    exports: &BTreeMap<String, J>,
    values: &[ValueExport],
) -> Option<BTreeMap<String, String>> {
    let Some(doc) = exports.get("effect_refinements") else {
        return Some(BTreeMap::new());
    };
    let (version, claims) = array(doc).ok()?.split_first()?;
    if text(version).ok()? != VERSION {
        return Some(BTreeMap::new());
    }
    if &section(exports.get("native_module")?, values)? != doc {
        return None;
    }
    claims
        .iter()
        .map(|row| {
            let [J::Str(name), J::Str(claim)] = array(row).ok()? else {
                return None;
            };
            Some((name.clone(), claim.clone()))
        })
        .collect()
}
