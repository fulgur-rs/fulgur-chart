//! Deterministic instruction-count measurement + regression gate.
//!
//! Each target (the same set as `membench`: every case as SVG and as PNG) runs
//! in its own process under `valgrind --tool=cachegrind --cache-sim=no`, which
//! counts executed instructions (Ir). A no-op run that only does the shared
//! process setup is subtracted, so the number is the cost of that one render.
//! Instruction counts don't depend on runner load, unlike wall-clock time, so
//! this can gate CI where the criterion `render` bench cannot.
//!
//! Requires `valgrind` on PATH (Linux). Usage:
//!   cargo bench -p fulgur-chart --bench instrbench             # print current
//!   cargo bench -p fulgur-chart --bench instrbench -- --check  # gate vs baseline
//!   cargo bench -p fulgur-chart --bench instrbench -- --update # rewrite baseline
//!   ... -- --check --threshold 15   # custom % threshold (default 10)
//!   ... -- --filter line            # only targets whose name contains `line`
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[path = "cases.rs"]
mod cases;
#[path = "instrbench_check.rs"]
mod instrbench_check;
#[path = "membench_targets.rs"]
mod membench_targets;

use instrbench_check::{Baseline, check, parse_cachegrind_ir};

const DEFAULT_THRESHOLD_PCT: f64 = 10.0;
/// Child-mode flag: run one target (or nothing, for `NOOP`) and exit.
const RUN_ONE: &str = "--run-one";
const NOOP: &str = "__noop";

fn baseline_path() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/benches/instrbench_baseline.json"
    ))
}

/// Child mode, run under cachegrind. Does the same one-time setup for every
/// target (font registration, shaping context) so that subtracting the `NOOP`
/// run leaves only the render itself.
fn run_one(name: &str) -> ExitCode {
    std::hint::black_box(fulgur_chart::text::FontContext::default_font().shape("warmup", 12.0));
    let cases = cases::all();
    if name == NOOP {
        std::hint::black_box(&cases);
        return ExitCode::SUCCESS;
    }
    let targets = membench_targets::all(&cases);
    let Some(target) = targets.iter().find(|t| t.name == name) else {
        eprintln!("error: unknown target {name}");
        return ExitCode::FAILURE;
    };
    match membench_targets::render(target) {
        Ok(out) => {
            std::hint::black_box(out);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: target {name} failed to render: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Runs this binary in child mode under cachegrind and returns total Ir.
fn cachegrind_ir(exe: &Path, name: &str, out_dir: &Path) -> Result<u64, String> {
    let out_file = out_dir.join(format!("cachegrind.{name}.out"));
    let status = Command::new("valgrind")
        .arg("--tool=cachegrind")
        .arg("--cache-sim=no")
        .arg(format!("--cachegrind-out-file={}", out_file.display()))
        .arg("--quiet")
        .arg(exe)
        .arg(RUN_ONE)
        .arg(name)
        .status()
        .map_err(|e| format!("failed to run valgrind (is it installed?): {e}"))?;
    if !status.success() {
        return Err(format!("valgrind run for {name} failed: {status}"));
    }
    let text = std::fs::read_to_string(&out_file)
        .map_err(|e| format!("failed to read {}: {e}", out_file.display()))?;
    let _ = std::fs::remove_file(&out_file);
    parse_cachegrind_ir(&text)
}

fn measure(filter: Option<&str>) -> Result<Baseline, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let out_dir = std::env::temp_dir().join(format!("instrbench-{}", std::process::id()));
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let cases = cases::all();
    let names: Vec<String> = membench_targets::all(&cases)
        .into_iter()
        .map(|t| t.name)
        .filter(|n| filter.is_none_or(|f| n.contains(f)))
        .collect();

    let noop = cachegrind_ir(&exe, NOOP, &out_dir)?;
    let mut out = Baseline::new();
    for name in names {
        let total = cachegrind_ir(&exe, &name, &out_dir)?;
        out.insert(name, total.saturating_sub(noop));
    }
    let _ = std::fs::remove_dir(&out_dir);
    Ok(out)
}

fn read_baseline(path: &Path) -> Result<Baseline, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("failed to read baseline file: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("failed to parse baseline JSON: {e}"))
}

fn write_baseline(path: &Path, b: &Baseline) {
    let json = serde_json::to_string_pretty(b).expect("serialize baseline");
    std::fs::write(path, format!("{json}\n")).expect("write baseline");
}

fn print_table(current: &Baseline, baseline: Option<&Baseline>) {
    println!(
        "{:<28} {:>16} {:>12}",
        "target", "instructions", "vs_baseline"
    );
    for (name, &cur) in current {
        let vs = match baseline.and_then(|b| b.get(name)) {
            Some(&base) if base > 0 => {
                format!("{:+.1}%", (cur as f64 / base as f64 - 1.0) * 100.0)
            }
            Some(_) => "n/a".to_string(),
            None => "(new)".to_string(),
        };
        println!("{name:<28} {cur:>16} {vs:>12}");
    }
}

/// Value following `flag`, if the flag is present. A flag without a value
/// (missing, or followed by another `--option`) is an error so a typo can't
/// silently change what is measured or gated.
fn flag_value<'a>(args: &'a [String], flag: &str) -> Result<Option<&'a str>, String> {
    match args.iter().position(|a| a == flag) {
        None => Ok(None),
        Some(i) => match args.get(i + 1) {
            Some(v) if !v.starts_with("--") => Ok(Some(v.as_str())),
            _ => Err(format!("{flag} requires a value")),
        },
    }
}

/// `--threshold N` (percent). An unparsable or negative value is a hard error
/// rather than a fallback, so a typo can't silently relax the gate.
fn parse_threshold(args: &[String]) -> Result<f64, String> {
    let Some(v) = flag_value(args, "--threshold")? else {
        return Ok(DEFAULT_THRESHOLD_PCT);
    };
    let n: f64 = v
        .parse()
        .map_err(|_| format!("invalid --threshold value: {v}"))?;
    if !n.is_finite() || n < 0.0 {
        return Err(format!(
            "--threshold must be a non-negative number, got {v}"
        ));
    }
    Ok(n)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == RUN_ONE) {
        return match args.get(i + 1) {
            Some(name) => run_one(name),
            None => {
                eprintln!("error: {RUN_ONE} requires a target name");
                ExitCode::FAILURE
            }
        };
    }
    // `cargo bench` passes `--bench` to harness=false targets; ignore it.
    let do_update = args.iter().any(|a| a == "--update");
    let do_check = args.iter().any(|a| a == "--check");
    let (threshold, filter) = match (parse_threshold(&args), flag_value(&args, "--filter")) {
        (Ok(t), Ok(f)) => (t, f),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    if do_update && filter.is_some() {
        eprintln!("error: --update rewrites the whole baseline; drop --filter");
        return ExitCode::FAILURE;
    }
    let path = baseline_path();

    let current = match measure(filter) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    if current.is_empty() {
        eprintln!(
            "error: no targets matched --filter {}",
            filter.unwrap_or("")
        );
        return ExitCode::FAILURE;
    }

    if do_update {
        write_baseline(&path, &current);
        println!("baseline written to {}", path.display());
        print_table(&current, None);
        return ExitCode::SUCCESS;
    }

    if do_check {
        let baseline = match read_baseline(&path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!(
                    "error: {e} (at {}); run with --update and commit it",
                    path.display()
                );
                return ExitCode::FAILURE;
            }
        };
        print_table(&current, Some(&baseline));

        // A new target needs a baseline entry. A stale entry for a removed case
        // is tolerated; the next `--update` drops it.
        let missing: Vec<&String> = current
            .keys()
            .filter(|k| !baseline.contains_key(*k))
            .collect();
        let regressions = check(&baseline, &current, threshold);

        if !missing.is_empty() {
            eprintln!(
                "error: {} target(s) missing from baseline: {:?}; run --update and commit",
                missing.len(),
                missing
            );
        }
        for r in &regressions {
            eprintln!(
                "REGRESSION {}: instructions {} -> {} ({:.2}x, threshold +{:.0}%)",
                r.target, r.baseline, r.current, r.ratio, threshold
            );
        }
        if missing.is_empty() && regressions.is_empty() {
            println!("instruction-count check OK (threshold +{threshold:.0}%)");
            return ExitCode::SUCCESS;
        }
        return ExitCode::FAILURE;
    }

    print_table(&current, None);
    ExitCode::SUCCESS
}
