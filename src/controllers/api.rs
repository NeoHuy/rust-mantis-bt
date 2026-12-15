pub(super) use issue_files::{decode_base64, encode_base64};
mod common;
mod issue_extras;
mod issue_files;
mod issues;

#[cfg(test)]
use common::{enum_obj, IdNameRef};
#[cfg(test)]
use issue_extras::{rest_add_issue_note, RestAddNotePayload};
#[cfg(test)]
use issues::{rest_update_issue, IssuesListQuery, RestCreateIssuePayload, RestPatchIssuePayload};

use crate::auth::{make_cookie_header_with_path, parse_cookies, ApiAuth, AuthContext};
use crate::controllers::parse_bool;
use crate::db::Db;
use crate::models::AccessLevel;
use crate::views;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::header::{HeaderMap, SET_COOKIE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post};
use axum::Json;
use axum::Router;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, Default)]
pub struct FlashQuery {
    pub msg: Option<String>,
    pub err: Option<String>,
}

fn forbidden_html(ctx: &AuthContext, msg: &str) -> Response {
    let body = format!(
        r#"<div class="flash-error">Access Denied: {}</div>"#,
        views::html_escape(msg)
    );
    (
        StatusCode::FORBIDDEN,
        views::layout::render_layout("Access Denied", ctx, None, &body),
    )
        .into_response()
}

// ─── Web UI: API Tokens & Plugin Management ─────────────────────────────────

pub async fn api_tokens_page(
    headers: HeaderMap,
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<FlashQuery>,
) -> Response {
    if ctx.user.access_level < 25 {
        return forbidden_html(
            &ctx,
            "Reporter (25) or higher access level required to manage API tokens",
        );
    }

    let tokens = db.list_api_tokens(ctx.user.id).unwrap_or_default();
    let all_tokens = if ctx.user.access_level >= 90 {
        db.list_all_api_tokens().unwrap_or_default()
    } else {
        Vec::new()
    };

    let cookies = parse_cookies(&headers);
    let flash_token = cookies
        .get("MANTIS_FLASH_TOKEN")
        .filter(|t| !t.is_empty())
        .cloned();

    let mut res = views::api::render_api_tokens_page(
        &ctx,
        &tokens,
        &all_tokens,
        flash_token.as_deref(),
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response();

    res.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, private"),
    );

    if flash_token.is_some() {
        let clear_flash = make_cookie_header_with_path(
            "MANTIS_FLASH_TOKEN",
            "",
            "/api_tokens_page",
            true,
            Some(0),
        );
        if let Ok(hv) = HeaderValue::from_str(&clear_flash) {
            res.headers_mut().append(SET_COOKIE, hv);
        }
    }

    res
}

#[derive(Deserialize)]
pub struct ApiTokenCreateForm {
    pub name: String,
    #[serde(default)]
    pub scope: Option<String>,
}

pub async fn api_token_create(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<ApiTokenCreateForm>,
) -> Response {
    if ctx.user.access_level < 25 {
        return forbidden_html(
            &ctx,
            "Reporter (25) or higher access level required to create API tokens",
        );
    }

    let scope = match form.scope.as_deref().map(str::trim) {
        None | Some("") => "api".to_string(),
        Some(s) => s.to_ascii_lowercase(),
    };

    match db.create_api_token_with_scope(ctx.user.id, &form.name, &scope) {
        Ok((_id, raw_token)) => {
            let mut res = Redirect::to("/api_tokens_page?msg=Token+created").into_response();
            let flash_cookie = make_cookie_header_with_path(
                "MANTIS_FLASH_TOKEN",
                &raw_token,
                "/api_tokens_page",
                true,
                Some(60),
            );
            if let Ok(hv) = HeaderValue::from_str(&flash_cookie) {
                res.headers_mut().append(SET_COOKIE, hv);
            }
            res
        }
        Err(e) => Redirect::to(&format!(
            "/api_tokens_page?err={}",
            crate::controllers::url_encode(&crate::controllers::sanitize_error_message(&e))
        ))
        .into_response(),
    }
}

pub async fn api_token_revoke(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
) -> Response {
    if ctx.user.access_level >= 90 {
        let _ = db.revoke_api_token_by_id(id);
    } else {
        let _ = db.revoke_api_token(id, ctx.user.id);
    }
    Redirect::to("/api_tokens_page?msg=Token+revoked").into_response()
}

pub async fn manage_plugin_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<FlashQuery>,
) -> Response {
    if ctx.user.access_level < 90 {
        return forbidden_html(&ctx, "Administrator access required to manage plugins.");
    }

    let plugins = db.list_plugins().unwrap_or_default();
    let audit_count = db
        .get_config("plugin_event_audit_count", 0, 0)
        .ok()
        .flatten()
        .unwrap_or_else(|| "0".to_string());

    views::api::render_manage_plugin_page(
        &ctx,
        &plugins,
        &audit_count,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

#[derive(Deserialize)]
pub struct PluginToggleForm {
    pub enabled: Option<String>,
}

pub async fn manage_plugin_toggle(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(basename): Path<String>,
    axum::Form(form): axum::Form<PluginToggleForm>,
) -> Response {
    if ctx.user.access_level < crate::models::ACCESS_ADMINISTRATOR {
        return forbidden_html(&ctx, "Administrator access required.");
    }
    let enabled = parse_bool(form.enabled.as_deref());
    match db.set_plugin_enabled_admin(&basename, enabled) {
        Ok(()) => Redirect::to("/manage_plugin_page?msg=Plugin+updated").into_response(),
        Err(e) => Redirect::to(&format!(
            "/manage_plugin_page?err={}",
            crate::models::url_encode(&crate::controllers::sanitize_error_message(&e))
        ))
        .into_response(),
    }
}

// ─── MantisBT-Compatible JSON REST API (`/api/rest/...`) ────────────────────

pub async fn rest_users_me(State(db): State<Db>, auth: ApiAuth) -> Response {
    let u = &auth.user;
    let role_name = AccessLevel::from_i32(u.access_level)
        .map(|a| a.as_str())
        .unwrap_or("viewer");
    Json(json!({
        "language":"english",
        "timezone":db.get_effective_user_pref(u.id,0).timezone,
        "created_at":common::iso_timestamp(u.date_created),
        "projects":db.list_visible_projects(u).unwrap_or_default().into_iter().map(|(p,_)|json!({"id":p.id,"name":p.name})).collect::<Vec<_>>(),
        "id": u.id,
        "name": u.username,
        "real_name": u.realname,
        "email": u.email,
        "enabled": u.enabled != 0,
        "protected": u.protected != 0,
        "access_level": common::enum_obj(u.access_level, role_name)
    }))
    .into_response()
}

fn project_json(db: &Db, p: &crate::models::Project, level: i32) -> Value {
    let mut value = super::rest_resources::serialize_project(db, p);
    value["access_level"] = common::enum_obj(
        level,
        AccessLevel::from_i32(level)
            .map(|a| a.as_str())
            .unwrap_or("viewer"),
    );
    let fields: Vec<_> = db
        .list_custom_fields_for_project(p.id)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| level >= f.access_level_r)
        .map(|f| json!({"id":f.id,"name":f.name,"type":f.field_type}))
        .collect();
    value["custom_fields"] = Value::Array(fields);
    value
}

pub async fn rest_list_projects(State(db): State<Db>, auth: ApiAuth) -> Response {
    let visible = db.list_visible_projects(&auth.user).unwrap_or_default();
    let mut projects_json = Vec::new();
    for (p, _depth) in visible {
        let level = db
            .effective_access_level(&auth.user, p.id)
            .unwrap_or_default();
        if level >= 10 {
            projects_json.push(project_json(&db, &p, level));
        }
    }

    Json(json!({ "projects": projects_json })).into_response()
}

pub async fn rest_get_project(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    let eff = db.effective_access_level(&auth.user, id).unwrap_or(0);
    if eff < 10 {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "message": format!("Project {} not found", id) })),
        )
            .into_response();
    }
    let p = match db.get_project_by_id(id) {
        Ok(Some(proj)) => proj,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "message": format!("Project {} not found", id) })),
            )
                .into_response()
        }
    };
    Json(json!({"projects":[project_json(&db,&p,eff)]})).into_response()
}

async fn account_manage_api_tokens_redirect() -> Redirect {
    Redirect::to("/api_tokens_page")
}

pub fn router() -> Router<Db> {
    let upload_limit = issue_files::upload_body_limit();

    Router::new()
        .route("/api_tokens_page", get(api_tokens_page))
        .route(
            "/account_manage_api_tokens_page",
            get(account_manage_api_tokens_redirect),
        )
        .route("/api_token_create", post(api_token_create))
        .route("/api_token_revoke/:id", post(api_token_revoke))
        .route("/manage_plugin_page", get(manage_plugin_page))
        .route(
            "/manage_plugin_toggle/:basename",
            post(manage_plugin_toggle),
        )
        .route("/api/rest/users/me", get(rest_users_me))
        .route("/api/rest/projects", get(rest_list_projects))
        .route("/api/rest/projects/:id", get(rest_get_project))
        .route(
            "/api/rest/issues",
            get(issues::rest_list_issues)
                .merge(post(issues::rest_create_issue).layer(DefaultBodyLimit::max(upload_limit))),
        )
        .route(
            "/api/rest/issues/:id",
            get(issues::rest_get_issue)
                .patch(issues::rest_update_issue)
                .delete(issues::rest_delete_issue),
        )
        .route(
            "/api/rest/issues/:id/notes",
            get(issue_extras::rest_list_issue_notes).post(issue_extras::rest_add_issue_note),
        )
        .route(
            "/api/rest/issues/:id/notes/:note_id",
            delete(issue_extras::rest_delete_issue_note)
                .patch(issue_extras::rest_update_issue_note),
        )
        .route(
            "/api/rest/issues/:id/files",
            get(issue_files::rest_list_issue_files).merge(
                post(issue_files::rest_add_issue_files).layer(DefaultBodyLimit::max(upload_limit)),
            ),
        )
        .route(
            "/api/rest/issues/:id/files/:file_id",
            get(issue_files::rest_get_issue_file).delete(issue_files::rest_delete_issue_file),
        )
        .route(
            "/api/rest/issues/:id/tags",
            get(issue_extras::rest_list_issue_tags).post(issue_extras::rest_attach_issue_tags),
        )
        .route(
            "/api/rest/issues/:id/tags/:tag_id",
            delete(issue_extras::rest_detach_issue_tag),
        )
        .route(
            "/api/rest/issues/:id/monitors",
            get(issue_extras::rest_list_issue_monitors).post(issue_extras::rest_add_issue_monitors),
        )
        .route(
            "/api/rest/issues/:id/monitors/:user_id",
            delete(issue_extras::rest_remove_issue_monitor_user),
        )
        .route(
            "/api/rest/issues/:id/relationships",
            get(issue_extras::rest_list_issue_relationships)
                .post(issue_extras::rest_add_issue_relationship),
        )
        .route(
            "/api/rest/issues/:id/relationships/:rel_id",
            delete(issue_extras::rest_delete_issue_relationship),
        )
}

#[cfg(test)]
#[path = "api_test.rs"]
mod tests;
