//! Unit tests for the instruction-count gate's pure comparison and parsing logic.
#[path = "../benches/instrbench_check.rs"]
mod instrbench_check;

use instrbench_check::{Baseline, check, parse_cachegrind_ir};

fn baseline() -> Baseline {
    Baseline::from([("a".to_string(), 1000), ("b".to_string(), 2000)])
}

#[test]
fn no_regression_when_equal() {
    assert!(check(&baseline(), &baseline(), 10.0).is_empty());
}

#[test]
fn within_threshold_is_ok() {
    let mut cur = baseline();
    cur.insert("a".to_string(), 1100); // exactly +10%
    assert!(check(&baseline(), &cur, 10.0).is_empty());
}

#[test]
fn over_threshold_is_flagged() {
    let mut cur = baseline();
    cur.insert("b".to_string(), 2201);
    let regs = check(&baseline(), &cur, 10.0);
    assert_eq!(regs.len(), 1);
    assert_eq!(regs[0].target, "b");
    assert_eq!((regs[0].baseline, regs[0].current), (2000, 2201));
}

#[test]
fn improvements_and_unknown_targets_pass() {
    let mut cur = baseline();
    cur.insert("a".to_string(), 10);
    cur.insert("new".to_string(), u64::MAX);
    assert!(check(&baseline(), &cur, 0.0).is_empty());
}

#[test]
fn zero_baseline_regression_has_infinite_ratio() {
    let base = Baseline::from([("z".to_string(), 0)]);
    let cur = Baseline::from([("z".to_string(), 5)]);
    let regs = check(&base, &cur, 10.0);
    assert!(regs[0].ratio.is_infinite());
}

#[test]
fn parses_ir_only_summary() {
    let text = "desc: --cache-sim=no\ncmd: x\nevents: Ir\nfl=a.rs\nfn=f\n1 5\nsummary: 1975388\n";
    assert_eq!(parse_cachegrind_ir(text), Ok(1975388));
}

#[test]
fn parses_ir_from_multi_event_summary() {
    let text = "events: I1mr Ir D1mr\nsummary: 7 123 9\n";
    assert_eq!(parse_cachegrind_ir(text), Ok(123));
}

#[test]
fn rejects_malformed_output() {
    assert!(parse_cachegrind_ir("summary: 5\n").is_err());
    assert!(parse_cachegrind_ir("events: Dr\nsummary: 5\n").is_err());
    assert!(parse_cachegrind_ir("events: Ir\n").is_err());
    assert!(parse_cachegrind_ir("events: Ir\nsummary: x\n").is_err());
}
