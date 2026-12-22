//! Shared input handling: the whole input is a chart spec in either DSL.
use fulgur_chart::frontend::{self, ParseError};
use fulgur_chart::ir::ChartSpec;

/// Parses `data` like the CLI does: detect the DSL from the top-level keys
/// (Chart.js when unknown), non-strict. Invalid UTF-8 and parse errors are
/// fine; only panics, hangs and runaway allocation are findings.
pub fn parse(data: &[u8]) -> Option<ChartSpec> {
    let json = std::str::from_utf8(data).ok()?;
    let dsl = frontend::detect_dsl(json).unwrap_or("chartjs");
    match frontend::parse_with_error_kind(json, dsl, false) {
        Ok(spec) => Some(spec),
        Err(ParseError::Parse(_) | ParseError::Strict(_)) => None,
    }
}
