use crate::{
    render::{self, OutputFormat, RenderError},
    response::{cache_headers, error_response, etag_value, render_response},
    state::AppState,
};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, utoipa::ToSchema, utoipa::IntoParams)]
pub struct ChartQuery {
    /// Chart.js JSON spec (URL-encoded)
    pub c: Option<String>,
    /// Width in pixels
    pub w: Option<u32>,
    /// Height in pixels
    pub h: Option<u32>,
    /// Background colour (e.g. `white`)
    pub bkg: Option<String>,
    /// Output format: `svg`, `png`, `webp`, `data-uri`
    #[serde(default)]
    pub f: OutputFormat,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[allow(dead_code)]
pub struct ChartRequest {
    /// Chart.js v4 spec as JSON object
    pub chart: Value,
    /// Width in pixels
    pub width: Option<u32>,
    /// Height in pixels
    pub height: Option<u32>,
    /// Background colour
    #[serde(rename = "backgroundColor")]
    pub background_color: Option<String>,
    /// Output format: `svg`, `png`, `webp`, `data-uri`
    #[serde(default)]
    pub format: OutputFormat,
    /// DSL frontend (default: `chartjs`)
    #[serde(default = "default_dsl")]
    pub dsl: String,
}

fn default_dsl() -> String {
    "chartjs".to_string()
}

#[utoipa::path(
    get,
    path = "/chart",
    params(ChartQuery),
    responses(
        (status = 200, description = "Chart rendered successfully"),
        (status = 304, description = "Not Modified (ETag match)"),
        (status = 400, description = "Invalid chart spec or missing parameter"),
        (status = 503, description = "Server busy"),
        (status = 504, description = "Render timeout"),
    ),
    tag = "chart"
)]
pub async fn get_chart(
    State(state): State<AppState>,
    Query(q): Query<ChartQuery>,
    headers: HeaderMap,
) -> Response {
    render_from_query(q, headers, state).await
}

/// `ChartQuery` を受けてチャートをレンダリングする共有経路。
/// `GET /chart`(抽出器で `ChartQuery` を得る)と `GET /chart/s/{id}`
/// (store の query 文字列を同じ抽出器で parse する)の両方から呼ばれ、
/// overrides 適用とレンダリングの意味論を一致させる。
pub(crate) async fn render_from_query(
    q: ChartQuery,
    headers: HeaderMap,
    state: AppState,
) -> Response {
    let Some(c) = q.c else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "missing required parameter: c",
                "code": "MISSING_PARAM"
            })),
        )
            .into_response();
    };
    let (json, value) = apply_overrides(&c, q.w, q.h, q.bkg.as_deref());
    handle_render(
        json,
        value,
        q.f,
        "chartjs".to_string(),
        OutputSize::default(),
        headers,
        state,
    )
    .await
}

#[utoipa::path(
    post,
    path = "/chart",
    request_body = ChartRequest,
    responses(
        (status = 200, description = "Chart rendered successfully"),
        (status = 304, description = "Not Modified (ETag match)"),
        (status = 400, description = "Invalid chart spec"),
        (status = 503, description = "Server busy"),
        (status = 504, description = "Render timeout"),
    ),
    tag = "chart"
)]
pub async fn post_chart(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ChartRequest>,
) -> Response {
    // A Vega-Lite spec's width / height size its view, not the image, so the request's
    // image size is applied after parsing instead of being written into the spec.
    let (spec_width, spec_height, size) = if req.dsl == "vegalite" {
        (
            None,
            None,
            OutputSize {
                width: req.width,
                height: req.height,
            },
        )
    } else {
        (req.width, req.height, OutputSize::default())
    };
    let value = apply_overrides_value(
        req.chart,
        spec_width,
        spec_height,
        req.background_color.as_deref(),
    );
    let json = value.to_string(); // Retain canonical JSON and the existing ETag.
    handle_render(json, Some(value), req.format, req.dsl, size, headers, state).await
}

/// Whole-image size a request applies after parsing (Vega-Lite only).
#[derive(Clone, Copy, Default)]
struct OutputSize {
    width: Option<u32>,
    height: Option<u32>,
}

enum RenderInput {
    Json(String),
    Decoded(Value),
}

async fn handle_render(
    json: String,
    value: Option<Value>,
    format: OutputFormat,
    dsl: String,
    size: OutputSize,
    headers: HeaderMap,
    state: AppState,
) -> Response {
    // WebP が無効なら 304 短絡や描画より前に 415 で拒否する。フォーマット可用性は
    // 条件付きリクエスト（古い ETag を持つクライアント）にも一貫して効かせる。
    // 面積予算は描画コスト制御であり、描画を伴わない 304 には適用不要なので enabled のみ判定。
    if format == OutputFormat::Webp
        && let Err(e) = state.webp.check_enabled()
    {
        return error_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, &e);
    }

    // Sizes applied after parsing are part of the representation too.
    let etag = if size.width.is_none() && size.height.is_none() {
        etag_value(&json, format)
    } else {
        etag_value(
            &format!("{json}\x00size={:?}x{:?}", size.width, size.height),
            format,
        )
    };

    // 304 check (RFC 7232 compliant)
    if let Some(inm) = headers.get(axum::http::header::IF_NONE_MATCH)
        && let Ok(inm_str) = inm.to_str()
    {
        let etag_bare = etag.trim_matches('"');
        let matches = inm_str.trim() == "*"
            || inm_str
                .split(',')
                .map(|s| {
                    s.trim()
                        .trim_matches('"')
                        .trim_start_matches("W/")
                        .trim_matches('"')
                })
                .any(|candidate| candidate == etag_bare);
        if matches {
            return (StatusCode::NOT_MODIFIED, cache_headers(&etag)).into_response();
        }
    }

    // Semaphore 取得（超過時 503）
    let permit = match state.semaphore.try_acquire_owned() {
        Ok(p) => p,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [("Retry-After", "1")],
                Json(json!({"error": "server busy", "code": "BUSY"})),
            )
                .into_response();
        }
    };

    // 圧縮・WebP ポリシーはサーバ起動時設定（per-request ではない）。
    let compression = state.png_compression;
    let webp = state.webp;

    // Drop canonical JSON once its ETag is computed when decoded data is available.
    let input = value.map_or_else(|| RenderInput::Json(json), RenderInput::Decoded);

    // タイムアウト付きレンダリング
    let result = tokio::time::timeout(
        std::time::Duration::from_millis(state.render_timeout_ms),
        tokio::task::spawn_blocking(move || {
            let _permit = permit; // クロージャ完了まで permit を保持して Semaphore を正しく解放
            let spec = match input {
                RenderInput::Decoded(value) => render::parse_and_validate_value_for_render_sized(
                    value,
                    &dsl,
                    false,
                    size.width,
                    size.height,
                )?,
                RenderInput::Json(json) => match serde_json::from_str(&json) {
                    Ok(value) if size.width.is_some() || size.height.is_some() => {
                        render::parse_and_validate_value_for_render_sized(
                            value,
                            &dsl,
                            false,
                            size.width,
                            size.height,
                        )?
                    }
                    _ => render::parse_and_validate_for_render(&json, &dsl, false)?,
                },
            };
            render::render(&spec, format, 1.0, compression, webp)
        }),
    )
    .await;

    match result {
        Err(_timeout) => (
            StatusCode::GATEWAY_TIMEOUT,
            Json(json!({"error": "render timeout", "code": "TIMEOUT"})),
        )
            .into_response(),
        Ok(Ok(Ok(bytes))) => render_response(bytes, format, &etag),
        Ok(Ok(Err(e @ RenderError::Parse(_)))) => error_response(StatusCode::BAD_REQUEST, &e),
        Ok(Ok(Err(e @ RenderError::Validate(_)))) => error_response(StatusCode::BAD_REQUEST, &e),
        // WebP 無効など、要求フォーマットがサーバ設定で受け付けられない場合は 415。
        Ok(Ok(Err(e @ RenderError::Unsupported(_)))) => {
            error_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, &e)
        }
        Ok(Ok(Err(e @ RenderError::Render(_)))) => {
            error_response(StatusCode::INTERNAL_SERVER_ERROR, &e)
        }
        Ok(Err(_join_err)) => {
            (StatusCode::INTERNAL_SERVER_ERROR, "render task panicked").into_response()
        }
    }
}

pub(crate) fn apply_overrides_value(
    mut v: Value,
    w: Option<u32>,
    h: Option<u32>,
    bkg: Option<&str>,
) -> Value {
    if let Some(obj) = v.as_object_mut() {
        if let Some(w) = w {
            obj.insert("width".into(), w.into());
        }
        if let Some(h) = h {
            obj.insert("height".into(), h.into());
        }
        if let Some(bkg) = bkg {
            // options が非オブジェクト値の場合は注入をスキップし、パーサーに拒否させる。
            // 非オブジェクトを {} に coerce すると invalid な入力が有効なチャートとして通過してしまう。
            let options = obj
                .entry("options")
                .or_insert_with(|| Value::Object(Default::default()));
            if let Some(opts_obj) = options.as_object_mut() {
                let theme = opts_obj
                    .entry("theme")
                    .or_insert_with(|| Value::Object(Default::default()));
                // null は absent と同等（Chart.js パーサーは null theme を省略と同様に扱う）。
                // 非オブジェクト・非 null の値（文字列等）は invalid なので注入をスキップする。
                if theme.is_null() {
                    *theme = Value::Object(Default::default());
                }
                if let Some(theme_obj) = theme.as_object_mut() {
                    theme_obj.insert("backgroundColor".into(), bkg.into());
                }
            }
        }
    }
    v
}

fn apply_overrides(
    json: &str,
    w: Option<u32>,
    h: Option<u32>,
    bkg: Option<&str>,
) -> (String, Option<Value>) {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        // Preserve malformed JSON until the worker runs, including 304/busy precedence.
        return (json.to_string(), None);
    };
    let value = apply_overrides_value(v, w, h, bkg);
    (value.to_string(), Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn apply_overrides_theme_null_injects_background() {
        let spec = json!({"type": "bar", "options": {"theme": null}});
        let result = apply_overrides_value(spec, None, None, Some("white"));
        assert_eq!(result["options"]["theme"]["backgroundColor"], "white");
    }

    #[test]
    fn apply_overrides_theme_absent_injects_background() {
        let spec = json!({"type": "bar"});
        let result = apply_overrides_value(spec, None, None, Some("red"));
        assert_eq!(result["options"]["theme"]["backgroundColor"], "red");
    }

    #[test]
    fn apply_overrides_theme_string_skips_injection() {
        let spec = json!({"type": "bar", "options": {"theme": "dark"}});
        let result = apply_overrides_value(spec, None, None, Some("white"));
        assert_eq!(result["options"]["theme"], "dark");
    }

    #[test]
    fn query_w_h_flow_through_to_spec_dimensions() {
        // /chart?w=&h=: apply_overrides が top-level に注入 → chartjs parser が ChartSpec へ
        // 反映する合成経路(issue fulgur-chart-tgb の受け入れ条件)を end-to-end で検証する。
        let spec = json!({"type": "bar", "data": {"labels": ["A"], "datasets": [{"data": [1]}]}});
        let v = apply_overrides_value(spec, Some(640), Some(360), None);
        let parsed = render::parse_and_validate(&v.to_string(), "chartjs", false).unwrap();
        assert_eq!(parsed.width, 640.0);
        assert_eq!(parsed.height, 360.0);
        // QuickChart draws non-responsive charts (`responsive: false`): a pie keeps the
        // requested canvas instead of a 1:1 one inside it.
        let spec = json!({"type": "pie", "data": {"labels": ["A"], "datasets": [{"data": [1]}]}});
        let v = apply_overrides_value(spec, Some(640), Some(360), None);
        let parsed = render::parse_and_validate(&v.to_string(), "chartjs", false).unwrap();
        assert_eq!((parsed.width, parsed.height), (640.0, 360.0));
        // The config's own `responsive: false` changes nothing: the canvas is the requested
        // size, or the default one.
        for (w, h) in [(Some(640), Some(360)), (None, None)] {
            let spec = json!({"type": "pie", "options": {"responsive": false},
                "data": {"labels": ["A"], "datasets": [{"data": [1]}]}});
            let plain = json!({"type": "pie",
                "data": {"labels": ["A"], "datasets": [{"data": [1]}]}});
            let size = |spec: Value| {
                let v = apply_overrides_value(spec, w, h, None);
                let text = render::parse_and_validate(&v.to_string(), "chartjs", false).unwrap();
                let value = render::parse_and_validate_value(v, "chartjs", false).unwrap();
                assert_eq!((text.width, text.height), (value.width, value.height));
                (text.width, text.height)
            };
            assert_eq!(size(spec), size(plain));
        }
    }
}
