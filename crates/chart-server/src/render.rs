//! fulgur-chart API の薄いラッパ。
//!
//! parse → validate → render のパイプラインを提供し、
//! HTTP ハンドラから呼ばれることを想定している。

use fulgur_chart::{
    font::DEFAULT_FONT,
    frontend,
    guard::{self, InputLimits},
    ir::ChartSpec,
    layout,
    raster_direct::{self, PngCompression},
    render,
    text::TextMeasurer,
};

/// chart-server が外部 Chart.js 入力に許す軸ラベル数と小数部の上限。
const MAX_RENDER_AXIS_TICKS: usize = 32;
const MAX_RENDER_AXIS_FRACTION_DIGITS: u8 = 20;

// ---------------------------------------------------------------------------
// 出力フォーマット
// ---------------------------------------------------------------------------

/// チャートの出力フォーマット。
///
/// `"data-uri"` のみ serde で rename する。
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Svg,
    #[default]
    Png,
    Webp,
    #[serde(rename = "data-uri")]
    DataUri,
}

impl OutputFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::DataUri => "data-uri",
        }
    }
}

/// PNG 圧縮プリセット。サイズと速度のトレードオフ（PNG のみ有効）。
///
/// `fast` は最速・最大サイズ、`high` は最小サイズ・最も遅い。
/// 既定は `balanced`（高速のままサイズを大幅削減）。
///
/// クライアントが per-request で選ぶ値ではなく、**サーバ起動時オプション**
/// (`--png-compression` / `FULGUR_PNG_COMPRESSION`) で運用者が一度決める設定。
#[derive(Debug, Clone, Copy, Default, PartialEq, clap::ValueEnum)]
pub enum Compression {
    Fast,
    #[default]
    Balanced,
    High,
}

impl Compression {
    fn to_png(self) -> PngCompression {
        match self {
            Self::Fast => PngCompression::Fast,
            Self::Balanced => PngCompression::Balanced,
            Self::High => PngCompression::High,
        }
    }
}

// ---------------------------------------------------------------------------
// エラー型
// ---------------------------------------------------------------------------

/// WebP 出力のサーバ側ポリシー（起動時設定）。
///
/// WebP はロスレスエンコードで pixmap + 入力複製 + 出力 Vec の最大 3 フレーム分の
/// メモリを要し、untrusted spec を受けるサーバでは OOM 経路になりうる。そのため
/// 既定では **無効**（opt-in）とし、有効化時も面積予算 `max_area` で運用者が
/// メモリ上限を絞れるようにする。
#[derive(Debug, Clone, Copy)]
pub struct WebpPolicy {
    /// WebP 出力を許可するか。`false` なら format=webp を拒否する。
    pub enabled: bool,
    /// scale 適用後の最大ピクセル面積。ピークメモリ ≈ 面積 × 4B × 3。
    /// ライブラリの `MAX_WEBP_AREA_PIXELS` が hard backstop で、ここはそれ以下に
    /// 絞るための運用ノブ。
    pub max_area: u64,
}

impl WebpPolicy {
    /// WebP が無効なら `Unsupported` を返す。`render` の本処理に加えて、ハンドラが
    /// 304 短絡より前にフォーマット可用性を判定するためにも使う（描画を伴わない 304 でも
    /// 無効フォーマットは一貫して拒否する）。
    pub fn check_enabled(&self) -> Result<(), RenderError> {
        if self.enabled {
            Ok(())
        } else {
            Err(RenderError::Unsupported(
                "WebP output is disabled on this server (set FULGUR_WEBP_ENABLED=true to enable)"
                    .to_string(),
            ))
        }
    }

    /// 実効的な面積上限。運用ノブ `max_area` をライブラリの hard limit に丸めるので、
    /// hard limit 超の設定値があっても renderer 呼び出し前に `Validate` で弾ける
    /// （= ライブラリ側の `Render` エラー→500 ではなく 400 になる）。
    fn effective_max_area(&self) -> u64 {
        self.max_area.min(raster_direct::MAX_WEBP_AREA_PIXELS)
    }
}

/// レンダリングパイプラインで発生するエラー。
#[derive(Debug)]
pub enum RenderError {
    /// JSON パースまたは DSL 変換の失敗。
    Parse(String),
    /// 入力上限検証の失敗（DoS 対策）。
    Validate(String),
    /// 描画処理の失敗（フォント読み込み失敗・ラスタライズ失敗など）。
    Render(String),
    /// 要求されたフォーマットがサーバ設定で無効（例: WebP が opt-in 未許可）。
    Unsupported(String),
}

impl RenderError {
    /// HTTP レスポンス等で使用するエラーコード文字列。
    pub fn code(&self) -> &'static str {
        match self {
            Self::Parse(_) => "PARSE_ERROR",
            Self::Validate(_) => "VALIDATE_ERROR",
            Self::Render(_) => "RENDER_ERROR",
            Self::Unsupported(_) => "UNSUPPORTED_FORMAT",
        }
    }

    /// エラーの詳細メッセージ。
    pub fn message(&self) -> &str {
        match self {
            Self::Parse(m) | Self::Validate(m) | Self::Render(m) | Self::Unsupported(m) => m,
        }
    }
}

// ---------------------------------------------------------------------------
// パブリック API
// ---------------------------------------------------------------------------

/// JSON 文字列を DSL に従ってパースし、入力上限を検証して `ChartSpec` を返す。
///
/// # 引数
/// - `json`: chart.js v4 互換 JSON またはVega-Lite JSON 文字列
/// - `dsl`: `"vegalite"` で Vega-Lite（`vegalite` feature が無効なら `Parse` エラー）、
///   それ以外は chart.js として解釈
/// - `strict`: strict モードで parse するか
pub fn parse_and_validate(json: &str, dsl: &str, strict: bool) -> Result<ChartSpec, RenderError> {
    let spec = match dsl {
        "vegalite" => parse_vegalite_json(json, strict),
        _ => parse_quickchart_json(json, strict),
    }
    .map_err(RenderError::Parse)?;

    validate_parsed_spec(spec)
}

/// Parse and validate JSON already decoded by an HTTP extractor.
pub fn parse_and_validate_value(
    value: serde_json::Value,
    dsl: &str,
    strict: bool,
) -> Result<ChartSpec, RenderError> {
    let spec = match dsl {
        "vegalite" => parse_vegalite_value(value, strict),
        _ => parse_quickchart_value(value, strict),
    }
    .map_err(RenderError::Parse)?;
    validate_parsed_spec(spec)
}

#[cfg(feature = "vegalite")]
fn parse_vegalite_json(json: &str, strict: bool) -> Result<ChartSpec, String> {
    frontend::vegalite::parse(json, strict)
}

#[cfg(not(feature = "vegalite"))]
fn parse_vegalite_json(_json: &str, _strict: bool) -> Result<ChartSpec, String> {
    Err(frontend::VEGALITE_DISABLED.to_string())
}

/// [`parse_vegalite_json`] for a decoded spec.
#[cfg(feature = "vegalite")]
fn parse_vegalite_value(value: serde_json::Value, strict: bool) -> Result<ChartSpec, String> {
    frontend::vegalite::parse_value(value, strict)
}

#[cfg(not(feature = "vegalite"))]
fn parse_vegalite_value(_value: serde_json::Value, _strict: bool) -> Result<ChartSpec, String> {
    Err(frontend::VEGALITE_DISABLED.to_string())
}

/// Parses a Chart.js config as QuickChart draws it ([`quickchart_canvas`]).
fn parse_quickchart_json(json: &str, strict: bool) -> Result<ChartSpec, String> {
    // A key may also be written with escapes.
    if !json.contains("responsive") && !json.contains("\\u") {
        return frontend::chartjs::parse(json, strict).map(quickchart_canvas);
    }
    match serde_json::from_str(json) {
        Ok(value) => parse_quickchart_value(value, strict),
        // Let the parser report invalid JSON.
        Err(_) => frontend::chartjs::parse(json, strict).map(quickchart_canvas),
    }
}

/// [`parse_quickchart_json`] for a decoded config.
fn parse_quickchart_value(mut value: serde_json::Value, strict: bool) -> Result<ChartSpec, String> {
    // QuickChart's canvas is the requested size whatever the config's `responsive` says;
    // fulgur would otherwise size a non-responsive chart from its canvas attributes.
    if let Some(options) = value
        .get_mut("options")
        .and_then(serde_json::Value::as_object_mut)
    {
        options.remove("responsive");
    }
    frontend::chartjs::parse_value(value, strict).map(quickchart_canvas)
}

/// QuickChart draws Chart.js charts with `responsive: false`, on a canvas of exactly the
/// requested size, so `aspectRatio` does not shrink it.
fn quickchart_canvas(mut spec: ChartSpec) -> ChartSpec {
    fulgur_chart::layout::use_fixed_chartjs_canvas(&mut spec);
    spec
}

fn validate_parsed_spec(spec: ChartSpec) -> Result<ChartSpec, RenderError> {
    guard::validate_spec(&spec, &InputLimits::default()).map_err(RenderError::Validate)?;
    Ok(spec)
}

/// Chart.js spec を検証し、描画時の tick/label 予算を適用して返す。
///
/// 一つのリクエストで大量の tick と長いラベルを組み合わせた入力が、描画 worker を
/// 長時間占有しないよう、x/y 軸それぞれの目盛り数と小数桁数に上限を設ける。
pub fn parse_and_validate_for_render(
    json: &str,
    dsl: &str,
    strict: bool,
) -> Result<ChartSpec, RenderError> {
    let mut spec = parse_and_validate(json, dsl, strict)?;
    if dsl != "vegalite" {
        apply_chartjs_render_budget(&mut spec);
    }
    Ok(spec)
}

/// Apply the same render-time budgets to an already decoded request.
pub fn parse_and_validate_value_for_render(
    value: serde_json::Value,
    dsl: &str,
    strict: bool,
) -> Result<ChartSpec, RenderError> {
    let mut spec = parse_and_validate_value(value, dsl, strict)?;
    if dsl != "vegalite" {
        apply_chartjs_render_budget(&mut spec);
    }
    Ok(spec)
}

/// [`parse_and_validate_value_for_render`] for a request that also sizes the whole image.
/// A Vega-Lite spec's own `width` / `height` size its view, so the request's sizes are
/// applied after parsing, as the CLI and bindings do, and the result is validated again.
pub fn parse_and_validate_value_for_render_sized(
    value: serde_json::Value,
    dsl: &str,
    strict: bool,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<ChartSpec, RenderError> {
    if width.is_none() && height.is_none() {
        return parse_and_validate_value_for_render(value, dsl, strict);
    }
    // Validate the image the request asks for, not the size it replaces.
    let mut spec = match dsl {
        "vegalite" => parse_vegalite_value(value, strict),
        _ => parse_quickchart_value(value, strict),
    }
    .map_err(RenderError::Parse)?;
    if dsl != "vegalite" {
        apply_chartjs_render_budget(&mut spec);
    }
    fulgur_chart::layout::override_output_size_with_font(
        &mut spec,
        width.map(f64::from),
        height.map(f64::from),
        DEFAULT_FONT,
    );
    validate_parsed_spec(spec)
}

fn apply_chartjs_render_budget(spec: &mut ChartSpec) {
    for axis in [&mut spec.x_axis, &mut spec.y_axis] {
        axis.ticks.count = axis
            .ticks
            .count
            .map(|count| count.min(MAX_RENDER_AXIS_TICKS));
        axis.ticks.max_ticks_limit = Some(
            axis.ticks
                .max_ticks_limit
                .unwrap_or(MAX_RENDER_AXIS_TICKS)
                .clamp(2, MAX_RENDER_AXIS_TICKS),
        );
        if let Some(format) = &mut axis.ticks.format {
            format.minimum_fraction_digits = format
                .minimum_fraction_digits
                .map(|digits| digits.min(MAX_RENDER_AXIS_FRACTION_DIGITS));
            format.maximum_fraction_digits = format
                .maximum_fraction_digits
                .map(|digits| digits.min(MAX_RENDER_AXIS_FRACTION_DIGITS));
        }
    }
}

/// `ChartSpec` を指定フォーマットにレンダリングしてバイト列を返す。
///
/// `DataUri` の場合は SVG bytes を返す（data URI への変換は呼び出し元が行う）。
/// `scale` は PNG/WebP のみ有効。SVG では無視される。
/// `compression` は PNG のみ有効（WebP は lossless、SVG はテキストのため無視）。
/// `webp` は WebP のみ有効。無効時は format=webp を `Unsupported` で拒否し、
/// 有効時も面積予算超過を `Validate` で pixmap 確保前に拒否する（OOM 対策）。
pub fn render(
    spec: &ChartSpec,
    format: OutputFormat,
    scale: f32,
    compression: Compression,
    webp: WebpPolicy,
) -> Result<Vec<u8>, RenderError> {
    match format {
        OutputFormat::Svg | OutputFormat::DataUri => {
            let svg = render::render_chart_with_limits(spec, &guard::InputLimits::default())
                .map_err(RenderError::Render)?;
            Ok(svg.into_bytes())
        }
        OutputFormat::Png => {
            raster_direct::render_chart_to_png_with(spec, scale, DEFAULT_FONT, compression.to_png())
                .map_err(RenderError::Render)
        }
        OutputFormat::Webp => {
            webp.check_enabled()?;
            // pixmap(256MB 級)を確保する前に、サーバの面積予算で弾く。予算は
            // ライブラリの hard limit に丸めるので、hard limit 超の面積は renderer
            // 呼び出し前に Validate(400) で弾く（ライブラリの Render→500 にしない）。
            let max_area = webp.effective_max_area();
            let area = webp_output_area(spec, scale);
            if area > max_area {
                return Err(RenderError::Validate(format!(
                    "WebP output area {area} px exceeds the server limit of {max_area} px"
                )));
            }
            raster_direct::render_chart_to_webp(spec, scale, DEFAULT_FONT)
                .map_err(RenderError::Render)
        }
    }
}

/// scale 適用後の WebP 出力ピクセル面積を求める（面積予算チェック用）。
///
/// ライブラリの `layout::chart_size` と `pixel_dimensions` を使い、予算判定が実際の
/// 確保サイズとずれないようにする。
fn webp_output_area(spec: &ChartSpec, scale: f32) -> u64 {
    let measurer = TextMeasurer::new(DEFAULT_FONT).expect("bundled default font must be valid");
    let (w, h) = layout::chart_size(spec, &measurer).pixel_dimensions(scale);
    w as u64 * h as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_specs_apply_render_budgets_and_input_limits() {
        let value = serde_json::json!({"type":"bar", "width":640,
            "data":{"datasets":[{"data":[1,2]}]},
            "options":{"scales":{"x":{"ticks":{"count":1000}}}}});
        let spec = parse_and_validate_value_for_render(value, "chartjs", false).unwrap();
        assert_eq!(spec.width, 640.0);
        assert_eq!(spec.x_axis.ticks.count, Some(MAX_RENDER_AXIS_TICKS));
        assert!(matches!(
            parse_and_validate_value(
                serde_json::json!({"type":"bar","data":false}),
                "chartjs",
                false
            ),
            Err(RenderError::Parse(_))
        ));
        assert!(matches!(
            parse_and_validate_value(
                serde_json::json!({"type":"bar","width":0,"data":{"datasets":[{"data":[1]}]}}),
                "chartjs",
                false
            ),
            Err(RenderError::Validate(_))
        ));
    }

    #[cfg(not(feature = "vegalite"))]
    #[test]
    fn vegalite_is_refused_without_the_feature() {
        let json = r#"{"mark":"bar","data":{"values":[{"x":"a","y":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}"#;
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        for result in [
            parse_and_validate(json, "vegalite", false),
            parse_and_validate_value(value.clone(), "vegalite", false),
            parse_and_validate_value_for_render_sized(value, "vegalite", false, Some(500), None),
        ] {
            let error = result.unwrap_err();
            assert_eq!(error.code(), "PARSE_ERROR");
            assert_eq!(error.message(), frontend::VEGALITE_DISABLED);
        }
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn decoded_vegalite_specs_use_the_requested_frontend() {
        let value = serde_json::json!({"mark":"bar", "data":{"values":[{"x":"a","y":2}]},
            "encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}});
        let spec = parse_and_validate_value_for_render(value, "vegalite", false).unwrap();
        assert_eq!(spec.series[0].values, [2.0]);
        assert_eq!(spec.x_axis.ticks.max_ticks_limit, None);
    }

    fn bar_spec() -> ChartSpec {
        parse_and_validate(
            r#"{"type":"bar","data":{"labels":["A","B"],"datasets":[{"data":[1,2]}]}}"#,
            "chartjs",
            false,
        )
        .unwrap()
    }

    #[test]
    fn chartjs_render_budget_bounds_scatter_tick_labels() {
        let json = r#"{
            "type":"scatter",
            "data":{"datasets":[{"data":[{"x":0.25,"y":0.25},{"x":0.75,"y":0.75}]}]},
            "options":{"scales":{
                "x":{"min":0,"max":1,"ticks":{"count":4294967295,"maxTicksLimit":4294967295,
                    "format":{"minimumFractionDigits":255,"maximumFractionDigits":255}}},
                "y":{"min":0,"max":1,"ticks":{"count":4294967295,"maxTicksLimit":4294967295,
                    "format":{"minimumFractionDigits":255,"maximumFractionDigits":255}}}
            }}
        }"#;
        let spec = parse_and_validate_for_render(json, "chartjs", false).unwrap();
        assert_eq!(spec.x_axis.ticks.count, Some(MAX_RENDER_AXIS_TICKS));
        assert_eq!(spec.y_axis.ticks.count, Some(MAX_RENDER_AXIS_TICKS));
        assert_eq!(
            spec.x_axis.ticks.max_ticks_limit,
            Some(MAX_RENDER_AXIS_TICKS)
        );
        assert_eq!(
            spec.x_axis
                .ticks
                .format
                .as_ref()
                .unwrap()
                .maximum_fraction_digits,
            Some(MAX_RENDER_AXIS_FRACTION_DIGITS)
        );
        assert_eq!(
            spec.y_axis
                .ticks
                .format
                .as_ref()
                .unwrap()
                .minimum_fraction_digits,
            Some(MAX_RENDER_AXIS_FRACTION_DIGITS)
        );

        let svg = render::render_chart(&spec);
        let labels: Vec<&str> = svg
            .split("</text>")
            .filter_map(|fragment| fragment.rsplit_once('>').map(|(_, text)| text))
            .filter(|text| text.parse::<f64>().is_ok())
            .collect();
        // Every y label, and the x labels Chart.js auto-skip keeps over the width.
        assert_eq!(
            labels.len(),
            MAX_RENDER_AXIS_TICKS + MAX_RENDER_AXIS_TICKS / 2
        );
        assert!(labels.iter().all(|label| {
            label.split_once('.').is_none_or(|(_, fraction)| {
                fraction.len() <= MAX_RENDER_AXIS_FRACTION_DIGITS as usize
            })
        }));
        assert!(labels.iter().map(|label| label.len()).sum::<usize>() <= 64 * 22);
    }

    #[test]
    fn render_tick_budget_defaults_step_limit_and_bounds_compact_precision() {
        let spec = parse_and_validate_for_render(
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"data":[0,1]}]},
                "options":{"scales":{"y":{"ticks":{"stepSize":0.1,"format":{"notation":"compact"}}}}}}"#,
            "chartjs",
            false,
        )
        .unwrap();
        assert_eq!(spec.y_axis.ticks.count, None);
        assert_eq!(
            spec.y_axis.ticks.max_ticks_limit,
            Some(MAX_RENDER_AXIS_TICKS)
        );
        assert_eq!(
            spec.y_axis
                .ticks
                .format
                .as_ref()
                .unwrap()
                .maximum_fraction_digits,
            None
        );
        assert!(spec.x_axis.ticks.format.is_none());

        let compact_svg = render::render_chart(
            &parse_and_validate_for_render(
                r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"data":[0,999.9]}]},
                    "options":{"scales":{"y":{"min":0,"max":999.9,"ticks":{"stepSize":999.9,"format":{"notation":"compact"}}}}}}"#,
                "chartjs",
                false,
            )
            .unwrap(),
        );
        // Chart.js keeps one fraction digit for 999.9 (delta 0.9), so compact notation
        // prints it as is rather than rounding it up to "1K".
        assert!(compact_svg.contains(">999.9</text>"));
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn chartjs_render_budget_does_not_apply_to_vegalite() {
        let vegalite = parse_and_validate_for_render(
            r#"{"mark":"line","data":{"values":[{"category":"a","value":1},{"category":"b","value":2}]},
                "encoding":{"x":{"field":"category","type":"nominal"},"y":{"field":"value","type":"quantitative"}}}"#,
            "vegalite",
            false,
        )
        .unwrap();
        assert_eq!(vegalite.x_axis.ticks.max_ticks_limit, None);
    }

    fn webp_on(max_area: u64) -> WebpPolicy {
        WebpPolicy {
            enabled: true,
            max_area,
        }
    }

    /// WebP が無効なら format=webp は Unsupported（→ 415）で拒否される。
    #[test]
    fn webp_disabled_is_unsupported() {
        let policy = WebpPolicy {
            enabled: false,
            max_area: u64::MAX,
        };
        let err = render(
            &bar_spec(),
            OutputFormat::Webp,
            1.0,
            Compression::default(),
            policy,
        )
        .unwrap_err();
        assert!(matches!(err, RenderError::Unsupported(_)));
        assert_eq!(err.code(), "UNSUPPORTED_FORMAT");
    }

    /// WebP 有効・面積予算内なら通常どおり WebP バイト列を返す。
    #[test]
    fn webp_enabled_within_budget_renders() {
        let bytes = render(
            &bar_spec(),
            OutputFormat::Webp,
            1.0,
            Compression::default(),
            webp_on(fulgur_chart::raster_direct::MAX_WEBP_AREA_PIXELS),
        )
        .unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WEBP");
    }

    /// サーバ予算を無制限にしても、ライブラリ hard limit 超の面積は Validate(→400)で
    /// 弾く（renderer の Render(→500)にしない）。effective_max_area のクランプを検証。
    #[test]
    fn webp_over_library_hard_limit_is_validate_not_render() {
        let mut spec = bar_spec();
        // 5000×5000 = 25,000,000 > ライブラリ cap(≈21.3M)。
        spec.width = 5000.0;
        spec.height = 5000.0;
        let err = render(
            &spec,
            OutputFormat::Webp,
            1.0,
            Compression::default(),
            webp_on(u64::MAX),
        )
        .unwrap_err();
        assert!(
            matches!(err, RenderError::Validate(_)),
            "got {err:?}, want Validate"
        );
    }

    /// サーバ面積予算を超える要求は pixmap 確保前に Validate（→ 400）で拒否する。
    #[test]
    fn webp_over_server_budget_is_validate_error() {
        // 予算をわざと極小(100px)にすると通常チャートでも超過する。
        let err = render(
            &bar_spec(),
            OutputFormat::Webp,
            1.0,
            Compression::default(),
            webp_on(100),
        )
        .unwrap_err();
        assert!(matches!(err, RenderError::Validate(_)));
        assert!(err.message().contains("server limit"));
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn webp_plot_area_budget_uses_expanded_scene_dimensions() {
        let spec = parse_and_validate(
            r#"{
                "data":{"values":[
                    {"timestamp":"1970-01-01T00:00:00.100Z","value":1},
                    {"timestamp":"1970-01-01T00:00:00.900Z","value":2}
                ]},
                "mark":{"type":"line"},
                "encoding":{
                    "x":{"field":"timestamp","type":"temporal"},
                    "y":{"field":"value","type":"quantitative"}
                },
                "width":720,
                "height":320
            }"#,
            "vegalite",
            false,
        )
        .unwrap();
        let plot_area = spec.width as u64 * spec.height as u64;

        let err = render(
            &spec,
            OutputFormat::Webp,
            1.0,
            Compression::default(),
            webp_on(plot_area),
        )
        .unwrap_err();
        assert!(matches!(err, RenderError::Validate(_)));
        assert!(err.message().contains("server limit"));
    }

    /// WebP ポリシーは PNG に影響しない（WebP 無効でも PNG は描画できる）。
    #[test]
    fn png_ignores_webp_policy() {
        let policy = WebpPolicy {
            enabled: false,
            max_area: 0,
        };
        let bytes = render(
            &bar_spec(),
            OutputFormat::Png,
            1.0,
            Compression::default(),
            policy,
        )
        .unwrap();
        assert_eq!(&bytes[0..4], &[0x89, b'P', b'N', b'G']);
    }
}
