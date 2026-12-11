use super::AppState;
use axum::Json;
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderValue, Method, Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use hereon_core::crypto::constant_time_eq;
use qrcode::QrCode;
use qrcode::render::svg;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
/// 產生隨機十六進位配對金鑰。
pub fn generate_pair_token() -> String {
    let mut buf = [0u8; 16];
    let _ = getrandom::fill(&mut buf);
    hex::encode(buf)
}

/// 計算目前區網配對網址（供手機瀏覽器直接開啟）。
pub fn build_lan_url(port: u16, token: &str, lan_enabled: bool) -> Option<String> {
    if !lan_enabled {
        return None;
    }
    let ip = local_ip_address::local_ip().ok()?;
    Some(format!("http://{ip}:{port}/?pair={token}"))
}

pub(super) fn render_qr_svg(content: &str) -> String {
    match QrCode::new(content.as_bytes()) {
        Ok(code) => code
            .render::<svg::Color<'_>>()
            .min_dimensions(220, 220)
            .dark_color(svg::Color("#1E1C1A"))
            .light_color(svg::Color("#FFFFFF"))
            .build(),
        Err(_) => String::new(),
    }
}

pub(super) fn attach_security_headers(resp: &mut Response) {
    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
}

pub(super) fn forbidden_json(msg: &str) -> Response {
    let mut resp = (
        StatusCode::FORBIDDEN,
        Json(serde_json::json!({ "error": msg })),
    )
        .into_response();
    attach_security_headers(&mut resp);
    resp
}

pub(super) fn extract_host_only(raw_host: &str) -> Option<String> {
    let trimmed = raw_host.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '@', '?', '#', ' ', '\t']) {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        let end = rest.find(']')?;
        let inner = &rest[..end];
        let after = &rest[end + 1..];
        if !after.is_empty() {
            let port_part = after.strip_prefix(':')?;
            if port_part.is_empty() || !port_part.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
        }
        return (!inner.is_empty()).then(|| inner.to_ascii_lowercase());
    }
    if let Ok(ip) = trimmed.parse::<Ipv6Addr>() {
        return Some(ip.to_string());
    }
    if let Some((host, port_str)) = trimmed.rsplit_once(':') {
        if port_str.is_empty()
            || !port_str.chars().all(|c| c.is_ascii_digit())
            || host.contains(':')
        {
            return None;
        }
        return (!host.is_empty()).then(|| host.to_ascii_lowercase());
    }
    Some(trimmed.to_ascii_lowercase())
}

pub(super) fn is_allowed_host(raw_host: &str, lan_enabled: bool) -> bool {
    let Some(host) = extract_host_only(raw_host) else {
        return false;
    };
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    if !lan_enabled {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                return v4.is_loopback() || v4.is_private() || v4.is_link_local();
            }
            IpAddr::V6(v6) => {
                let seg0 = v6.segments()[0];
                let is_ula = (seg0 & 0xfe00) == 0xfc00;
                let is_link_local = (seg0 & 0xffc0) == 0xfe80;
                return v6.is_loopback() || is_ula || is_link_local;
            }
        }
    }
    if let Ok(local) = local_ip_address::local_ip() {
        return host == local.to_string().to_ascii_lowercase();
    }
    false
}

pub(super) fn origin_matches_host(origin_or_referer: &str, host_header: &str) -> bool {
    let trimmed_origin = origin_or_referer.trim();
    let trimmed_host = host_header.trim();
    if trimmed_origin.is_empty()
        || trimmed_origin.eq_ignore_ascii_case("null")
        || trimmed_host.is_empty()
        || trimmed_host.contains(['/', '@', '?', '#', ' ', '\t'])
    {
        return false;
    }
    let Ok(origin_url) = url::Url::parse(trimmed_origin) else {
        return false;
    };
    if !matches!(origin_url.scheme(), "http" | "https") {
        return false;
    }
    let Some(origin_host) = origin_url.host_str() else {
        return false;
    };
    let Ok(host_url) = url::Url::parse(&format!("{}://{trimmed_host}", origin_url.scheme())) else {
        return false;
    };
    let Some(expected_host) = host_url.host_str() else {
        return false;
    };
    origin_host.eq_ignore_ascii_case(expected_host)
        && origin_url.port_or_known_default() == host_url.port_or_known_default()
}

/// 本機 HTTP 請求安全護欄中介層：
/// 1. 驗證 `Host` 標頭防範 DNS Rebinding 攻擊；
/// 2. 檢查 `Sec-Fetch-Site`、`Origin`、`Referer` 與自訂 `X-HereOn-CSRF` 標頭防範跨站請求偽造（CSRF）；
/// 3. 為所有回應加上標準安全標頭（`nosniff`、`DENY`、`no-referrer`）。
pub(super) async fn security_guard_middleware(
    State(state): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let Some(host_str) = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
    else {
        return forbidden_json("缺少合法 Host 標頭（已拒絕存取）");
    };
    if !is_allowed_host(host_str, state.lan_enabled) {
        return forbidden_json("不允許的 Host 標頭（已阻擋疑似 DNS Rebinding 請求）");
    }

    let path = req.uri().path();
    if path.starts_with("/api") {
        if let Some(sfs) = req
            .headers()
            .get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
        {
            let clean_sfs = sfs.trim();
            if !clean_sfs.eq_ignore_ascii_case("same-origin")
                && !clean_sfs.eq_ignore_ascii_case("none")
            {
                return forbidden_json("跨站請求已遭阻擋（Sec-Fetch-Site 驗證未通過）");
            }
        }

        if let Some(origin) = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            && !origin_matches_host(origin, host_str)
        {
            return forbidden_json("跨來源請求已遭阻擋（Origin 與本機 Host 不符）");
        }

        let is_mutating = matches!(
            *req.method(),
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        );
        if is_mutating {
            if let Some(referer) = req
                .headers()
                .get(header::REFERER)
                .and_then(|v| v.to_str().ok())
                && !origin_matches_host(referer, host_str)
            {
                return forbidden_json("跨來源請求已遭阻擋（Referer 與本機 Host 不符）");
            }

            let has_csrf_header = req
                .headers()
                .get("x-hereon-csrf")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.trim() == "1");
            let is_mcp_endpoint = matches!(path, "/api/ai/mcp" | "/api/ai/call");
            let has_browser_headers = req.headers().contains_key(header::ORIGIN)
                || req.headers().contains_key(header::REFERER)
                || req.headers().contains_key("sec-fetch-site")
                || req.headers().contains_key("sec-fetch-mode")
                || req.headers().contains_key("sec-fetch-dest");

            if !has_csrf_header && !(is_mcp_endpoint && !has_browser_headers) {
                return forbidden_json("缺少安全 CSRF 驗證標頭（X-HereOn-CSRF）");
            }
        }
    }

    let mut resp = next.run(req).await;
    attach_security_headers(&mut resp);
    resp
}

/// 區網手機安全配對中介層：
/// - Loopback (`127.0.0.1` / `::1`) 直接放行；
/// - 區網裝置必須透過 `?pair=<token>` 取得 `HttpOnly` Cookie 或附帶合法 Header。
pub(super) async fn lan_pair_auth_middleware(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if addr.ip().is_loopback() {
        return next.run(req).await;
    }

    let path = req.uri().path().to_string();
    // 允許 PWA manifest 與圖示讀取以支援瀏覽器加入主畫面
    if path == "/manifest.webmanifest" || path == "/icon.svg" || path == "/sw.js" {
        return next.run(req).await;
    }

    // AI 助手（MCP / REST Tool API）若攜帶正確 AI 安全金鑰亦允許連線
    if matches!(
        path.as_str(),
        "/api/ai/mcp" | "/api/ai/tools" | "/api/ai/call"
    ) {
        let expected_ai_token = state
            .current_store()
            .await
            .get_settings()
            .map(|s| s.ai_api_token)
            .unwrap_or_default();
        if !expected_ai_token.is_empty() {
            let bearer_ok = req
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .is_some_and(|v| constant_time_eq(v.trim(), &expected_ai_token));
            let header_ai_ok = req
                .headers()
                .get("x-hereon-ai-token")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| constant_time_eq(v.trim(), &expected_ai_token));
            if bearer_ok || header_ai_ok {
                return next.run(req).await;
            }
        }
    }

    let current_token = state.pair_token.read().await.clone();

    // 檢查網址是否帶有 ?pair=<token>
    if let Some(query) = req.uri().query() {
        for pair in query.split('&') {
            if let Some(val) = pair.strip_prefix("pair=")
                && constant_time_eq(val, &current_token)
            {
                let mut resp = Redirect::to("/").into_response();
                let cookie = format!("hereon_pair={current_token}; Path=/; HttpOnly; SameSite=Lax");
                if let Ok(hv) = HeaderValue::from_str(&cookie) {
                    resp.headers_mut().insert(header::SET_COOKIE, hv);
                }
                return resp;
            }
        }
    }

    // 檢查 Cookie 或自訂標頭
    let header_ok = req
        .headers()
        .get("x-hereon-token")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| constant_time_eq(v, &current_token));

    let expected_cookie = format!("hereon_pair={current_token}");
    let cookie_ok = req
        .headers()
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|cookies| {
            cookies
                .split(';')
                .any(|c| constant_time_eq(c.trim(), &expected_cookie))
        });

    if header_ok || cookie_ok {
        return next.run(req).await;
    }

    (
        StatusCode::UNAUTHORIZED,
        "未通過區網配對驗證：請在電腦版 HereOn 設定頁掃描手機專屬配對 QR Code 開啟。",
    )
        .into_response()
}
