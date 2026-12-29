//! Vega-Lite `data.url`: the CLI loads local JSON files below one directory.
#![cfg(feature = "vegalite")]

use assert_cmd::Command;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const ROWS: &str = r#"[{"a":"p","b":1},{"a":"q","b":3}]"#;

/// A directory removed when the test ends.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "fulgur-chart-data-url-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// Write `name` and any directories above it.
    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn bar(data: &str) -> String {
    format!(
        r#"{{"mark":"bar","data":{data},"encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"}}}}}}"#
    )
}

fn bar_url(url: &str) -> String {
    bar(&format!(r#"{{"url":{}}}"#, serde_json::json!(url)))
}

fn run<I, S>(args: I) -> assert_cmd::assert::Assert
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    Command::cargo_bin("fulgur-chart")
        .unwrap()
        .args(args)
        .timeout(std::time::Duration::from_secs(60))
        .assert()
}

fn render(spec: &Path) -> assert_cmd::assert::Assert {
    run([Path::new("render"), spec, Path::new("-o"), Path::new("-")])
}

fn stdout(assert: assert_cmd::assert::Assert) -> String {
    String::from_utf8(assert.success().get_output().stdout.clone()).unwrap()
}

fn stderr(assert: assert_cmd::assert::Assert, code: i32) -> String {
    String::from_utf8(assert.failure().code(code).get_output().stderr.clone()).unwrap()
}

/// The SVG of the bar chart with `ROWS` inline.
fn inline_svg(dir: &Dir) -> String {
    let spec = dir.write("inline.json", &bar(&format!(r#"{{"values":{ROWS}}}"#)));
    let svg = stdout(render(&spec));
    assert!(svg.starts_with("<svg"));
    svg
}

// --- files below the spec's directory ---

#[test]
fn loads_files_below_the_specs_directory() {
    let dir = Dir::new();
    let expected = inline_svg(&dir);
    dir.write("rows.json", ROWS);
    dir.write("sub/deep/rows.json", ROWS);
    dir.write("with space.json", ROWS);
    let absolute = dir.path("rows.json").canonicalize().unwrap();
    let file_url = url::Url::from_file_path(&absolute).unwrap();
    for url in [
        "rows.json",
        "./rows.json",
        "sub/deep/rows.json",
        "sub/../rows.json",
        "with%20space.json",
        "with space.json",
        "rows.json?v=1#part",
        file_url.as_str(),
        file_url.path(),
    ] {
        let spec = dir.write("spec.json", &bar_url(url));
        assert_eq!(stdout(render(&spec)), expected, "{url}");
    }
}

#[test]
fn a_spec_named_without_a_directory_uses_the_current_one() {
    let dir = Dir::new();
    let expected = inline_svg(&dir);
    dir.write("rows.json", ROWS);
    dir.write("spec.json", &bar_url("rows.json"));
    let assert = Command::cargo_bin("fulgur-chart")
        .unwrap()
        .current_dir(&dir.0)
        .args(["render", "spec.json", "-o", "-"])
        .assert();
    assert_eq!(stdout(assert), expected);
}

#[test]
fn strict_mode_accepts_url_data() {
    let dir = Dir::new();
    let expected = inline_svg(&dir);
    dir.write("rows.json", &format!(r#"{{"out":{ROWS}}}"#));
    let spec = dir.write(
        "spec.json",
        &bar(r#"{"url":"rows.json","format":{"type":"json","property":"out"}}"#),
    );
    let args = ["render", spec.to_str().unwrap(), "-o", "-", "--strict"];
    assert_eq!(stdout(run(args)), expected);
}

#[test]
fn strict_mode_still_reports_unknown_keys() {
    let dir = Dir::new();
    dir.write("rows.json", ROWS);
    let spec = bar_url("rows.json").replacen('{', r#"{"wat":1,"#, 1);
    let spec = dir.write("spec.json", &spec);
    stderr(
        run(["render", spec.to_str().unwrap(), "-o", "-", "--strict"]),
        2,
    );
}

#[test]
fn inspect_loads_url_data() {
    let dir = Dir::new();
    dir.write("rows.json", ROWS);
    let by_url = dir.write("spec.json", &bar_url("rows.json"));
    let inline = dir.write("inline.json", &bar(&format!(r#"{{"values":{ROWS}}}"#)));
    let inspect = |spec: &Path| stdout(run([Path::new("inspect"), spec]));
    assert_eq!(inspect(&by_url), inspect(&inline));
}

#[test]
fn jsonnet_specs_load_url_data() {
    let dir = Dir::new();
    let expected = inline_svg(&dir);
    dir.write("rows.json", ROWS);
    let spec = dir.write("spec.jsonnet", &bar_url("rows.json"));
    assert_eq!(stdout(render(&spec)), expected);
}

#[test]
fn batch_mode_resolves_urls_from_each_specs_directory() {
    let dir = Dir::new();
    let expected = inline_svg(&dir);
    dir.write("one/rows.json", ROWS);
    dir.write("two/rows.json", r#"[{"a":"p","b":9}]"#);
    let one = dir.write("one/one.json", &bar_url("rows.json"));
    let two = dir.write("two/two.json", &bar_url("rows.json"));
    let out = dir.path("out");
    run([
        Path::new("render"),
        &one,
        &two,
        Path::new("--out-dir"),
        &out,
    ])
    .success();
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert_eq!(read("one.svg"), expected);
    assert_ne!(read("two.svg"), expected);
}

#[test]
fn batch_mode_writes_nothing_when_data_is_missing() {
    let dir = Dir::new();
    dir.write("rows.json", ROWS);
    let good = dir.write("good.json", &bar_url("rows.json"));
    let bad = dir.write("bad.json", &bar_url("missing.json"));
    let out = dir.path("out");
    let error = stderr(
        run([
            Path::new("render"),
            &good,
            &bad,
            Path::new("--out-dir"),
            &out,
        ]),
        1,
    );
    assert!(error.contains("bad.json"), "{error}");
    assert!(!out.exists());
}

// --- --data-root ---

#[test]
fn stdin_needs_a_data_root() {
    let dir = Dir::new();
    let expected = inline_svg(&dir);
    dir.write("rows.json", ROWS);
    let stdin = |extra: &[&str]| {
        Command::cargo_bin("fulgur-chart")
            .unwrap()
            .current_dir(&dir.0)
            .args(["render", "-", "-o", "-"])
            .args(extra)
            .write_stdin(bar_url("rows.json"))
            .assert()
    };
    let error = stderr(stdin(&[]), 1);
    assert!(error.contains("--data-root"), "{error}");
    assert_eq!(stdout(stdin(&["--data-root", "."])), expected);
    assert_eq!(
        stdout(stdin(&["--data-root", dir.0.to_str().unwrap()])),
        expected
    );
}

#[test]
fn data_root_replaces_the_specs_directory() {
    let dir = Dir::new();
    let expected = inline_svg(&dir);
    dir.write("data/rows.json", ROWS);
    dir.write("specs/private.json", ROWS);
    let root = dir.path("data");
    let render = |url: &str| {
        let spec = dir.write("specs/spec.json", &bar_url(url));
        run([
            Path::new("render"),
            &spec,
            Path::new("-o"),
            Path::new("-"),
            Path::new("--data-root"),
            &root,
        ])
    };
    assert_eq!(stdout(render("rows.json")), expected);
    stderr(render("private.json"), 1);
    stderr(render("../specs/private.json"), 1);
}

#[test]
fn data_root_must_be_a_directory() {
    let dir = Dir::new();
    let file = dir.write("rows.json", ROWS);
    let spec = dir.write("spec.json", &bar_url("rows.json"));
    for root in [file, dir.path("missing")] {
        let error = stderr(
            run([
                Path::new("render"),
                &spec,
                Path::new("-o"),
                Path::new("-"),
                Path::new("--data-root"),
                &root,
            ]),
            1,
        );
        assert!(error.contains("data root"), "{error}");
    }
}

// --- refusals ---

fn refusal(dir: &Dir, url: &str) -> String {
    let spec = dir.write("specs/spec.json", &bar_url(url));
    let error = stderr(render(&spec), 1);
    // The parser's own refusal means the URL was never looked at.
    assert!(!error.contains("parse failed"), "{url}: {error}");
    assert!(error.contains("data.url: "), "{url}: {error}");
    error
}

#[test]
fn refuses_files_outside_the_directory() {
    let dir = Dir::new();
    let outside = dir.write("outside.json", ROWS).canonicalize().unwrap();
    let file_url = url::Url::from_file_path(&outside).unwrap();
    for url in [
        "../outside.json",
        "%2e%2e/outside.json",
        "..%2Foutside.json",
        file_url.as_str(),
        file_url.path(),
    ] {
        let error = refusal(&dir, url);
        assert!(error.contains("outside"), "{url}: {error}");
    }
}

#[cfg(unix)]
#[test]
fn follows_symlinks_only_inside_the_directory() {
    let dir = Dir::new();
    let expected = inline_svg(&dir);
    dir.write("outside.json", ROWS);
    dir.write("specs/rows.json", ROWS);
    std::os::unix::fs::symlink("../outside.json", dir.path("specs/out.json")).unwrap();
    std::os::unix::fs::symlink("rows.json", dir.path("specs/in.json")).unwrap();
    let error = refusal(&dir, "out.json");
    assert!(error.contains("is outside"), "{error}");
    let spec = dir.write("specs/spec.json", &bar_url("in.json"));
    assert_eq!(stdout(render(&spec)), expected);
}

#[test]
fn refuses_remote_urls() {
    let dir = Dir::new();
    for url in [
        "http://127.0.0.1:9/rows.json",
        "https://example.test/rows.json",
        "//example.test/rows.json",
        "file://example.test/rows.json",
        "data:application/json,[]",
    ] {
        let error = refusal(&dir, url);
        assert!(error.contains("only local files"), "{url}: {error}");
    }
}

#[test]
fn refuses_missing_files_and_directories() {
    let dir = Dir::new();
    dir.write("specs/sub/rows.json", ROWS);
    refusal(&dir, "missing.json");
    refusal(&dir, "sub");
    refusal(&dir, "a%00b.json");
}

#[cfg(unix)]
#[test]
fn refuses_a_fifo_without_waiting_for_it() {
    use std::os::unix::ffi::OsStrExt;
    let dir = Dir::new();
    dir.write("specs/rows.json", ROWS);
    let path = std::ffi::CString::new(dir.path("specs/fifo").as_os_str().as_bytes()).unwrap();
    // SAFETY: `path` is a valid NUL-terminated string that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    let error = refusal(&dir, "fifo");
    assert!(error.contains("not a regular file"), "{error}");
}

#[test]
fn refuses_files_over_the_size_limit() {
    let dir = Dir::new();
    let path = dir.write("specs/big.json", "");
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_len(32 * 1024 * 1024 + 1).unwrap();
    let error = refusal(&dir, "big.json");
    assert!(error.contains("max_response_bytes"), "{error}");
}

#[test]
fn limits_the_total_size_of_all_files() {
    let dir = Dir::new();
    let mut views = Vec::new();
    for name in ["a", "b", "c"] {
        let path = dir.write(name, "");
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_len(22 * 1024 * 1024).unwrap();
        views.push(bar_url(name));
    }
    let spec = format!(r#"{{"layer":[{}]}}"#, views.join(","));
    let spec = dir.write("spec.json", &spec);
    let args = [
        "render",
        spec.to_str().unwrap(),
        "-o",
        "-",
        "--dsl",
        "vegalite",
    ];
    let error = stderr(run(args), 1);
    assert!(error.contains("layer[2].data.url"), "{error}");
    assert!(error.contains("max_total_bytes"), "{error}");
}

#[test]
fn errors_do_not_quote_the_files_content() {
    let dir = Dir::new();
    dir.write("specs/rows.json", "[s3cret]");
    let error = refusal(&dir, "rows.json");
    assert!(error.contains("not valid JSON"), "{error}");
    assert!(!error.contains("s3cret"), "{error}");
}

#[test]
fn error_messages_shorten_long_urls_and_escape_control_characters() {
    let dir = Dir::new();
    let error = refusal(&dir, &format!("\u{1b}[31m{}", "x".repeat(10_000)));
    assert!(error.len() < 1_000, "{}", error.len());
    assert!(!error.contains('\u{1b}'));
}

#[test]
fn a_url_cannot_have_the_name_of_a_dataset() {
    let dir = Dir::new();
    let svg = dir.path("chart.svg");
    dir.write("rows.json", ROWS);
    let spec = bar(r#"{"url":"rows.json","name":"d"}"#);
    let named = spec.replacen('{', r#"{"datasets":{"d":[{"a":"z","b":9}]},"#, 1);
    let path = dir.write("named.json", &named);
    let output = run([
        "render".as_ref(),
        path.as_os_str(),
        "-o".as_ref(),
        svg.as_os_str(),
    ])
    .code(1);
    let stderr = String::from_utf8_lossy(&output.get_output().stderr).into_owned();
    assert!(
        stderr.contains("data.url") && stderr.contains("cannot have the name of datasets.d"),
        "{stderr}"
    );
    // A name that no dataset has is only a label.
    let path = dir.write("label.json", &spec);
    run([
        "render".as_ref(),
        path.as_os_str(),
        "-o".as_ref(),
        svg.as_os_str(),
    ])
    .success();
}

#[test]
fn an_escaped_url_key_still_loads_the_file() {
    let dir = Dir::new();
    let svg = dir.path("chart.svg");
    dir.write("rows.json", ROWS);
    let path = dir.write("spec.json", &bar(r#"{"\u0075rl":"rows.json"}"#));
    run([
        "render".as_ref(),
        path.as_os_str(),
        "-o".as_ref(),
        svg.as_os_str(),
    ])
    .success();
}
