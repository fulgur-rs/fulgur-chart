use axum::{Json, http::StatusCode, response::IntoResponse};
use serde_json::json;

#[utoipa::path(
    get,
    path = "/health",
    responses(
        (status = 200, description = "Server is healthy"),
    ),
    tag = "meta"
)]
pub async fn health() -> impl IntoResponse {
    // 未認証で公開されるため、デプロイ版の fingerprint になるバージョンは返さない。
    Json(json!({ "status": "ok" }))
}

pub async fn llms_txt() -> impl IntoResponse {
    (
        StatusCode::OK,
        [("content-type", "text/plain; charset=utf-8")],
        include_str!("../../llms.txt"),
    )
}
