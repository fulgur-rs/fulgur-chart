use super::*;

fn run(source: &str, value: f64) -> Result<Option<String>, String> {
    Formatter::parse(source)?.call(&Value::Num(value))
}

/// Expected values come from Node.js (`tools/jsexpr-cases.mjs`). `JSEXPR_CASES` names
/// another file of cases, such as randomly generated ones.
#[test]
fn matches_node() {
    let cases = match std::env::var("JSEXPR_CASES") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("../tests/fixtures/jsexpr_cases.json").to_owned(),
    };
    let cases: Vec<(String, String, Option<String>)> = serde_json::from_str(&cases).unwrap();
    let mut failures = Vec::new();
    for (source, input, expected) in &cases {
        let value = if input == "null" {
            Value::Null
        } else if input.starts_with('"') {
            Value::Str(serde_json::from_str(input).unwrap())
        } else {
            Value::Num(input.parse().unwrap())
        };
        let actual = Formatter::parse(source).and_then(|f| f.call(&value));
        if actual.as_ref() != Ok(expected) {
            failures.push(format!("{source} ({input}): {actual:?}, Node {expected:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(20)].join("\n")
    );
}

#[test]
fn rejects_what_is_outside_the_subset() {
    for (source, message) in [
        ("x", "expected"),
        ("", "expected"),
        ("v => process", "unknown identifier"),
        ("v => v.constructor", "constructor"),
        ("v => v.constructor(1)", "constructor"),
        ("v => v['toFixed'](1)", "unexpected"),
        ("v => Math.random()", "random"),
        ("v => Math.PI", "PI"),
        ("v => Math", "Math"),
        ("v => eval('1')", "unknown identifier"),
        ("v => v = 1", "unexpected"),
        ("v => v ** 2", "`**`"),
        ("v => v ?? 1", "`??`"),
        ("v => v?.x", "`?.`"),
        ("v => v++", "`++`"),
        ("v => 1--1", "`--`"),
        ("v => v << 1", "`<<`"),
        ("v => new Date()", "unknown identifier"),
        ("v => () => v", "expected"),
        ("v => { let x = 1; return x }", "return"),
        ("v => { return\n v }", "line break"),
        ("v => 010", "number"),
        ("v => 0x10", "number"),
        ("v => 3px", "number"),
        ("v => 'a", "unterminated"),
        ("v => `a", "unterminated"),
        ("v => `${v", "expected"),
        ("v => '\\uD800'", "escape"),
        ("v => '\\1'", "escape"),
        ("v => v /* open", "unterminated"),
        ("(v, v) => v", "duplicate"),
        ("({v}) => v", "parameter"),
        ("(v = 1) => v", "expected"),
        ("if => 1", "parameter"),
        ("v => v v", "unexpected"),
        ("(v, ctx) => ctx.dataIndex", "only the first parameter"),
        ("(v, ctx) => v + ctx", "only the first parameter"),
        ("v => v.toFixed(1, 2)", "argument"),
        ("v => v.toLocaleString('ja-JP')", "en-US"),
    ] {
        let error = Formatter::parse(source).map(|_| ()).expect_err(source);
        assert!(error.contains(message), "{source}: {error}");
    }
}

#[test]
fn a_parameter_shadows_a_global() {
    assert_eq!(run("Math => Math + 1", 2.0), Ok(Some("3".to_owned())));
}

#[test]
fn reports_run_time_type_and_range_errors() {
    let text = Value::Str("a".to_owned());
    for (source, value) in [
        ("v => v.toFixed(1)", &text),
        ("v => v.toString()", &Value::Null),
        ("v => v.toFixed(v)", &Value::Num(101.0)),
        ("v => v.toFixed(v)", &Value::Num(-1.0)),
    ] {
        assert!(
            Formatter::parse(source).unwrap().call(value).is_err(),
            "{source}"
        );
    }
}

/// Every shape that could nest without bound is refused while parsing: neither the parser
/// nor evaluating or dropping the tree may exhaust the stack.
#[test]
fn deep_or_long_sources_are_errors() {
    for (open, middle, close) in [
        ("(", "v", ")"),
        ("- ", "v", ""),
        ("!", "v", ""),
        ("v+", "v", ""),
        ("v||", "v", ""),
        ("v?v:", "v", ""),
        ("v?", "v", ":v"),
        ("`${", "v", "}`"),
        ("Math.abs(", "v", ")"),
        ("", "v", ".toString()"),
    ] {
        for count in [100, 200, 100_000] {
            let source = format!("v => {}{middle}{}", open.repeat(count), close.repeat(count));
            assert!(Formatter::parse(&source).is_err(), "{open} x {count}");
        }
        let source = format!("v => {}{middle}{}", open.repeat(20), close.repeat(20));
        assert!(Formatter::parse(&source).is_ok(), "{open} x 20");
    }
}

#[test]
fn output_and_input_length_are_bounded() {
    let long = Value::Str("a".repeat(MAX_STRING_BYTES));
    let formatter = Formatter::parse("v => v + v").unwrap();
    assert!(formatter.call(&long).is_err());
    let formatter = Formatter::parse("v => `${v}${v}`").unwrap();
    assert!(formatter.call(&long).is_err());
    assert!(Formatter::parse("v => v").unwrap().call(&long).is_ok());
}

/// A chart evaluates its formatter once per datum, so one call has to stay cheap.
#[test]
fn the_work_of_one_call_is_bounded() {
    let call =
        |arg: &str, count: usize| format!("v => Math.max({})", [arg].repeat(count).join(","));
    assert!(Formatter::parse(&call("v", MAX_NODES - 1)).is_ok());
    assert!(Formatter::parse(&call("v", MAX_NODES)).is_err());
    assert!(Formatter::parse(&call("v.toFixed(2)", MAX_FORMAT_CALLS)).is_ok());
    for arg in ["v.toFixed(2)", "v.toLocaleString()"] {
        assert!(Formatter::parse(&call(arg, MAX_FORMAT_CALLS + 1)).is_err());
    }
    assert!(run("v => v.toFixed(20)", 1.5).is_ok());
    assert!(run("v => v.toFixed(21)", 1.5).is_err());
}
