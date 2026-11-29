use crate::auth::AuthContext;
use crate::controllers::parse_bool;
use crate::db::Db;
use crate::views;
use axum::extract::{Form, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;

fn require_admin(ctx: &AuthContext) -> Option<Response> {
    if ctx.user.access_level < 90 {
        Some(views::render_access_denied_page(ctx))
    } else {
        None
    }
}

#[derive(Deserialize)]
pub struct ManageUserQuery {
    pub search: Option<String>,
    pub filter_enabled: Option<String>,
    pub prefix: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateUserForm {
    pub username: String,
    pub realname: Option<String>,
    pub email: Option<String>,
    pub password: String,
    pub access_level: i32,
    pub enabled: Option<String>,
    pub protected: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateUserForm {
    pub realname: Option<String>,
    pub email: Option<String>,
    pub password: Option<String>,
    pub access_level: i32,
    pub enabled: Option<String>,
    pub protected: Option<String>,
}

pub fn router() -> Router<Db> {
    Router::new()
        .route("/manage_user_page", get(manage_user_page))
        .route("/manage_user_create_page", get(manage_user_create_page))
        .route("/manage_user_create", post(manage_user_create))
        .route("/manage_user_edit_page/:id", get(manage_user_edit_page))
        .route("/manage_user_update/:id", post(manage_user_update))
        .route("/manage_user_delete/:id", post(manage_user_delete))
        .route(
            "/manage_user_impersonate/:id",
            post(manage_user_impersonate),
        )
        .route("/stop_impersonate", post(stop_impersonate))
        .route(
            "/manage_user_prune",
            get(manage_user_prune_page).post(manage_user_prune_submit),
        )
        .route("/manage_user_proj_add/:id", post(manage_user_proj_add))
        .route(
            "/manage_user_proj_remove/:id/:project_id",
            post(manage_user_proj_remove),
        )
}

/// Normalizes a user-initial filter query parameter to `""` (All), `"0-9"` (any digit,
/// matching the `0-9` quick-filter button), or a single uppercase ASCII letter `"A"`–`"Z"`.
pub fn normalize_user_prefix(raw: Option<&str>) -> String {
    let trimmed = raw.map(|s| s.trim()).unwrap_or("");
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return String::new();
    }
    if trimmed == "0-9" {
        return "0-9".to_string();
    }
    if let Some(ch) = trimmed.chars().next() {
        if ch.is_ascii_alphabetic() {
            return ch.to_ascii_uppercase().to_string();
        }
        if ch.is_ascii_digit() {
            return "0-9".to_string();
        }
    }
    String::new()
}

pub async fn manage_user_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(query): Query<ManageUserQuery>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }

    let search_trimmed = query.search.as_deref().filter(|s| !s.trim().is_empty());
    let enabled_only = query.filter_enabled.is_some();
    let normalized_prefix = normalize_user_prefix(query.prefix.as_deref());
    let prefix_arg = if normalized_prefix.is_empty() {
        None
    } else {
        Some(normalized_prefix.as_str())
    };
    let users = match db.list_users_filtered(search_trimmed, enabled_only, prefix_arg) {
        Ok(list) => list,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                views::render_error_page(
                    &ctx,
                    "Error",
                    Some(&e.to_string()),
                    "<p>Error loading users.</p>",
                ),
            )
                .into_response();
        }
    };

    views::users::render_manage_users_page_with_prefix(
        &ctx,
        &users,
        query.search.as_deref().unwrap_or(""),
        enabled_only,
        &normalized_prefix,
    )
    .into_response()
}

pub async fn manage_user_create_page(ctx: AuthContext) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }

    views::users::render_user_create_page(&ctx).into_response()
}

pub async fn manage_user_create(
    State(db): State<Db>,
    ctx: AuthContext,
    Form(form): Form<CreateUserForm>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }

    let enabled = parse_bool(form.enabled.as_deref());
    let protected = parse_bool(form.protected.as_deref());

    let db_create = db.clone();
    let username = form.username.clone();
    let realname = form.realname.clone().unwrap_or_default();
    let email = form.email.clone().unwrap_or_default();
    let password = form.password.clone();
    let access_level = form.access_level;

    let create_res = tokio::task::spawn_blocking(move || {
        db_create.create_user(
            &username,
            &realname,
            &email,
            &password,
            access_level,
            enabled,
            protected,
        )
    })
    .await
    .unwrap_or_else(|_| Err("Create user task failed".to_string()));

    match create_res {
        Ok(_) => Redirect::to("/manage_user_page").into_response(),
        Err(e) => views::users::render_user_create_error(&ctx, &e).into_response(),
    }
}

pub async fn manage_user_edit_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }

    let target_user = match db.get_user_by_id(id) {
        Ok(Some(u)) => u,
        Ok(None) => return views::render_not_found_page(&ctx, "User not found"),
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                views::render_error_page(
                    &ctx,
                    "Error",
                    Some(&e.to_string()),
                    "<p>Error loading user.</p>",
                ),
            )
                .into_response();
        }
    };

    let mut html = views::users::render_user_edit_page(&ctx, &target_user);
    let memberships = db.list_user_project_memberships(id).unwrap_or_default();
    let all_projects = db.list_all_projects().unwrap_or_default();
    let extra = views::users::render_user_edit_extra_sections(
        &ctx,
        &target_user,
        &memberships,
        &all_projects,
    );
    if let Some(pos) = html.0.rfind("<!-- /.page-container -->") {
        html.0.insert_str(pos, &extra);
    }
    html.into_response()
}

pub async fn manage_user_update(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
    Form(form): Form<UpdateUserForm>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }

    let enabled = parse_bool(form.enabled.as_deref());
    let protected = parse_bool(form.protected.as_deref());
    let password = form.password.clone().filter(|p| !p.trim().is_empty());

    let db_update = db.clone();
    let realname = form.realname.clone().unwrap_or_default();
    let email = form.email.clone().unwrap_or_default();
    let access_level = form.access_level;

    let update_res = tokio::task::spawn_blocking(move || {
        db_update.update_user(
            id,
            &realname,
            &email,
            password.as_deref(),
            access_level,
            enabled,
            protected,
        )
    })
    .await
    .unwrap_or_else(|_| Err("Update user task failed".to_string()));

    match update_res {
        Ok(_) => Redirect::to("/manage_user_page").into_response(),
        Err(e) => views::users::render_user_update_error(&ctx, id, &e).into_response(),
    }
}

pub async fn manage_user_delete(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }

    match db.delete_user(id) {
        Ok(_) => Redirect::to("/manage_user_page").into_response(),
        Err(e) => views::users::render_user_delete_error(&ctx, &e).into_response(),
    }
}

#[derive(Deserialize, Default)]
pub struct PruneQuery {
    pub days: Option<i64>,
    pub msg: Option<String>,
    pub err: Option<String>,
}

#[derive(Deserialize)]
pub struct PruneForm {
    pub days: Option<i64>,
}

#[derive(Deserialize)]
pub struct UserProjAssignForm {
    pub project_id: i64,
    pub access_level: i32,
}

pub async fn manage_user_impersonate(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }
    if ctx.impersonator.is_some() {
        return (
            StatusCode::BAD_REQUEST,
            views::render_error_page(
                &ctx,
                "Impersonation Error",
                Some("Nested impersonation is not allowed."),
                "<p>Stop current impersonation before impersonating another user.</p>",
            ),
        )
            .into_response();
    }
    if id == ctx.user.id {
        return (
            StatusCode::BAD_REQUEST,
            views::render_error_page(
                &ctx,
                "Impersonation Error",
                Some("Cannot impersonate yourself."),
                "<p>You cannot impersonate your own account.</p>",
            ),
        )
            .into_response();
    }
    let target = match db.get_user_by_id(id) {
        Ok(Some(u)) => u,
        _ => return views::render_not_found_page(&ctx, "User not found"),
    };
    if target.enabled == 0 {
        return (
            StatusCode::BAD_REQUEST,
            views::render_error_page(
                &ctx,
                "Impersonation Error",
                Some("Cannot impersonate a disabled account."),
                "<p>The target account is disabled.</p>",
            ),
        )
            .into_response();
    }
    if target.access_level >= 90 && target.protected == 1 {
        return views::render_access_denied_page(&ctx);
    }

    let _ = db.touch_last_visit(target.id);
    let ttl = crate::auth::session_ttl_secs();
    let imp_token =
        match db.create_user_token(ctx.user.id, "impersonation", &target.id.to_string(), ttl) {
            Ok(t) => t,
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    views::render_error_page(
                        &ctx,
                        "Impersonation Error",
                        Some(&e.to_string()),
                        "<p>Failed to create impersonation session.</p>",
                    ),
                )
                    .into_response();
            }
        };

    let mut res = Redirect::to("/my_view_page").into_response();
    let imp_cookie =
        crate::auth::make_cookie_header("MANTIS_IMPERSONATOR_COOKIE", &imp_token, true, Some(ttl));
    let target_cookie = crate::auth::make_cookie_header(
        "MANTIS_STRING_COOKIE",
        &target.cookie_string,
        true,
        Some(ttl),
    );
    if let Ok(hv) = axum::http::HeaderValue::from_str(&imp_cookie) {
        res.headers_mut().append(axum::http::header::SET_COOKIE, hv);
    }
    if let Ok(hv) = axum::http::HeaderValue::from_str(&target_cookie) {
        res.headers_mut().append(axum::http::header::SET_COOKIE, hv);
    }
    res
}

pub async fn stop_impersonate(
    State(db): State<Db>,
    ctx: AuthContext,
    headers: axum::http::HeaderMap,
) -> Response {
    let cookies = crate::auth::parse_cookies(&headers);
    let imp_token = cookies
        .get("MANTIS_IMPERSONATOR_COOKIE")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    let mut res = Redirect::to("/manage_user_page").into_response();
    if let Some(tok_str) = imp_token {
        if let Ok(Some(tok)) = db.consume_user_token(tok_str, "impersonation") {
            let target_id: i64 = tok.payload.trim().parse().unwrap_or(0);
            if target_id == ctx.user.id {
                if let Ok(Some(admin)) = db.get_user_by_id(tok.user_id) {
                    if admin.enabled == 1 && admin.access_level >= 90 {
                        let restore = crate::auth::make_cookie_header(
                            "MANTIS_STRING_COOKIE",
                            &admin.cookie_string,
                            true,
                            Some(crate::auth::session_ttl_secs()),
                        );
                        if let Ok(hv) = axum::http::HeaderValue::from_str(&restore) {
                            res.headers_mut().append(axum::http::header::SET_COOKIE, hv);
                        }
                    }
                }
            }
        }
    }
    let clear_imp =
        crate::auth::make_cookie_header("MANTIS_IMPERSONATOR_COOKIE", "", true, Some(0));
    if let Ok(hv) = axum::http::HeaderValue::from_str(&clear_imp) {
        res.headers_mut().append(axum::http::header::SET_COOKIE, hv);
    }
    res
}

pub async fn manage_user_prune_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<PruneQuery>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }
    let days = q.days.unwrap_or(7).clamp(1, 3650);
    let candidates = db.list_prunable_users(days).unwrap_or_default();
    views::users::render_user_prune_page(
        &ctx,
        &candidates,
        days,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

pub async fn manage_user_prune_submit(
    State(db): State<Db>,
    ctx: AuthContext,
    Form(form): Form<PruneForm>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }
    let days = form.days.unwrap_or(7).clamp(1, 3650);
    match db.prune_unused_users(days) {
        Ok(count) => Redirect::to(&format!(
            "/manage_user_prune?days={}&msg=Pruned+{}+unused+account(s)",
            days, count
        ))
        .into_response(),
        Err(e) => Redirect::to(&format!(
            "/manage_user_prune?days={}&err={}",
            days,
            crate::controllers::url_encode(&crate::controllers::sanitize_error_message(
                &e.to_string()
            ))
        ))
        .into_response(),
    }
}

pub async fn manage_user_proj_add(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
    Form(form): Form<UserProjAssignForm>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }
    if crate::models::ALL_ACCESS_LEVELS
        .iter()
        .any(|&(lvl, _)| lvl == form.access_level)
    {
        let _ = db.set_project_user(form.project_id, id, form.access_level);
    }
    Redirect::to(&format!("/manage_user_edit_page/{}", id)).into_response()
}

pub async fn manage_user_proj_remove(
    State(db): State<Db>,
    ctx: AuthContext,
    Path((id, project_id)): Path<(i64, i64)>,
) -> Response {
    if let Some(res) = require_admin(&ctx) {
        return res;
    }
    let _ = db.remove_project_user(project_id, id);
    Redirect::to(&format!("/manage_user_edit_page/{}", id)).into_response()
}

#[cfg(test)]
#[path = "users_test.rs"]
mod tests;
