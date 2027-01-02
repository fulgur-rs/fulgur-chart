use clap::{Parser, Subcommand, ValueEnum};
use std::io::{Read, Write};

#[cfg(feature = "vegalite")]
mod data;
mod jsonnet;

/// Render chart.js-compatible JSON specs to deterministic static SVG/PNG.
#[derive(Parser)]
#[command(
    name = "fulgur-chart",
    version,
    long_about = "Render chart.js-compatible JSON specs to deterministic static SVG/PNG.

Converts JSON chart specifications into SVG or PNG with pixel-identical output across
runs. Suitable for server-side chart generation, CI pipelines, and AI agent workflows
that need reproducible chart images.

DSL SUPPORT:
  chartjs   Chart.js v4 JSON (auto-detected when the spec has a top-level \"type\" key)
  vegalite  Vega-Lite JSON  (auto-detected when the spec has a top-level \"mark\" key)

Run 'fulgur-chart <COMMAND> --help' for subcommand examples and exit-code details."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render a spec (JSON) to SVG or PNG.
    Render(RenderArgs),
    /// Print the JSON Schema for a supported input DSL.
    Schema(SchemaArgs),
    /// Emit fulgur's resolved semantic model (colors, axis ticks, counts) as JSON.
    Inspect(InspectArgs),
    #[command(name = "__jsonnet-worker", hide = true)]
    JsonnetWorker(jsonnet::WorkerArgs),
}

#[derive(Parser)]
#[command(after_long_help = "EXAMPLES:
  # Print JSON Schema for chart.js specs (default)
  fulgur-chart schema                                # print chartjs JSON Schema
  fulgur-chart schema --dsl vegalite                 # print Vega-Lite JSON Schema (`vegalite` feature)
  fulgur-chart schema | python3 -m json.tool         # pretty-print and validate

EXIT CODES:
  0  Schema printed successfully
  1  Unsupported --dsl value")]
struct SchemaArgs {
    /// DSL whose schema to output (chartjs or vegalite).
    #[arg(long, default_value = "chartjs")]
    dsl: String,
}

#[derive(Parser)]
#[command(after_long_help = "EXAMPLES:
  # Inspect a chart.js spec and print the semantic model to stdout
  fulgur-chart inspect spec.json -o -

  # Read spec from stdin, write model JSON to a file
  cat spec.json | fulgur-chart inspect - -o model.json

  # Override canvas size before inspecting
  fulgur-chart inspect spec.json -o - --width 800 --height 400

  # Inspect a Vega-Lite spec (DSL auto-detected from top-level \"mark\" key)
  fulgur-chart inspect vega.json -o model.json

  # Inspect a Jsonnet spec (auto-detected from .jsonnet extension)
  fulgur-chart inspect spec.jsonnet -o -

  # Inspect Jsonnet from stdin
  printf 'local n=3; {type:\"bar\",data:{labels:[\"A\",\"B\",\"C\"],datasets:[{data:[n,n*2,n*3]}]}}' \\
    | fulgur-chart inspect - -o - --jsonnet

OUTPUT:
  Structured JSON with these top-level keys:
    meta    chart type and canvas dimensions
    series  per-dataset label, color, and data-point list
    axes    resolved tick values and labels for x/y axes

EXIT CODES:
  0  Model emitted successfully
  1  Input error: bad JSON, unsupported DSL, missing spec, or invalid dimensions
  3  I/O error: write failure")]
struct InspectArgs {
    /// Input spec file path. Use '-' to read from stdin.
    spec: String,
    /// Output path. Use '-' for stdout (default).
    #[arg(short, long, default_value = "-")]
    output: String,
    /// Input DSL (chartjs or vegalite). Auto-detected when omitted.
    #[arg(long)]
    dsl: Option<String>,
    /// Override chart width.
    #[arg(long)]
    width: Option<f64>,
    /// Override chart height.
    #[arg(long)]
    height: Option<f64>,
    /// Treat stdin ('-') input as Jsonnet instead of raw JSON.
    /// For file input, use a .jsonnet extension (auto-detected, no flag needed).
    /// Note: file imports (import/importstr) are disabled for stdin input.
    #[arg(long)]
    jsonnet: bool,
    /// Font file for text metrics. Defaults to the bundled font.
    #[arg(long)]
    font: Option<String>,
    /// Directory that Vega-Lite `data.url` files are loaded from: relative URLs start there
    /// and no file outside it is read. Defaults to the spec's directory; required for
    /// `data.url` in a spec from stdin.
    #[arg(long, value_name = "DIR")]
    data_root: Option<String>,
}

#[derive(Parser)]
#[command(after_long_help = "EXAMPLES:
  # Render a chart.js spec from stdin to SVG on stdout
  echo '{\"type\":\"bar\",\"data\":{\"labels\":[\"A\",\"B\"],\"datasets\":[{\"data\":[1,2]}]}}' \\
    | fulgur-chart render - -o -

  # Render a spec file to an SVG file
  fulgur-chart render spec.json -o chart.svg

  # Render to PNG (format inferred from extension)
  fulgur-chart render spec.json -o chart.png

  # Render to PNG at 2× resolution
  fulgur-chart render spec.json -o chart.png --scale 2.0

  # Batch: render multiple specs into a directory as SVG files
  fulgur-chart render a.json b.json c.json --out-dir ./out/

  # Batch: render multiple specs as PNG
  fulgur-chart render a.json b.json --out-dir ./out/ --format png

  # Strict mode: fail (exit 2) if spec contains unknown keys
  fulgur-chart render spec.json -o chart.svg --strict

  # Force a specific DSL instead of auto-detecting
  fulgur-chart render spec.json -o chart.svg --dsl vegalite

  # Override canvas dimensions from the spec
  fulgur-chart render spec.json -o chart.svg --width 1200 --height 600

  # Render a Jsonnet spec (auto-detected from .jsonnet extension, no flag needed)
  fulgur-chart render spec.jsonnet -o chart.svg

  # Write a Jsonnet spec inline and pipe it to render
  printf 'local xs=std.range(1,6); {type:\"bar\",data:{labels:std.map(std.toString,xs),datasets:[{label:\"x²\",data:std.map(function(x) x*x, xs)}]}}' \\
    | fulgur-chart render - -o - --jsonnet

DSL AUTO-DETECT:
  chartjs   detected when the spec has a top-level \"type\" key
  vegalite  detected when the spec has a top-level \"mark\" key
  Use --dsl to override when auto-detection fails (exit 1).

JSONNET INPUT:
  Jsonnet is a superset of JSON with comments, local variables, functions, and
  imports. Use it to write reusable or programmatically generated chart specs.

  File input — use a .jsonnet extension (evaluated automatically, no flag needed):
    fulgur-chart render spec.jsonnet -o chart.svg

  Stdin input — add --jsonnet to treat the pipe as Jsonnet:
    printf 'local color=\"#36a2eb\"; {type:\"bar\",data:{labels:[\"A\",\"B\",\"C\"],datasets:[{label:\"x\",data:[1,2,3],backgroundColor:color}]}}' \\
      | fulgur-chart render - -o - --jsonnet

  The full Jsonnet standard library (std.*) is available:
    std.range(from, to)          integer range, e.g. std.range(0, 11) → [0..11]
    std.map(fn, arr)             transform array, e.g. std.map(std.toString, xs)
    std.filter(fn, arr)          keep elements matching a predicate
    std.format(fmt, args)        string formatting, e.g. std.format(\"Q%d\", quarter) or \"Q%d\" % quarter
    std.join(sep, arr)           join strings with a separator
    std.sort(arr)                sort an array
    std.length(arr)              length of array or string
    std.objectFields(obj)        object keys as an array
    std.sin/cos/sqrt/floor/ceil  math functions
    std.toString(v)              convert a value to string

  Imports are resolved relative to the .jsonnet file's directory:
    import \"palette.libsonnet\"       # file in the same directory
    import \"shared/colors.libsonnet\" # relative subdirectory path
  Note: file imports (import/importstr/importbin) are disabled for stdin input (--jsonnet).
  To use imports, save the spec as a .jsonnet file and pass it as a file path instead.

URL DATA (Vega-Lite):
  data.url loads a local JSON file. Relative URLs start at the spec's directory, and only
  files below it are read. Use --data-root to choose another directory; a spec from stdin
  needs it:
    cat chart.vl.json | fulgur-chart render - -o chart.svg --data-root ./data
  Remote URLs, CSV and TSV are not supported.

EXIT CODES:
  0  Rendered successfully
  1  Input error: bad JSON/Jsonnet, unsupported DSL, missing/unreadable spec, render
     failure, or invalid dimensions (max 32768px per axis)
  2  Strict violation: spec contains unknown or unsupported keys (only with --strict)
  3  I/O error: output write failure or PNG conversion failure")]
struct RenderArgs {
    /// Input spec file path(s). Use '-' to read from stdin.
    /// Multiple files require --out-dir ('-' not allowed in batch mode).
    #[arg(num_args = 1..)]
    spec: Vec<String>,

    /// Output path. Use '-' for stdout. Required in single-spec mode.
    #[arg(short, long)]
    output: Option<String>,

    /// Output directory for batch mode. Each spec is written as <out-dir>/<stem>.<ext>.
    #[arg(long)]
    out_dir: Option<String>,

    /// Output format. Inferred from the output extension (.png → png, otherwise svg).
    /// Defaults to svg when --out-dir is used.
    #[arg(long, value_enum)]
    format: Option<Format>,

    /// Override the chart width from the spec.
    #[arg(long)]
    width: Option<f64>,

    /// Override the chart height from the spec.
    #[arg(long)]
    height: Option<f64>,

    /// Reject unknown or unsupported keys (strict mode).
    #[arg(long)]
    strict: bool,

    /// Treat stdin ('-') input as Jsonnet instead of raw JSON.
    /// For file input, use a .jsonnet extension (auto-detected, no flag needed).
    /// Note: file imports (import/importstr) are disabled for stdin input.
    #[arg(long)]
    jsonnet: bool,

    /// Input DSL (chartjs or vegalite). Auto-detected from the spec when omitted.
    #[arg(long)]
    dsl: Option<String>,

    /// Scale factor for PNG output (1.0 = 1x).
    #[arg(long, default_value_t = 1.0)]
    scale: f32,

    /// Font file for text metrics and rendering. Defaults to the bundled font.
    #[arg(long)]
    font: Option<String>,

    /// Directory that Vega-Lite `data.url` files are loaded from: relative URLs start there
    /// and no file outside it is read. Defaults to the spec's directory; required for
    /// `data.url` in a spec from stdin.
    #[arg(long, value_name = "DIR")]
    data_root: Option<String>,
}

#[derive(Clone, ValueEnum)]
enum Format {
    Svg,
    Png,
    Webp,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Command::Render(args) => run_render(args),
        Command::Schema(args) => run_schema(args),
        Command::Inspect(args) => run_inspect(args),
        Command::JsonnetWorker(args) => {
            if let Err(error) = jsonnet::run_worker(args) {
                eprintln!("error: Jsonnet worker failed: {error}");
                std::process::exit(1);
            }
        }
    }
}

/// パスが .jsonnet 拡張子を持つか判定（大文字小文字を区別しない）。
fn is_jsonnet_path(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jsonnet"))
}

/// Top-level render subcommand: validates explicit --dsl, loads font, dispatches to single or batch mode.
fn run_render(args: RenderArgs) {
    // Validate explicit DSL; only chartjs and vegalite are supported.
    if let Some(dsl) = &args.dsl
        && dsl != "chartjs"
        && dsl != "vegalite"
    {
        eprintln!("error: unsupported DSL '{dsl}' (supported: chartjs, vegalite)");
        std::process::exit(1);
    }

    // Load the font once if --font is given; reused across metric/SVG/PNG stages and all batch files.
    let font_bytes: Option<Vec<u8>> = match &args.font {
        Some(path) => match std::fs::read(path) {
            Ok(b) => Some(b),
            Err(e) => {
                eprintln!("error: failed to read font '{path}': {e}");
                std::process::exit(1);
            }
        },
        None => None,
    };

    // Dispatch to single or batch mode based on whether --out-dir was given.
    match &args.out_dir {
        None => run_single(&args, &font_bytes),
        Some(out_dir) => run_batch(&args, out_dir, &font_bytes),
    }
}

/// Single-spec mode: render one spec and write to output ('-' = stdout).
fn run_single(args: &RenderArgs, font_bytes: &Option<Vec<u8>>) {
    // Exactly one spec is required; multiple specs need --out-dir.
    if args.spec.is_empty() {
        eprintln!("error: no input spec provided");
        std::process::exit(1);
    }
    if args.spec.len() > 1 {
        eprintln!("error: multiple input specs require --out-dir");
        std::process::exit(1);
    }
    let spec_path = &args.spec[0];

    // --jsonnet はファイル入力と組み合わせ不可（.jsonnet 拡張子を使うこと）
    if args.jsonnet && spec_path != "-" {
        eprintln!(
            "error: --jsonnet is only valid with stdin ('-'). For .jsonnet files, use the .jsonnet extension."
        );
        std::process::exit(1);
    }

    // --output is required in single-spec mode.
    let output = match &args.output {
        Some(o) => o,
        None => {
            eprintln!("error: --output (-o) is required for single-spec mode");
            std::process::exit(1);
        }
    };

    // Jsonnet は入力を全量読込せず、制限付き worker で評価する。
    let json = if args.jsonnet {
        match jsonnet::evaluate_stdin() {
            Ok(j) => j,
            Err(e) => {
                eprintln!("error: jsonnet evaluation failed: {e}");
                std::process::exit(1);
            }
        }
    } else if is_jsonnet_path(spec_path) {
        match jsonnet::evaluate_file_in_worker(std::path::Path::new(spec_path)) {
            Ok(j) => j,
            Err(e) => {
                eprintln!("error: jsonnet evaluation failed: {e}");
                std::process::exit(1);
            }
        }
    } else {
        match read_spec(spec_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: failed to read input: {e}");
                std::process::exit(1);
            }
        }
    };

    // Determine output format: explicit flag > infer from extension > default svg.
    let format = args.format.clone().unwrap_or_else(|| detect_format(output));

    let bytes = match render_one(&json, spec_path, args, &format, font_bytes) {
        Ok(b) => b,
        Err((code, msg)) => {
            eprintln!("{msg}");
            std::process::exit(code);
        }
    };

    // Write to stdout ('-') or file; exit 3 on IO failure.
    if let Err(e) = write_output(output, &bytes) {
        eprintln!("error: write failed: {e}");
        std::process::exit(3);
    }
}

/// Batch mode: render multiple specs and write each to <out-dir>/<stem>.<ext>.
/// Processes inputs in order; aborts on first error (exit 1=input, 2=strict, 3=IO/png).
fn run_batch(args: &RenderArgs, out_dir: &str, font_bytes: &Option<Vec<u8>>) {
    // --out-dir and --output are mutually exclusive.
    if args.output.is_some() {
        eprintln!("error: --out-dir and --output cannot be used together");
        std::process::exit(1);
    }
    if args.jsonnet {
        eprintln!("error: --jsonnet is not valid in batch mode (use the .jsonnet extension)");
        std::process::exit(1);
    }

    // In batch mode there is no output path to inspect, so the format defaults to svg.
    let format = args.format.clone().unwrap_or(Format::Svg);
    let ext = match format {
        Format::Svg => "svg",
        Format::Png => "png",
        Format::Webp => "webp",
    };

    // Phase 0: cheap per-input checks (stdin, stem collisions) before touching the disk.
    // e.g. "foo/a.json" and "bar/a.json" would both write "a.<ext>".
    let mut seen_stems: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut jobs: Vec<(&str, std::path::PathBuf)> = Vec::new();
    for spec_path in &args.spec {
        // Stdin ('-') is not supported in batch mode.
        if spec_path == "-" {
            eprintln!("error: stdin ('-') is not supported in batch mode");
            std::process::exit(1);
        }
        // Output filename stem (basename without extension).
        let stem = match std::path::Path::new(spec_path).file_stem() {
            Some(s) => s.to_string_lossy().into_owned(),
            None => {
                eprintln!("error: cannot determine output stem for '{spec_path}'");
                std::process::exit(1);
            }
        };
        if !seen_stems.insert(stem.clone()) {
            eprintln!("error: output name conflict: multiple inputs would produce '{stem}.{ext}'");
            std::process::exit(1);
        }
        let out_path = std::path::Path::new(out_dir).join(format!("{stem}.{ext}"));
        jobs.push((spec_path.as_str(), out_path));
    }

    // Phase 1: render each input and stage it in a temp file inside the output directory, so
    // only one rendered output is held in memory at a time. Abort on the first error and remove
    // everything staged so far, so no partial output is left on disk.
    let out_dir_existed = std::path::Path::new(out_dir).exists();
    if let Err(e) = std::fs::create_dir_all(out_dir) {
        eprintln!("error: failed to create output directory '{out_dir}': {e}");
        std::process::exit(3);
    }
    // (staged temp path, final output path, whether the output already existed, staged file id)
    let mut staged: Vec<(std::path::PathBuf, std::path::PathBuf, bool, FileId)> = Vec::new();
    let result = (|| -> Result<(), (i32, String)> {
        for (idx, (spec_path, out_path)) in jobs.iter().enumerate() {
            // Pre-flight: refuse an output path that is not a regular file (directory,
            // symlink, ...). Symlinks are rejected rather than followed, so a pre-planted link
            // in the output directory can't redirect the write to another file.
            let existing_meta = match std::fs::symlink_metadata(out_path) {
                Ok(meta) if !meta.file_type().is_file() => {
                    return Err((
                        3,
                        format!("error: output path is not a file: {}", out_path.display()),
                    ));
                }
                Ok(meta) => Some(meta),
                Err(_) => None,
            };

            // Evaluate or read the spec.
            let json = if is_jsonnet_path(spec_path) {
                jsonnet::evaluate_file_in_worker(std::path::Path::new(spec_path)).map_err(|e| {
                    (
                        1,
                        format!("{spec_path}: error: jsonnet evaluation failed: {e}"),
                    )
                })?
            } else {
                std::fs::read_to_string(spec_path)
                    .map_err(|e| (1, format!("error: failed to read '{spec_path}': {e}")))?
            };

            let bytes = render_one(&json, spec_path, args, &format, font_bytes)
                .map_err(|(code, msg)| (code, format!("{spec_path}: {msg}")))?;
            drop(json);
            let tmp_path = staging_path(out_path, idx);
            let staged_id = match write_staged_file(&tmp_path, &bytes) {
                Ok(id) => id,
                Err(e) => {
                    // A partially written temp file must not be left behind (unless the path was
                    // already taken, in which case it isn't ours to remove).
                    if e.kind() != std::io::ErrorKind::AlreadyExists {
                        let _ = std::fs::remove_file(&tmp_path);
                    }
                    return Err((
                        3,
                        format!("error: write failed '{}': {e}", out_path.display()),
                    ));
                }
            };
            staged.push((
                tmp_path,
                out_path.clone(),
                existing_meta.is_some(),
                staged_id,
            ));
        }
        Ok(())
    })();
    if let Err((code, msg)) = result {
        for (tmp_path, _, _, _) in &staged {
            let _ = std::fs::remove_file(tmp_path);
        }
        if !out_dir_existed {
            // Only removes the directory if it is empty (i.e. we created it and staged nothing
            // else there).
            let _ = std::fs::remove_dir(out_dir);
        }
        eprintln!("{msg}");
        std::process::exit(code);
    }

    // Phase 2: all inputs succeeded — copy each staged output into place. An existing output
    // is truncated and rewritten in place (opened with O_NOFOLLOW on unix), so its owner,
    // group, mode and ACL are kept exactly as a plain overwrite would; a new output is created
    // exclusively (create_new never follows a symlink), so it gets the same default mode and
    // inherited ACL as any newly created file.
    for (i, (tmp_path, out_path, replace, staged_id)) in staged.iter().enumerate() {
        if let Err(e) = install_staged_file(tmp_path, *staged_id, out_path, *replace) {
            eprintln!("error: write failed '{}': {e}", out_path.display());
            for (tmp_path, _, _, _) in &staged[i..] {
                let _ = std::fs::remove_file(tmp_path);
            }
            std::process::exit(3);
        }
        let _ = std::fs::remove_file(tmp_path);
    }
}

/// Temp path next to `out_path` used to stage a batch output before the final rename.
///
/// The name is short and bounded (pid + job index) rather than derived from the output
/// basename, so an output name close to the filesystem's 255-byte limit still stages.
fn staging_path(out_path: &std::path::Path, idx: usize) -> std::path::PathBuf {
    out_path.with_file_name(format!(".fulgur-{}-{idx}.tmp", std::process::id()))
}

/// Identity of a staged file: `(dev, ino)` on unix, unused elsewhere.
type FileId = (u64, u64);

#[cfg(unix)]
fn file_id(file: &std::fs::File) -> std::io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn file_id(_file: &std::fs::File) -> std::io::Result<FileId> {
    Ok((0, 0))
}

/// Write `bytes` to a new staging file at `path`, failing if anything (including a symlink)
/// already exists there. On unix it is created owner-only (`0600`), so staged contents are
/// never readable by anyone the final output would not be readable by. Returns the file's
/// identity so the final step can verify it reopens this same file.
fn write_staged_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<FileId> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    #[cfg(unix)]
    {
        // `mode` is filtered by the umask (e.g. 0400 would leave 0200); set the exact bits so
        // the staged file stays readable by us for the final copy.
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    file.flush()?;
    file_id(&file)
}

/// Copy a staged output to `out_path`. `replace` selects truncating the existing file in place
/// (refusing a symlink) versus creating a new file exclusively.
///
/// The staged file is reopened without following symlinks and must still be the file we
/// created (`staged_id`), so a staging entry swapped out in a shared output directory while
/// later inputs rendered can't make us copy some other file into the output.
fn install_staged_file(
    tmp_path: &std::path::Path,
    staged_id: FileId,
    out_path: &std::path::Path,
    replace: bool,
) -> std::io::Result<()> {
    // Open and verify the staged input first, so a failure here never leaves the destination
    // truncated.
    let mut staged_opts = std::fs::OpenOptions::new();
    staged_opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NONBLOCK: a FIFO swapped in for the staging file must not block the open; the
        // identity check below then rejects it. It has no effect on reading a regular file.
        staged_opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut staged = staged_opts.open(tmp_path)?;
    if cfg!(unix) && file_id(&staged)? != staged_id {
        return Err(std::io::Error::other(format!(
            "staged file {} was replaced",
            tmp_path.display()
        )));
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true);
    if replace {
        // Open without truncating, check the opened handle is a regular file, then truncate
        // through that same handle. On unix O_NOFOLLOW refuses a symlink and O_NONBLOCK keeps
        // a FIFO swapped in after planning from blocking the open.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
    } else {
        opts.create_new(true);
    }
    let mut out = opts.open(out_path)?;
    if replace {
        if !out.metadata()?.is_file() {
            return Err(std::io::Error::other(format!(
                "output {} is not a regular file",
                out_path.display()
            )));
        }
        out.set_len(0)?;
    }
    std::io::copy(&mut staged, &mut out)?;
    out.flush()
}

/// A decoded input spec, with any `data.url` already loaded, so that it can be parsed more
/// than once without reading files again.
#[derive(Clone)]
enum LoadedSpec<'a> {
    ChartJs(&'a str),
    #[cfg(feature = "vegalite")]
    /// A spec without `data.url`, left as text: the library reads large text faster.
    VegaLiteText(&'a str),
    #[cfg(feature = "vegalite")]
    VegaLite(serde_json::Value),
}

impl<'a> LoadedSpec<'a> {
    /// `spec_path` is the input argument (`-` for stdin). Errors are complete messages.
    fn new(
        json: &'a str,
        dsl: &str,
        spec_path: &str,
        data_root: Option<&str>,
    ) -> Result<Self, String> {
        if dsl != "vegalite" {
            return Ok(Self::ChartJs(json));
        }
        #[cfg(not(feature = "vegalite"))]
        {
            let _ = (spec_path, data_root);
            Err(format!(
                "error: parse failed: {}",
                fulgur_chart::frontend::VEGALITE_DISABLED
            ))
        }
        #[cfg(feature = "vegalite")]
        {
            // A `url` key is written out or has `\u` escapes.
            if !json.contains("\"url\"") && !json.contains("\\u") {
                return Ok(Self::VegaLiteText(json));
            }
            let value =
                serde_json::from_str(json).map_err(|e| format!("error: parse failed: {e}"))?;
            data::load_url_data(value, spec_path, data_root)
                .map(|loaded| loaded.map_or(Self::VegaLiteText(json), Self::VegaLite))
                .map_err(|e| format!("error: {e}"))
        }
    }

    fn parse(self, strict: bool) -> Result<fulgur_chart::ir::ChartSpec, String> {
        match self {
            Self::ChartJs(json) => fulgur_chart::frontend::chartjs::parse(json, strict),
            #[cfg(feature = "vegalite")]
            Self::VegaLiteText(json) => fulgur_chart::frontend::vegalite::parse(json, strict),
            #[cfg(feature = "vegalite")]
            Self::VegaLite(value) => fulgur_chart::frontend::vegalite::parse_value(value, strict),
        }
    }
}

/// Render one spec JSON string to output bytes. Shared by single and batch modes.
/// Returns Err((exit_code, message)) on failure: 1=input/render, 2=strict, 3=png/IO.
fn render_one(
    json: &str,
    spec_path: &str,
    args: &RenderArgs,
    format: &Format,
    font_bytes: &Option<Vec<u8>>,
) -> Result<Vec<u8>, (i32, String)> {
    // Resolve DSL: use explicit --dsl, or auto-detect from the spec's top-level keys.
    let dsl: &str = match &args.dsl {
        Some(d) => d.as_str(),
        None => detect_dsl(json).map_err(|e| (1, e))?,
    };

    let spec =
        LoadedSpec::new(json, dsl, spec_path, args.data_root.as_deref()).map_err(|e| (1, e))?;
    let strict_spec = args.strict.then(|| spec.clone());

    // Parse non-strictly; JSON/structure/type errors exit 1.
    let mut spec_ir = spec
        .parse(false)
        .map_err(|e| (1, format!("error: parse failed: {e}")))?;

    // When --strict is set, re-parse with strict mode to catch unknown keys (exit 2).
    // Rendering still uses the non-strict IR parsed above.
    if let Some(spec) = strict_spec {
        spec.parse(true)
            .map_err(|e| (2, format!("error: strict violation: {e}")))?;
    }

    // Apply CLI width/height overrides, measuring with the font the chart renders with.
    fulgur_chart::layout::override_output_size_with_font(
        &mut spec_ir,
        args.width,
        args.height,
        font_bytes
            .as_deref()
            .unwrap_or(fulgur_chart::font::DEFAULT_FONT),
    );

    // Validate input bounds (DoS prevention). Called after overrides so --width/--height
    // are also checked. Exceeding a limit is a client error (exit 1).
    fulgur_chart::guard::validate_spec(&spec_ir, &fulgur_chart::guard::InputLimits::default())
        .map_err(|e| (1, format!("error: {e}")))?;

    match format {
        Format::Svg => {
            // SVG は fallible な既定フォント経路で投影エラーを呼び出し元へ返す。
            let svg = match font_bytes {
                Some(bytes) => fulgur_chart::render::render_chart_with_font(&spec_ir, bytes)
                    .map_err(|e| (1, format!("error: render failed: {e}")))?,
                None => fulgur_chart::render::render_chart_with_limits(
                    &spec_ir,
                    &fulgur_chart::guard::InputLimits::default(),
                )
                .map_err(|e| (1, format!("error: render failed: {e}")))?,
            };
            Ok(svg.into_bytes())
        }
        Format::Png => {
            // PNG は SVG 文字列を経由しない直接描画（メモリ効率・速度向上）。
            // 圧縮はライブラリ既定（Balanced: 高速のままサイズを大幅削減、ロスレス）。
            let fb = font_bytes
                .as_deref()
                .unwrap_or(fulgur_chart::font::DEFAULT_FONT);
            fulgur_chart::raster_direct::render_chart_to_png(&spec_ir, args.scale, fb)
                .map_err(|e| (3, format!("error: PNG conversion failed: {e}")))
        }
        Format::Webp => {
            let fb = font_bytes
                .as_deref()
                .unwrap_or(fulgur_chart::font::DEFAULT_FONT);
            fulgur_chart::raster_direct::render_chart_to_webp(&spec_ir, args.scale, fb)
                .map_err(|e| (3, format!("error: WebP conversion failed: {e}")))
        }
    }
}

fn read_spec(path: &str) -> std::io::Result<String> {
    if path == "-" {
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf)?;
        Ok(buf)
    } else {
        std::fs::read_to_string(path)
    }
}

fn write_output(path: &str, bytes: &[u8]) -> std::io::Result<()> {
    if path == "-" {
        let mut out = std::io::stdout();
        out.write_all(bytes)?;
        out.flush()?;
        Ok(())
    } else {
        std::fs::write(path, bytes)
    }
}

/// `write_output` のストリーム版。`-` なら stdout、それ以外はファイルへ BufWriter 越しに書く。
fn write_output_with(
    path: &str,
    write: impl FnOnce(&mut dyn Write) -> std::io::Result<()>,
) -> std::io::Result<()> {
    if path == "-" {
        let mut out = std::io::BufWriter::new(std::io::stdout().lock());
        write(&mut out)?;
        out.flush()
    } else {
        let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
        write(&mut out)?;
        out.flush()
    }
}

fn detect_format(output: &str) -> Format {
    if output == "-" {
        return Format::Svg;
    }
    let ext = std::path::Path::new(output).extension();
    if ext.is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        Format::Png
    } else if ext.is_some_and(|e| e.eq_ignore_ascii_case("webp")) {
        Format::Webp
    } else {
        Format::Svg
    }
}

/// Lightweight serde helper that only deserialises the top-level keys used for DSL detection.
#[derive(serde::Deserialize)]
struct DslDetector {
    mark: Option<serde::de::IgnoredAny>,
    #[serde(rename = "type")]
    r#type: Option<serde::de::IgnoredAny>,
}

/// Infer DSL from spec JSON: `mark` key → vegalite, `type` key → chartjs, neither → Err.
fn detect_dsl(json: &str) -> Result<&'static str, String> {
    let d: DslDetector =
        serde_json::from_str(json).map_err(|e| format!("error: invalid JSON: {e}"))?;
    if d.mark.is_some() {
        return Ok("vegalite");
    }
    if d.r#type.is_some() {
        return Ok("chartjs");
    }
    Err("error: cannot auto-detect DSL: specify --dsl chartjs or --dsl vegalite".to_string())
}

fn run_schema(args: SchemaArgs) {
    let json = match args.dsl.as_str() {
        "chartjs" => {
            let schema = schemars::schema_for!(fulgur_chart::schema::ChartJsSpec);
            serde_json::to_string_pretty(&schema).expect("schema serialization failed")
        }
        #[cfg(feature = "vegalite")]
        "vegalite" => {
            let schema = schemars::schema_for!(fulgur_chart::schema::VegaLiteSpec);
            serde_json::to_string_pretty(&schema).expect("schema serialization failed")
        }
        #[cfg(not(feature = "vegalite"))]
        "vegalite" => {
            eprintln!("error: {}", fulgur_chart::frontend::VEGALITE_DISABLED);
            std::process::exit(1);
        }
        other => {
            eprintln!("error: unsupported DSL '{other}' (supported: chartjs, vegalite)");
            std::process::exit(1);
        }
    };
    println!("{json}");
}

/// inspect サブコマンド: IR + layout から意味モデルを構築し pretty JSON で出力する。
fn run_inspect(args: InspectArgs) {
    // --jsonnet は stdin 専用。.jsonnet 拡張子は自動検出。stdin を消費する前に検証。
    if args.jsonnet && args.spec != "-" {
        eprintln!(
            "error: --jsonnet is only valid with stdin ('-'). For .jsonnet files, use the .jsonnet extension."
        );
        std::process::exit(1);
    }
    let json = if args.jsonnet {
        match jsonnet::evaluate_stdin() {
            Ok(j) => j,
            Err(e) => {
                eprintln!("error: jsonnet evaluation failed: {e}");
                std::process::exit(1);
            }
        }
    } else if is_jsonnet_path(&args.spec) {
        match jsonnet::evaluate_file_in_worker(std::path::Path::new(&args.spec)) {
            Ok(j) => j,
            Err(e) => {
                eprintln!("error: jsonnet evaluation failed: {e}");
                std::process::exit(1);
            }
        }
    } else {
        match read_spec(&args.spec) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: failed to read input: {e}");
                std::process::exit(1);
            }
        }
    };
    let dsl: String = match &args.dsl {
        Some(d) => {
            if d != "chartjs" && d != "vegalite" {
                eprintln!("error: unsupported DSL '{d}' (supported: chartjs, vegalite)");
                std::process::exit(1);
            }
            d.clone()
        }
        None => match detect_dsl(&json) {
            Ok(d) => d.to_string(),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
    };
    let spec = match LoadedSpec::new(&json, &dsl, &args.spec, args.data_root.as_deref()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let mut spec_ir = match spec.parse(false) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: parse failed: {e}");
            std::process::exit(1);
        }
    };
    // フォント読込(測定器用)。--font 指定がなければバンドルフォント。
    // バンドルフォントは静的バイナリ埋め込み(数 MB)なので Cow で borrow し、
    // デフォルト時のヒープコピーを避ける。
    let font_bytes: std::borrow::Cow<'static, [u8]> = match &args.font {
        Some(path) => match std::fs::read(path) {
            Ok(b) => std::borrow::Cow::Owned(b),
            Err(e) => {
                eprintln!("error: failed to read font '{path}': {e}");
                std::process::exit(1);
            }
        },
        None => std::borrow::Cow::Borrowed(fulgur_chart::font::DEFAULT_FONT),
    };
    fulgur_chart::layout::override_output_size_with_font(
        &mut spec_ir,
        args.width,
        args.height,
        &font_bytes,
    );
    if let Err(e) =
        fulgur_chart::guard::validate_spec(&spec_ir, &fulgur_chart::guard::InputLimits::default())
    {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
    let measurer = match fulgur_chart::text::TextMeasurer::new(&font_bytes) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: font load failed: {e}");
            std::process::exit(1);
        }
    };
    let model = fulgur_chart::model::build_model(&spec_ir, &measurer);
    // 要素数の多いモデルでも出力全体を String に溜めず、書き込み先へ直接ストリームする。
    if let Err(e) = write_output_with(&args.output, |w| {
        serde_json::to_writer_pretty(&mut *w, &model).map_err(std::io::Error::other)
    }) {
        eprintln!("error: write failed: {e}");
        std::process::exit(3);
    }
}

#[cfg(test)]
mod detect_dsl_tests {
    use super::detect_dsl;

    #[test]
    fn type_key_detects_chartjs() {
        assert_eq!(
            detect_dsl(r#"{"type":"bar","data":{}}"#).unwrap(),
            "chartjs"
        );
    }

    #[test]
    fn mark_key_detects_vegalite() {
        assert_eq!(
            detect_dsl(r#"{"mark":"bar","data":{"values":[]}}"#).unwrap(),
            "vegalite"
        );
    }

    #[test]
    fn mark_takes_priority_over_type() {
        assert_eq!(
            detect_dsl(r#"{"mark":"bar","type":"x"}"#).unwrap(),
            "vegalite"
        );
    }

    #[test]
    fn no_known_key_is_err() {
        assert!(detect_dsl(r#"{"labels":[]}"#).is_err());
    }

    #[test]
    fn invalid_json_is_err() {
        assert!(detect_dsl("not json").is_err());
    }
}

#[cfg(all(test, unix))]
mod staging_tests {
    use super::{install_staged_file, write_staged_file};

    /// ステージ後にパスが別ファイルへの symlink に差し替えられても、その中身を出力へ
    /// コピーしない。
    #[test]
    fn install_refuses_swapped_staging_file() {
        let dir = std::env::temp_dir().join(format!("fulgur_staging_swap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tmp = dir.join(".fulgur-stage.tmp");
        let secret = dir.join("secret.txt");
        let out = dir.join("a.svg");
        std::fs::write(&secret, "private").unwrap();
        let id = write_staged_file(&tmp, b"<svg/>").unwrap();
        // 元の inode を生かしておき、作り直したファイルに同じ inode 番号が再利用されないようにする。
        std::fs::hard_link(&tmp, dir.join("keep")).unwrap();
        std::fs::remove_file(&tmp).unwrap();
        std::os::unix::fs::symlink(&secret, &tmp).unwrap();

        assert!(install_staged_file(&tmp, id, &out, false).is_err());
        assert!(!out.exists());

        // 同じパスに通常ファイルを作り直しても、作成したファイルとは別物なので拒否する。
        std::fs::remove_file(&tmp).unwrap();
        std::fs::write(&tmp, "private").unwrap();
        assert!(install_staged_file(&tmp, id, &out, false).is_err());
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn mkfifo(path: &std::path::Path) {
        use std::os::unix::ffi::OsStrExt;
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: `c_path` is a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    }

    /// FIFO に差し替えられたステージファイルや既存出力で、open が書き手/読み手を待って
    /// 止まらずにエラーを返す。
    #[test]
    fn install_rejects_fifos_without_blocking() {
        let dir = std::env::temp_dir().join(format!("fulgur_staging_fifo_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tmp = dir.join(".fulgur-stage.tmp");
        let out = dir.join("a.svg");

        let id = write_staged_file(&tmp, b"<svg/>").unwrap();
        mkfifo(&out);
        assert!(install_staged_file(&tmp, id, &out, true).is_err());

        std::fs::hard_link(&tmp, dir.join("keep")).unwrap();
        std::fs::remove_file(&tmp).unwrap();
        mkfifo(&tmp);
        std::fs::remove_file(&out).unwrap();
        assert!(install_staged_file(&tmp, id, &out, false).is_err());
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
