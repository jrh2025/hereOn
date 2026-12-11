//! 使用 `rust-embed` 將編譯完成的前端 PWA 靜態檔案直接打包進單檔執行檔。

use axum::body::Body;
use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../../web/dist"]
struct WebAssets;

/// 處理所有非 `/api/*` 的靜態資源與 SPA 路由請求。
pub async fn serve_static(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let target = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    if let Some(content) = WebAssets::get(target) {
        let mime = mime_guess::from_path(target)
            .first_or_octet_stream()
            .as_ref()
            .to_string();
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .body(Body::from(content.data.into_owned()))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    // SPA fallback：找不到檔案時回傳 index.html
    if let Some(index) = WebAssets::get("index.html") {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(Body::from(index.data.into_owned()))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    (
        StatusCode::NOT_FOUND,
        "找不到前端資源，請先於 web/ 執行 npm run build",
    )
        .into_response()
}
