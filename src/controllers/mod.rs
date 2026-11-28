pub mod api;
pub mod auth;
pub mod bugs;
pub mod columns;
pub mod config;
pub mod custom_fields;
pub mod filters;
pub mod jira;
pub mod manage;
pub mod planning;
pub mod prefs;
pub mod proj_doc;
pub mod projects;
pub mod rss;
pub mod tags;
pub mod users;

use crate::auth::AuthContext;
use crate::db::Db;
use axum::response::{IntoResponse, Redirect};
use axum::routing::get;
use axum::Router;

pub fn parse_bool(opt: Option<&str>) -> bool {
    match opt {
        Some(v) => {
            let v = v.trim().to_ascii_lowercase();
            v == "1" || v == "true" || v == "on" || v == "yes"
        }
        None => false,
    }
}

pub fn sanitize_error_message(s: &str) -> String {
    let single_line = s.replace(['\r', '\n', '\t'], " ");
    let trimmed = single_line.trim();
    if trimmed.chars().count() > 120 {
        format!("{}...", trimmed.chars().take(117).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

pub use crate::models::url_encode;

pub async fn root_handler(ctx: AuthContext) -> impl IntoResponse {
    if ctx.user.access_level >= 70 {
        Redirect::to("/manage_proj_page")
    } else {
        Redirect::to("/account_page")
    }
}

fn static_asset_response<T: IntoResponse>(
    content_type: &'static str,
    body: T,
) -> axum::response::Response {
    (
        [
            (axum::http::header::CONTENT_TYPE, content_type),
            (axum::http::header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        body,
    )
        .into_response()
}

async fn favicon_handler() -> impl IntoResponse {
    static_asset_response(
        "image/x-icon",
        include_bytes!("../../assets/favicon.ico").as_slice(),
    )
}

async fn logo_handler() -> impl IntoResponse {
    static_asset_response(
        "image/png",
        include_bytes!("../../assets/mantis_logo_notext.png").as_slice(),
    )
}

async fn full_logo_handler() -> impl IntoResponse {
    static_asset_response(
        "image/png",
        include_bytes!("../../assets/mantis_logo.png").as_slice(),
    )
}

async fn tailwind_css_handler() -> impl IntoResponse {
    static_asset_response(
        "text/css; charset=utf-8",
        include_str!("../../assets/css/tailwind.css"),
    )
}

async fn font_awesome_css_handler() -> impl IntoResponse {
    static_asset_response(
        "text/css; charset=utf-8",
        include_str!("../../assets/css/font-awesome.min.css"),
    )
}

async fn mantis_js_handler() -> impl IntoResponse {
    static_asset_response(
        "application/javascript; charset=utf-8",
        include_str!("../../assets/js/mantis.js"),
    )
}

async fn mantis_init_js_handler() -> impl IntoResponse {
    static_asset_response(
        "application/javascript; charset=utf-8",
        include_str!("../../assets/js/mantis-init.js"),
    )
}

async fn fontawesome_woff2_handler() -> impl IntoResponse {
    static_asset_response(
        "font/woff2",
        include_bytes!("../../assets/fonts/fontawesome-webfont.woff2").as_slice(),
    )
}

async fn fontawesome_woff_handler() -> impl IntoResponse {
    static_asset_response(
        "font/woff",
        include_bytes!("../../assets/fonts/fontawesome-webfont.woff").as_slice(),
    )
}

fn extract_url_authority(url_str: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url_str.trim()).ok()?;
    let host = parsed.host_str()?;
    Some(match parsed.port() {
        Some(port) => format!("{}:{}", host, port),
        None => host.to_string(),
    })
}

fn host_matches_url(host_header: &str, url_str: &str) -> bool {
    let Some(authority) = extract_url_authority(url_str) else {
        return false;
    };
    authority.eq_ignore_ascii_case(host_header.trim())
}

fn csrf_forbidden(msg: &'static str) -> axum::response::Response {
    (
        axum::http::StatusCode::FORBIDDEN,
        axum::Json(serde_json::json!({ "error": msg })),
    )
        .into_response()
}

pub async fn security_headers_middleware(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::X_FRAME_OPTIONS,
        axum::http::HeaderValue::from_static("SAMEORIGIN"),
    );
    headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        axum::http::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        axum::http::header::REFERRER_POLICY,
        axum::http::HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        axum::http::header::CONTENT_SECURITY_POLICY,
        axum::http::HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; form-action 'self'; frame-ancestors 'self'; base-uri 'self'",
        ),
    );
    if crate::models::env_flag_enabled("MANTIS_COOKIE_SECURE") {
        headers.insert(
            axum::http::header::STRICT_TRANSPORT_SECURITY,
            axum::http::HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    response
}

pub async fn csrf_protection_middleware(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let method = request.method();
    let is_state_changing = matches!(
        *method,
        axum::http::Method::POST
            | axum::http::Method::PUT
            | axum::http::Method::PATCH
            | axum::http::Method::DELETE
    );
    if !is_state_changing {
        return next.run(request).await;
    }

    let path = request.uri().path();
    if path.starts_with("/api/rest/") || path == "/mcp" || path.starts_with("/mcp/") {
        return next.run(request).await;
    }

    let headers = request.headers();

    // Check 1: Fetch Metadata Sec-Fetch-Site
    if let Some(sec_fetch_site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        let sfs = sec_fetch_site.trim().to_ascii_lowercase();
        if sfs != "same-origin" && sfs != "none" {
            return csrf_forbidden("CSRF validation failed: cross-site request rejected");
        }
    }

    let host_hdr = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get(axum::http::header::HOST)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim())
        })
        .or_else(|| request.uri().authority().map(|a| a.as_str()));

    let public_origin = std::env::var("MANTIS_PUBLIC_ORIGIN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // Check 2: Origin header
    if let Some(origin_val) = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
    {
        let trimmed_origin = origin_val.trim();
        if trimmed_origin.eq_ignore_ascii_case("null") {
            return csrf_forbidden("CSRF validation failed: null Origin rejected");
        }
        let matches_host = host_hdr
            .map(|host| host_matches_url(host, trimmed_origin))
            .unwrap_or(false);
        let matches_public = public_origin
            .as_deref()
            .map(|po| {
                if let (Ok(u1), Ok(u2)) =
                    (reqwest::Url::parse(po), reqwest::Url::parse(trimmed_origin))
                {
                    u1.scheme().eq_ignore_ascii_case(u2.scheme())
                        && u1
                            .host_str()
                            .unwrap_or("")
                            .eq_ignore_ascii_case(u2.host_str().unwrap_or(""))
                        && u1.port_or_known_default() == u2.port_or_known_default()
                } else if let (Some(a1), Some(a2)) = (
                    extract_url_authority(po),
                    extract_url_authority(trimmed_origin),
                ) {
                    a1.eq_ignore_ascii_case(&a2)
                } else {
                    trimmed_origin.eq_ignore_ascii_case(po)
                }
            })
            .unwrap_or(false);

        if !matches_host && !matches_public {
            return csrf_forbidden("CSRF validation failed: Origin mismatch");
        }
    } else if let Some(referer_val) = headers
        .get(axum::http::header::REFERER)
        .and_then(|v| v.to_str().ok())
    {
        // Check 3: Referer fallback when Origin is absent
        let matches_host = host_hdr
            .map(|host| host_matches_url(host, referer_val.trim()))
            .unwrap_or(false);
        let matches_public = public_origin
            .as_deref()
            .map(|po| {
                if let (Ok(u1), Ok(u2)) = (
                    reqwest::Url::parse(po),
                    reqwest::Url::parse(referer_val.trim()),
                ) {
                    u1.scheme().eq_ignore_ascii_case(u2.scheme())
                        && u1
                            .host_str()
                            .unwrap_or("")
                            .eq_ignore_ascii_case(u2.host_str().unwrap_or(""))
                        && u1.port_or_known_default() == u2.port_or_known_default()
                } else if let (Some(a1), Some(a2)) = (
                    extract_url_authority(po),
                    extract_url_authority(referer_val.trim()),
                ) {
                    a1.eq_ignore_ascii_case(&a2)
                } else {
                    false
                }
            })
            .unwrap_or(false);

        if !matches_host && !matches_public {
            return csrf_forbidden("CSRF validation failed: Referer mismatch");
        }
    }

    // Check 4: If X-CSRF-Token header is provided (e.g. from AJAX/fetch requests), validate it
    if let Some(token_hdr) = headers.get("x-csrf-token").and_then(|v| v.to_str().ok()) {
        let cookies = crate::auth::parse_cookies(headers);
        let session_cookie = cookies
            .get("MANTIS_STRING_COOKIE")
            .map(|s| s.as_str())
            .filter(|s| !s.is_empty());

        match session_cookie {
            Some(cookie_str) if crate::auth::verify_csrf_token(cookie_str, token_hdr) => {}
            _ => return csrf_forbidden("CSRF validation failed: invalid X-CSRF-Token"),
        }
    }

    next.run(request).await
}

pub async fn admin_reauth_middleware(
    axum::extract::State(db): axum::extract::State<Db>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = request.uri().path();
    let is_admin_path = path.starts_with("/manage_") || path.starts_with("/adm_");
    if is_admin_path && crate::auth::is_admin_reauth_enabled(&db) {
        let cookies = crate::auth::parse_cookies(request.headers());
        if let Some(cookie_str) = cookies
            .get("MANTIS_STRING_COOKIE")
            .filter(|s| !s.is_empty())
        {
            if let Ok(Some(user)) = db.get_user_by_cookie(cookie_str) {
                if user.enabled == 1 && !crate::auth::is_session_expired(&user) {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs() as i64;
                    let last_reauth = db.get_user_reauth_at(user.id).unwrap_or(0);
                    if now.saturating_sub(last_reauth) > 300 {
                        if request.method() != axum::http::Method::GET
                            && request.method() != axum::http::Method::HEAD
                        {
                            return (
                                axum::http::StatusCode::FORBIDDEN,
                                "Administrative re-authentication required. Please reload the page to re-authenticate.",
                            )
                                .into_response();
                        }
                        let return_target = request
                            .uri()
                            .path_and_query()
                            .map(|pq| pq.as_str())
                            .unwrap_or(path);
                        let redirect_url =
                            format!("/login_reauth_page?return={}", url_encode(return_target));
                        return Redirect::to(&redirect_url).into_response();
                    }
                }
            }
        }
    }
    next.run(request).await
}

pub async fn maintenance_mode_middleware(
    axum::extract::State(db): axum::extract::State<Db>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if !db.is_maintenance_mode_enabled() {
        return next.run(request).await;
    }

    let path = request.uri().path().to_string();
    let is_allowed_path = path == "/login"
        || path == "/login_page"
        || path == "/logout"
        || path == "/favicon.ico"
        || path.starts_with("/assets/")
        || path.starts_with("/fonts/")
        || path.starts_with("/images/");

    if is_allowed_path {
        return next.run(request).await;
    }

    let cookies = crate::auth::parse_cookies(request.headers());
    let is_admin = cookies
        .get("MANTIS_STRING_COOKIE")
        .filter(|s| !s.is_empty())
        .and_then(|c| db.get_user_by_cookie(c).ok().flatten())
        .map(|u| {
            u.enabled == 1
                && u.access_level >= crate::models::ACCESS_ADMINISTRATOR
                && !crate::auth::is_session_expired(&u)
        })
        .unwrap_or(false);

    if is_admin {
        return next.run(request).await;
    }

    let msg = db.get_maintenance_message();
    if path.starts_with("/api/rest/") || path == "/mcp" || path.starts_with("/mcp/") {
        return (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(serde_json::json!({ "error": msg })),
        )
            .into_response();
    }

    let escaped_msg = crate::views::html_escape(&msg);
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Maintenance - MantisBT</title>
    <link rel="stylesheet" href="/assets/tailwind.css">
</head>
<body class="login-layout">
    <div class="login-container">
        <div class="login-box">
            <div class="login-header">Scheduled Maintenance</div>
            <p class="text-sm text-gray-700 mb-4">{}</p>
            <div class="login-toolbar"><a href="/login">Administrator Login</a></div>
        </div>
    </div>
</body>
</html>"#,
        escaped_msg
    );
    (
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        axum::response::Html(html),
    )
        .into_response()
}

pub fn router() -> Router<Db> {
    Router::new()
        .route("/", get(root_handler))
        .route("/favicon.ico", get(favicon_handler))
        .route("/images/mantis_logo.png", get(logo_handler))
        .route("/assets/tailwind.css", get(tailwind_css_handler))
        .route(
            "/assets/font-awesome.min.css",
            get(font_awesome_css_handler),
        )
        .route("/assets/mantis.js", get(mantis_js_handler))
        .route("/assets/mantis-init.js", get(mantis_init_js_handler))
        .route("/assets/mantis_logo.png", get(full_logo_handler))
        .route(
            "/fonts/fontawesome-webfont.woff2",
            get(fontawesome_woff2_handler),
        )
        .route(
            "/fonts/fontawesome-webfont.woff",
            get(fontawesome_woff_handler),
        )
        .merge(auth::router())
        .merge(manage::router())
        .merge(users::router())
        .merge(projects::router())
        .merge(bugs::router())
        .merge(tags::router())
        .merge(custom_fields::router())
        .merge(filters::router())
        .merge(columns::router())
        .merge(config::router())
        .merge(prefs::router())
        .merge(proj_doc::router())
        .merge(planning::router())
        .merge(rss::router())
        .merge(api::router())
        .merge(jira::router())
        .layer(axum::middleware::from_fn(csrf_protection_middleware))
}

pub fn build_router(db: Db) -> Router {
    let mcp_router = crate::mcp::router(db.clone(), crate::mcp::SessionManager::new());
    router()
        .layer(axum::middleware::from_fn_with_state(
            db.clone(),
            admin_reauth_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            db.clone(),
            maintenance_mode_middleware,
        ))
        .with_state(db)
        .merge(mcp_router)
        .layer(axum::middleware::from_fn(security_headers_middleware))
}

#[cfg(test)]
#[path = "controllers_test.rs"]
mod tests;
