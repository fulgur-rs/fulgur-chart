//! Pure, deterministic instruction-count comparison and cachegrind output
//! parsing, shared by the `instrbench` bench target and its unit tests.
//! No disk I/O, no subprocesses — just data in/out.
#![allow(dead_code)]

use std::collections::BTreeMap;

/// target name -> instructions executed (Ir) by that target alone.
/// BTreeMap keys keep the baseline JSON stable-ordered.
pub type Baseline = BTreeMap<String, u64>;

/// A target whose instruction count left the allowed band.
#[derive(Debug, Clone, PartialEq)]
pub struct Regression {
    pub target: String,
    pub baseline: u64,
    pub current: u64,
    pub ratio: f64,
}

/// Returns the targets whose count exceeds `baseline * (1 + threshold_pct/100)`.
/// Only targets present in BOTH maps are compared (missing-baseline handling is
/// the caller's responsibility).
pub fn check(baseline: &Baseline, current: &Baseline, threshold_pct: f64) -> Vec<Regression> {
    let factor = 1.0 + threshold_pct / 100.0;
    let mut out = Vec::new();
    for (target, &cur) in current {
        let Some(&base) = baseline.get(target) else {
            continue;
        };
        if (cur as f64) > (base as f64) * factor {
            let ratio = if base == 0 {
                f64::INFINITY
            } else {
                cur as f64 / base as f64
            };
            out.push(Regression {
                target: target.clone(),
                baseline: base,
                current: cur,
                ratio,
            });
        }
    }
    out
}

/// Extracts the total `Ir` (instructions executed) from a cachegrind output
/// file. With `--cache-sim=no` the only event is `Ir`, so the `summary:` line
/// holds a single number; with more events, `Ir` is the first column.
pub fn parse_cachegrind_ir(text: &str) -> Result<u64, String> {
    let events: Vec<&str> = text
        .lines()
        .find_map(|l| l.strip_prefix("events:"))
        .ok_or("cachegrind output has no `events:` line")?
        .split_whitespace()
        .collect();
    let ir_col = events
        .iter()
        .position(|e| *e == "Ir")
        .ok_or("cachegrind output does not record Ir")?;
    let summary = text
        .lines()
        .find_map(|l| l.strip_prefix("summary:"))
        .ok_or("cachegrind output has no `summary:` line")?;
    let v = summary
        .split_whitespace()
        .nth(ir_col)
        .ok_or("cachegrind `summary:` line is missing the Ir column")?;
    v.parse()
        .map_err(|_| format!("invalid Ir value in cachegrind summary: {v}"))
}
