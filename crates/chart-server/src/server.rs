use std::sync::Arc;

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{HeaderValue, Method, header},
    routing::{get, post},
};
use tokio::sync::Semaphore;
use tower_governor::{GovernorLayer, governor::GovernorConfigBuilder};
use tower_http::{
    compression::{
        CompressionLayer,
        predicate::{NotForContentType, Predicate, SizeAbove},
    },
    cors::CorsLayer,
};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::{
    backend::ShortlinkBackend,
    config::Config,
    handlers::{chart, mcp, meta, openapi::ApiDoc, shortlink, validate},
    state::AppState,
};

pub fn build_router(cfg: &Config, store: Arc<dyn ShortlinkBackend>) -> Router {
    // 同梱フォントの登録とシェーパの初期化は初回描画で走るので、起動時に済ませて
    // 最初のリクエストが render timeout に食い込まないようにする。
    fulgur_chart::text::FontContext::default_font().shape("0", 12.0);
    // max_concurrent=0 は Semaphore::new(0) で恒久 503 になるため最低 1 に補正。
    let semaphore = Arc::new(Semaphore::new(cfg.max_concurrent.max(1)));
    let state = AppState {
        store,
        semaphore,
        render_timeout_ms: cfg.render_timeout_ms,
        png_compression: cfg.png_compression,
        webp: crate::render::WebpPolicy {
            enabled: cfg.webp_enabled,
            max_area: cfg.max_webp_area,
        },
        // resolve はホットパスなので、Cache-Control ヘッダ値を起動時に一度だけ構築する。
        // `max-age=<u64>` は常に有効な ASCII ヘッダ値なので parse は失敗しない。
        shortlink_cache_control: format!("public, max-age={}", cfg.shortlink_ttl_seconds)
            .parse()
            .expect("shortlink cache-control header value is always valid"),
    };

    // CORS
    let cors = if cfg.cors_origins == "*" {
        CorsLayer::very_permissive()
    } else {
        let origins: Vec<HeaderValue> = cfg
            .cors_origins
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .collect();
        CorsLayer::new()
            .allow_origin(origins)
            .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
            .allow_headers([
                header::CONTENT_TYPE,
                header::AUTHORIZATION,
                header::ACCEPT,
                header::IF_NONE_MATCH,
            ])
    };

    // 圧縮: PNG/WebP は既に圧縮済みのため除外。SVG は image/svg+xml だが圧縮効果が高い。
    let compression = CompressionLayer::new().compress_when(
        SizeAbove::new(32)
            .and(NotForContentType::const_new("image/png"))
            .and(NotForContentType::const_new("image/webp")),
    );

    let mut router = Router::new()
        .route("/health", get(meta::health))
        .route("/llms.txt", get(meta::llms_txt))
        .route("/chart", get(chart::get_chart).post(chart::post_chart))
        .route("/chart/validate", post(validate::post_validate))
        .route("/chart/create", post(shortlink::post_create))
        .route("/chart/s/{id}", get(shortlink::get_shortlink))
        .route("/mcp", post(mcp::mcp_handler))
        .merge(SwaggerUi::new("/docs").url("/openapi.json", ApiDoc::openapi()))
        .with_state(state)
        .layer(compression)
        .layer(DefaultBodyLimit::max(cfg.max_body_size));

    // レート制限: FULGUR_RATE_LIMIT=0（デフォルト）で無効。
    // プロキシ背後のデプロイでは peer アドレスが proxy になるため、
    // 使用する場合は信頼できる転送ヘッダーの設定も検討すること。
    if cfg.rate_limit > 0 {
        // burst_size は u32 で 0 不可。`as u32` の切り捨てで 0 になり起動時 panic しないよう
        // 1..=u32::MAX に飽和させる。60_000/分を超える値は補充間隔 1ms(=60_000/分)に丸まる。
        let rate_limit = u32::try_from(cfg.rate_limit).unwrap_or(u32::MAX).max(1);
        let rate_per_ms = (60_000u64 / u64::from(rate_limit)).max(1);
        let governor_conf = Arc::new(
            GovernorConfigBuilder::default()
                .per_millisecond(rate_per_ms)
                .burst_size(rate_limit)
                .finish()
                .expect("invalid governor config: check rate_limit setting"),
        );
        router = router.layer(GovernorLayer {
            config: governor_conf,
        });
    }

    // CORS は最外層に置く。こうしないと 429 や 413 に CORS ヘッダーが付かず、
    // ブラウザが CORS エラーを報告してしまう。
    router.layer(cors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_store::FileShortlinkStore;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    use crate::render::Compression;

    /// テスト用: tempdir に FileShortlinkStore を作って Arc で返す。
    /// TempDir はリークしてテスト実行中 dir を保持する（テスト専用の許容トレードオフ）。
    async fn temp_file_store() -> std::sync::Arc<FileShortlinkStore> {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        std::sync::Arc::new(
            FileShortlinkStore::new(dir.path(), 512 * 1024)
                .await
                .unwrap(),
        )
    }

    /// hermetic なテスト用デフォルト Config。各ヘルパーは差分フィールドだけを
    /// 上書きする。`Config::parse_from(..)` は clap の env フォールバックで ambient
    /// な `FULGUR_*` を拾い test 前提を崩すため、あえて明示リテラルで組む。
    fn base_config() -> Config {
        Config {
            host: "0.0.0.0".into(),
            port: 3000,
            max_concurrent: 4,
            max_body_size: 102_400,
            render_timeout_ms: 1000,
            shortlink_entry_bytes: 512 * 1024,
            shortlink_dir: "unused".into(),
            shortlink_ttl_seconds: 86_400,
            shortlink_max_bytes: 0, // テストは無制限（容量テストは file_store 側で実施）
            shortlink_max_entries: 0,
            cors_origins: "*".into(),
            rate_limit: 0,
            log_level: "info".into(),
            png_compression: Compression::default(),
            webp_enabled: false,
            max_webp_area: fulgur_chart::raster_direct::MAX_WEBP_AREA_PIXELS,
        }
    }

    async fn restricted_cors_router() -> Router {
        let cfg = Config {
            max_concurrent: 1,
            cors_origins: "https://example.com".into(),
            ..base_config()
        };
        build_router(&cfg, temp_file_store().await)
    }

    async fn router_with_compression(compression: Compression) -> Router {
        let cfg = Config {
            render_timeout_ms: 5000,
            png_compression: compression,
            ..base_config()
        };
        build_router(&cfg, temp_file_store().await)
    }

    /// 指定した起動時設定 `png_compression` の下で PNG をレンダーし、バイト長を返す。
    /// 圧縮は per-request ではなくサーバ設定なので、リクエスト body には compression を付けない。
    async fn png_len_for_config(compression: Compression) -> usize {
        let body = r#"{"chart":{"type":"bar","data":{"labels":["A","B","C","D"],"datasets":[{"data":[12,19,3,5]}]}},"format":"png"}"#;
        let resp = router_with_compression(compression)
            .await
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/chart")
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), 200, "{compression:?} は 200 を返すべき");
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&bytes[0..4], &[0x89, b'P', b'N', b'G'], "PNG を返すべき");
        bytes.len()
    }

    /// u32 に収まらない値や 60_000/分超の値でも governor 設定が不正にならず起動できる。
    #[tokio::test]
    async fn extreme_rate_limit_values_do_not_panic() {
        for rate_limit in [
            1,
            60_000,
            60_001,
            1_000_000,
            u64::from(u32::MAX) + 1,
            u64::MAX,
        ] {
            let cfg = Config {
                rate_limit,
                ..base_config()
            };
            let _ = build_router(&cfg, temp_file_store().await);
        }
    }

    /// /health はバージョンを返さない(未認証の fingerprint 対策)。
    #[tokio::test]
    async fn health_does_not_disclose_version() {
        let resp = build_router(&base_config(), temp_file_store().await)
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json, serde_json::json!({"status": "ok"}));
    }

    /// 起動時設定 png_compression がエンドツーエンドで効くこと。
    /// High は Fast より小さい PNG を返さなければならない(本機能の目的)。
    #[tokio::test]
    async fn compression_config_high_yields_smaller_png_than_fast() {
        let fast = png_len_for_config(Compression::Fast).await;
        let high = png_len_for_config(Compression::High).await;
        assert!(
            high < fast,
            "High ({high}B) は Fast ({fast}B) より小さい PNG を返すべき"
        );
    }

    /// 既定の起動時設定は Balanced であり、Fast 以下のサイズになること。
    /// (`#[serde(default)]` ではなく clap の既定値 + enum 既定が真実源)
    #[tokio::test]
    async fn default_compression_config_is_balanced() {
        assert_eq!(Compression::default(), Compression::Balanced);
        let fast = png_len_for_config(Compression::Fast).await;
        let default = png_len_for_config(Compression::default()).await;
        assert!(default <= fast, "既定(Balanced) は Fast 以下のサイズ");
    }

    #[tokio::test]
    async fn restricted_cors_allows_if_none_match_preflight() {
        let resp = restricted_cors_router()
            .await
            .oneshot(
                Request::builder()
                    .method("OPTIONS")
                    .uri("/chart")
                    .header("origin", "https://example.com")
                    .header("access-control-request-method", "GET")
                    .header("access-control-request-headers", "if-none-match")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        // 制限 CORS でも If-None-Match が許可されていれば OPTIONS 200/204 が返る
        let allowed = resp
            .headers()
            .get("access-control-allow-headers")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_ascii_lowercase().contains("if-none-match"))
            .unwrap_or(false);
        assert!(
            allowed,
            "access-control-allow-headers に if-none-match が含まれていない: {:?}",
            resp.headers()
        );
    }

    /// WebP 無効サーバでは、ETag にマッチする条件付き要求でも 304 ではなく 415 を返す
    /// （フォーマット可用性は描画を伴わない 304 短絡より優先。Codex review 対応）。
    /// 同条件の PNG は precheck 対象外で 304 のままになることも確認する。
    #[tokio::test]
    async fn webp_disabled_returns_415_even_with_matching_etag() {
        let mk = |fmt: &str| {
            let body = format!(
                r#"{{"chart":{{"type":"bar","data":{{"labels":["A"],"datasets":[{{"data":[1]}}]}}}},"format":"{fmt}"}}"#
            );
            Request::builder()
                .method("POST")
                .uri("/chart")
                .header("content-type", "application/json")
                .header("if-none-match", "*") // どの ETag にもマッチ → 304 経路を強制
                .body(Body::from(body))
                .unwrap()
        };

        // router_with_compression は webp_enabled=false（既定 disable）。
        let webp = router_with_compression(Compression::default())
            .await
            .oneshot(mk("webp"))
            .await
            .unwrap();
        assert_eq!(
            webp.status(),
            415,
            "WebP 無効時は 304 でなく 415 を返すべき"
        );

        // PNG は precheck 対象外なので If-None-Match:* で従来どおり 304。
        let png = router_with_compression(Compression::default())
            .await
            .oneshot(mk("png"))
            .await
            .unwrap();
        assert_eq!(
            png.status(),
            304,
            "PNG は If-None-Match:* で 304 を返すべき"
        );
    }
}
