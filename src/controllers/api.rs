use crate::auth::{make_cookie_header_with_path, parse_cookies, ApiAuth, AuthContext};
use crate::controllers::parse_bool;
use crate::db::Db;
use crate::models::{
    AccessLevel, BugFilter, BugPriority, BugReproducibility, BugResolution, BugSeverity, BugStatus,
    BugUpdate, ViewState,
};
use crate::views;
use axum::extract::{Path, Query, State};
use axum::http::header::{HeaderMap, SET_COOKIE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Json;
use axum::Router;
use serde::{Deserialize, Serialize};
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

fn enum_obj(id: i32, name: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "label": name
    })
}

pub async fn rest_users_me(auth: ApiAuth) -> Response {
    let u = &auth.user;
    let role_name = AccessLevel::from_i32(u.access_level)
        .map(|a| a.as_str())
        .unwrap_or("viewer");
    Json(json!({
        "id": u.id,
        "name": u.username,
        "real_name": u.realname,
        "email": u.email,
        "enabled": u.enabled != 0,
        "protected": u.protected != 0,
        "access_level": enum_obj(u.access_level, role_name)
    }))
    .into_response()
}

pub async fn rest_list_projects(State(db): State<Db>, auth: ApiAuth) -> Response {
    let visible = db.list_visible_projects(&auth.user).unwrap_or_default();
    let mut projects_json = Vec::new();
    for (p, _depth) in visible {
        let cats: Vec<Value> = db
            .list_effective_categories(p.id)
            .unwrap_or_default()
            .into_iter()
            .map(|c| json!({ "id": c.id, "name": c.name, "project_id": c.project_id }))
            .collect();
        let versions: Vec<Value> = db
            .list_versions(p.id)
            .unwrap_or_default()
            .into_iter()
            .map(|v| {
                json!({
                    "id": v.id,
                    "name": v.version,
                    "description": v.description,
                    "released": v.released != 0,
                    "obsolete": v.obsolete != 0
                })
            })
            .collect();
        let vs_name = ViewState::from_i32(p.view_state)
            .map(|v| v.as_str())
            .unwrap_or("public");
        projects_json.push(json!({
            "id": p.id,
            "name": p.name,
            "status": p.status,
            "description": p.description,
            "enabled": p.enabled != 0,
            "view_state": enum_obj(p.view_state, vs_name),
            "categories": cats,
            "versions": versions
        }));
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
    let cats: Vec<Value> = db
        .list_effective_categories(p.id)
        .unwrap_or_default()
        .into_iter()
        .map(|c| json!({ "id": c.id, "name": c.name, "project_id": c.project_id }))
        .collect();
    let versions: Vec<Value> = db
        .list_versions(p.id)
        .unwrap_or_default()
        .into_iter()
        .map(|v| {
            json!({
                "id": v.id,
                "name": v.version,
                "description": v.description,
                "released": v.released != 0,
                "obsolete": v.obsolete != 0
            })
        })
        .collect();
    let vs_name = ViewState::from_i32(p.view_state)
        .map(|v| v.as_str())
        .unwrap_or("public");

    Json(json!({
        "projects": [{
            "id": p.id,
            "name": p.name,
            "status": p.status,
            "description": p.description,
            "enabled": p.enabled != 0,
            "view_state": enum_obj(p.view_state, vs_name),
            "categories": cats,
            "versions": versions
        }]
    }))
    .into_response()
}

fn serialize_issue_json(db: &Db, bug_id: i64, user_id: i64, user_access: i32) -> Option<Value> {
    let full = db.get_bug_full(bug_id).ok().flatten()?;
    let b = &full.bug;

    let proj_name = db
        .get_project_by_id(b.project_id)
        .ok()
        .flatten()
        .map(|p| p.name)
        .unwrap_or_default();
    let cat_name = db
        .get_category_by_id(b.category_id)
        .ok()
        .flatten()
        .map(|c| c.name)
        .unwrap_or_else(|| "General".to_string());
    let reporter_name = db
        .get_user_by_id(b.reporter_id)
        .ok()
        .flatten()
        .map(|u| u.username)
        .unwrap_or_default();
    let handler_val = if b.handler_id > 0 {
        let hname = db
            .get_user_by_id(b.handler_id)
            .ok()
            .flatten()
            .map(|u| u.username)
            .unwrap_or_default();
        json!({ "id": b.handler_id, "name": hname })
    } else {
        Value::Null
    };

    let status_str = BugStatus::from_i32(b.status)
        .map(|s| s.as_str())
        .unwrap_or("new");
    let res_str = BugResolution::from_i32(b.resolution)
        .map(|s| s.as_str())
        .unwrap_or("open");
    let pri_str = BugPriority::from_i32(b.priority)
        .map(|s| s.as_str())
        .unwrap_or("normal");
    let sev_str = BugSeverity::from_i32(b.severity)
        .map(|s| s.as_str())
        .unwrap_or("minor");
    let rep_str = BugReproducibility::from_i32(b.reproducibility)
        .map(|s| s.as_str())
        .unwrap_or("have not tried");
    let vs_str = ViewState::from_i32(b.view_state)
        .map(|v| v.as_str())
        .unwrap_or("public");

    let notes: Vec<Value> = db
        .list_bugnotes_for_user(b.id, b.project_id, user_id, user_access, false)
        .unwrap_or_default()
        .into_iter()
        .map(|n| {
            let n_vs = ViewState::from_i32(n.view_state)
                .map(|s| s.as_str())
                .unwrap_or("public");
            json!({
                "id": n.id,
                "reporter": { "id": n.reporter_id },
                "text": n.note,
                "view_state": enum_obj(n.view_state, n_vs),
                "time_tracking": n.time_tracking,
                "created_at": n.date_submitted
            })
        })
        .collect();

    let tags: Vec<Value> = db
        .list_bug_tags(b.id)
        .unwrap_or_default()
        .into_iter()
        .map(|t| json!({ "id": t.tag_id, "name": t.tag_name }))
        .collect();

    let custom_fields: Vec<Value> = db
        .get_custom_field_values_for_bug(b.id)
        .unwrap_or_default()
        .into_iter()
        .filter(|cf| user_access >= cf.access_level_r)
        .map(|cf| {
            json!({
                "field": { "id": cf.field_id, "name": cf.field_name },
                "value": cf.value
            })
        })
        .collect();

    let attachments: Vec<Value> = db
        .list_bug_files(b.id)
        .unwrap_or_default()
        .into_iter()
        .map(|f| {
            json!({
                "id": f.id,
                "filename": f.filename,
                "size": f.filesize,
                "content_type": f.file_type
            })
        })
        .collect();

    Some(json!({
        "id": b.id,
        "summary": b.summary,
        "description": full.description,
        "steps_to_reproduce": full.steps_to_reproduce,
        "additional_information": full.additional_information,
        "project": { "id": b.project_id, "name": proj_name },
        "category": { "id": b.category_id, "name": cat_name },
        "version": b.version,
        "fixed_in_version": b.fixed_in_version,
        "target_version": b.target_version,
        "reporter": { "id": b.reporter_id, "name": reporter_name },
        "handler": handler_val,
        "status": enum_obj(b.status, status_str),
        "resolution": enum_obj(b.resolution, res_str),
        "view_state": enum_obj(b.view_state, vs_str),
        "priority": enum_obj(b.priority, pri_str),
        "severity": enum_obj(b.severity, sev_str),
        "reproducibility": enum_obj(b.reproducibility, rep_str),
        "notes": notes,
        "tags": tags,
        "custom_fields": custom_fields,
        "attachments": attachments,
        "created_at": b.date_submitted,
        "updated_at": b.last_updated
    }))
}

#[derive(Deserialize, Default)]
pub struct IssuesListQuery {
    pub project_id: Option<i64>,
    pub page: Option<usize>,
    pub page_size: Option<usize>,
}

pub async fn rest_list_issues(
    State(db): State<Db>,
    auth: ApiAuth,
    Query(q): Query<IssuesListQuery>,
) -> Response {
    let filter = BugFilter {
        project_id: q.project_id,
        ..Default::default()
    };
    let bugs = db.filter_bugs(&filter, &auth.user).unwrap_or_default();
    let page_size = q.page_size.unwrap_or(50).clamp(1, 500);
    let page = q.page.unwrap_or(1).max(1);
    let start = (page - 1) * page_size;

    let mut issues_json = Vec::new();
    for b in bugs.into_iter().skip(start).take(page_size) {
        let eff = db
            .effective_access_level(&auth.user, b.project_id)
            .unwrap_or(0);
        if let Some(val) = serialize_issue_json(&db, b.id, auth.user.id, eff) {
            issues_json.push(val);
        }
    }

    Json(json!({ "issues": issues_json })).into_response()
}

pub async fn rest_get_issue(State(db): State<Db>, auth: ApiAuth, Path(id): Path<i64>) -> Response {
    let bug = match db.get_bug(id) {
        Ok(Some(b)) => b,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "message": format!("Issue #{} not found", id) })),
            )
                .into_response()
        }
    };
    let eff = db
        .effective_access_level(&auth.user, bug.project_id)
        .unwrap_or(0);
    if !db.can_view_bug_for_user(&auth.user, eff, &bug) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Access denied to this issue" })),
        )
            .into_response();
    }

    match serialize_issue_json(&db, id, auth.user.id, eff) {
        Some(issue) => Json(json!({ "issues": [issue] })).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "message": "Issue not found" })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default, Serialize)]
pub struct IdNameRef {
    pub id: Option<i64>,
    pub name: Option<String>,
}

#[derive(Deserialize)]
pub struct RestCreateIssuePayload {
    pub summary: String,
    pub description: Option<String>,
    pub steps_to_reproduce: Option<String>,
    pub additional_information: Option<String>,
    pub project: IdNameRef,
    pub category: Option<IdNameRef>,
    pub priority: Option<IdNameRef>,
    pub severity: Option<IdNameRef>,
    pub reproducibility: Option<IdNameRef>,
    pub view_state: Option<IdNameRef>,
    pub version: Option<String>,
    pub target_version: Option<String>,
}

pub async fn rest_create_issue(
    State(db): State<Db>,
    auth: ApiAuth,
    Json(payload): Json<RestCreateIssuePayload>,
) -> Response {
    let project_id = payload.project.id.unwrap_or(0);
    if project_id <= 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "message": "project.id is required" })),
        )
            .into_response();
    }

    let eff = db
        .effective_access_level(&auth.user, project_id)
        .unwrap_or(0);
    let thresholds = db.get_workflow_thresholds(project_id, auth.user.id);
    if eff < thresholds.report_bug {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Insufficient access to create issues" })),
        )
            .into_response();
    }

    let category_id = payload.category.as_ref().and_then(|c| c.id).unwrap_or(1);
    let priority = payload.priority.as_ref().and_then(|p| p.id).unwrap_or(30) as i32;
    let severity = payload.severity.as_ref().and_then(|s| s.id).unwrap_or(50) as i32;
    let reproducibility = payload
        .reproducibility
        .as_ref()
        .and_then(|r| r.id)
        .unwrap_or(70) as i32;
    let view_state = payload.view_state.as_ref().and_then(|v| v.id).unwrap_or(10) as i32;

    let mentions = crate::models::collect_mentions(&[
        payload.description.as_deref().unwrap_or(""),
        payload.steps_to_reproduce.as_deref().unwrap_or(""),
        payload.additional_information.as_deref().unwrap_or(""),
    ]);

    match db.create_bug_with_mentions(
        project_id,
        auth.user.id,
        category_id,
        &payload.summary,
        payload.description.as_deref().unwrap_or(""),
        payload.steps_to_reproduce.as_deref().unwrap_or(""),
        payload.additional_information.as_deref().unwrap_or(""),
        priority,
        severity,
        reproducibility,
        payload.version.as_deref().unwrap_or(""),
        "",
        "",
        "",
        view_state,
        &mentions,
    ) {
        Ok(bug_id) => {
            if let Some(ref tv) = payload.target_version {
                let _ = db.update_bug_fields(
                    bug_id,
                    auth.user.id,
                    BugUpdate {
                        target_version: Some(tv.clone()),
                        ..Default::default()
                    },
                );
            }

            // Mention notifications
            if !mentions.is_empty() {
                let context_text = crate::models::combine_context(
                    &payload.summary,
                    &[
                        payload.description.as_deref().unwrap_or(""),
                        payload.steps_to_reproduce.as_deref().unwrap_or(""),
                        payload.additional_information.as_deref().unwrap_or(""),
                    ],
                );
                if let Err(e) =
                    db.notify_bug_mentions(bug_id, auth.user.id, &mentions, false, &context_text)
                {
                    eprintln!("[rest] failed to notify mentions on issue create: {}", e);
                }
            }

            let issue_json = serialize_issue_json(&db, bug_id, auth.user.id, eff)
                .unwrap_or(json!({ "id": bug_id }));
            (StatusCode::CREATED, Json(json!({ "issue": issue_json }))).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "message": e }))).into_response(),
    }
}

#[derive(Deserialize, Default)]
pub struct RestPatchIssuePayload {
    pub summary: Option<String>,
    pub description: Option<String>,
    pub steps_to_reproduce: Option<String>,
    pub additional_information: Option<String>,
    pub status: Option<IdNameRef>,
    pub resolution: Option<IdNameRef>,
    pub handler: Option<IdNameRef>,
    pub priority: Option<IdNameRef>,
    pub severity: Option<IdNameRef>,
    pub target_version: Option<String>,
    pub fixed_in_version: Option<String>,
}

pub async fn rest_update_issue(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestPatchIssuePayload>,
) -> Response {
    let bug = match db.get_bug(id) {
        Ok(Some(b)) => b,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "message": format!("Issue #{} not found", id) })),
            )
                .into_response()
        }
    };

    let eff = db
        .effective_access_level(&auth.user, bug.project_id)
        .unwrap_or(0);
    if !db.can_view_bug_for_user(&auth.user, eff, &bug) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Access denied to private issue" })),
        )
            .into_response();
    }
    let thresholds = db.get_workflow_thresholds(bug.project_id, auth.user.id);
    let transitions = db.get_workflow_transitions(bug.project_id, auth.user.id);
    let can_edit = eff >= thresholds.update_bug
        || (eff >= thresholds.report_bug && bug.reporter_id == auth.user.id);
    if !can_edit {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Insufficient access to update issue" })),
        )
            .into_response();
    }

    let handler_id = payload.handler.and_then(|h| h.id);
    if let Some(hid) = handler_id {
        if hid != bug.handler_id && eff < thresholds.assign_bug {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "message": "Insufficient access to assign issues" })),
            )
                .into_response();
        }
    }

    let requested_status_change = payload
        .status
        .as_ref()
        .and_then(|s| s.id)
        .map(|v| v as i32)
        .filter(|&new_st| new_st != bug.status);

    if let Some(new_st) = requested_status_change {
        if !transitions.is_transition_allowed(bug.status, new_st) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "message": "Status transition is not allowed by workflow configuration"
                })),
            )
                .into_response();
        }
        let is_reporter_reopen = bug.status == 80
            && new_st == 20
            && eff >= thresholds.report_bug
            && bug.reporter_id == auth.user.id;
        if !is_reporter_reopen {
            let required_level = transitions.min_access_for_status(bug.status, new_st, &thresholds);
            if eff < required_level {
                return (
                    StatusCode::FORBIDDEN,
                    Json(
                        json!({ "message": "Insufficient access level for this status transition" }),
                    ),
                )
                    .into_response();
            }
        }
    }

    let old_full = db.get_bug_full(id).ok().flatten();
    let old_mentions: std::collections::HashSet<String> = if let Some(ref f) = old_full {
        let mut m = std::collections::HashSet::new();
        for u in crate::models::extract_mentions(&f.description) {
            m.insert(u.to_ascii_lowercase());
        }
        for u in crate::models::extract_mentions(&f.steps_to_reproduce) {
            m.insert(u.to_ascii_lowercase());
        }
        for u in crate::models::extract_mentions(&f.additional_information) {
            m.insert(u.to_ascii_lowercase());
        }
        m
    } else {
        std::collections::HashSet::new()
    };

    let effective_summary = payload
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&bug.summary)
        .to_string();
    let new_desc = payload.description.clone();
    let new_steps = payload.steps_to_reproduce.clone();
    let new_add = payload.additional_information.clone();

    let update = BugUpdate {
        summary: payload.summary,
        description: payload.description,
        steps_to_reproduce: payload.steps_to_reproduce,
        additional_information: payload.additional_information,
        priority: payload.priority.and_then(|p| p.id).map(|v| v as i32),
        severity: payload.severity.and_then(|s| s.id).map(|v| v as i32),
        handler_id,
        target_version: payload.target_version,
        fixed_in_version: payload.fixed_in_version,
        ..Default::default()
    };

    if let Some(new_st) = requested_status_change {
        if let Err(e) = db.can_change_bug_status(id, auth.user.id, new_st) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "message": e }))).into_response();
        }
    }

    if let Err(e) = db.update_bug_fields(id, auth.user.id, update) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "message": e }))).into_response();
    }

    // Mention notifications for newly added mentions
    let updated_mentions = crate::models::collect_mentions(&[
        new_desc.as_deref().unwrap_or(""),
        new_steps.as_deref().unwrap_or(""),
        new_add.as_deref().unwrap_or(""),
    ]);
    let newly_added = crate::models::diff_new_mentions(&old_mentions, &updated_mentions);
    if !newly_added.is_empty() {
        let base_context = crate::models::combine_context(
            &effective_summary,
            &[
                new_desc.as_deref().unwrap_or(""),
                new_steps.as_deref().unwrap_or(""),
                new_add.as_deref().unwrap_or(""),
            ],
        );
        let context = if let Some(new_st) = requested_status_change {
            let status_name = BugStatus::from_i32(new_st)
                .map(|s| s.as_str())
                .unwrap_or("updated");
            format!("[Status changed to {}]\n\n{}", status_name, base_context)
        } else {
            base_context
        };
        if let Err(e) = db.notify_bug_mentions(id, auth.user.id, &newly_added, false, &context) {
            eprintln!("[rest] failed to notify mentions on issue update: {}", e);
        }
    }

    if let Some(new_st) = requested_status_change {
        let res_code = payload
            .resolution
            .and_then(|r| r.id)
            .map(|v| v as i32)
            .unwrap_or(bug.resolution);
        if let Err(e) = db.change_bug_status_with_exclude(
            id,
            auth.user.id,
            new_st,
            res_code,
            None,
            &newly_added,
        ) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "message": e }))).into_response();
        }
    }

    let issue_json =
        serialize_issue_json(&db, id, auth.user.id, eff).unwrap_or(json!({ "id": id }));
    Json(json!({ "issues": [issue_json] })).into_response()
}

pub async fn rest_delete_issue(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    let bug = match db.get_bug(id) {
        Ok(Some(b)) => b,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "message": format!("Issue #{} not found", id) })),
            )
                .into_response()
        }
    };

    let eff = db
        .effective_access_level(&auth.user, bug.project_id)
        .unwrap_or(0);
    let thresholds = db.get_workflow_thresholds(bug.project_id, auth.user.id);
    if eff < thresholds.delete_bug {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Insufficient access to delete issues" })),
        )
            .into_response();
    }

    let _ = db.delete_bug(id);
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
pub struct RestAddNotePayload {
    pub text: String,
    pub view_state: Option<IdNameRef>,
    pub time_tracking: Option<i32>,
}

pub async fn rest_add_issue_note(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestAddNotePayload>,
) -> Response {
    let bug = match db.get_bug(id) {
        Ok(Some(b)) => b,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "message": format!("Issue #{} not found", id) })),
            )
                .into_response()
        }
    };

    let eff = db
        .effective_access_level(&auth.user, bug.project_id)
        .unwrap_or(0);
    let thresholds = db.get_workflow_thresholds(bug.project_id, auth.user.id);
    if eff < thresholds.bugnote_add || !db.can_view_bug_for_user(&auth.user, eff, &bug) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Insufficient access to add bugnotes" })),
        )
            .into_response();
    }

    let vs = payload.view_state.and_then(|v| v.id).unwrap_or(10) as i32;
    if vs == 50 && eff < thresholds.view_private_bugnote {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Insufficient access to add private bugnotes" })),
        )
            .into_response();
    }
    let mins = if eff >= 55 {
        crate::models::clamp_time_tracking_minutes(i64::from(payload.time_tracking.unwrap_or(0)))
    } else {
        0
    };

    let mentions = crate::models::collect_mentions(&[&payload.text]);

    match db.add_bugnote_with_time_and_mentions(
        id,
        auth.user.id,
        &payload.text,
        vs,
        mins,
        &mentions,
    ) {
        Ok(note_id) => {
            if !mentions.is_empty() {
                if let Err(e) = db.notify_bug_mentions(
                    id,
                    auth.user.id,
                    &mentions,
                    vs == crate::models::VIEW_STATE_PRIVATE,
                    &payload.text,
                ) {
                    eprintln!("[rest] failed to notify mentions on add_note: {}", e);
                }
            }

            let note = db.get_bugnote_by_id(note_id).ok().flatten();
            (
                StatusCode::CREATED,
                Json(json!({
                    "note": {
                        "id": note_id,
                        "text": note.as_ref().map(|n| n.note.as_str()).unwrap_or(&payload.text),
                        "time_tracking": mins
                    }
                })),
            )
                .into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "message": e }))).into_response(),
    }
}

async fn account_manage_api_tokens_redirect() -> Redirect {
    Redirect::to("/api_tokens_page")
}

pub fn router() -> Router<Db> {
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
            get(rest_list_issues).post(rest_create_issue),
        )
        .route(
            "/api/rest/issues/:id",
            get(rest_get_issue)
                .patch(rest_update_issue)
                .delete(rest_delete_issue),
        )
        .route("/api/rest/issues/:id/notes", post(rest_add_issue_note))
}

#[cfg(test)]
#[path = "api_test.rs"]
mod tests;
