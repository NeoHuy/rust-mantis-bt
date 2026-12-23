use crate::auth::AuthContext;
use crate::controllers::{sanitize_error_message, url_encode};
use crate::db::Db;
use crate::models::{
    EmailEventRule, EmailNotificationMatrix, WorkflowThresholds, WorkflowTransitions,
    ALL_ACCESS_LEVELS, ALL_STATUSES, CONFIG_EMAIL_NOTIFICATIONS, CONFIG_TYPE_COMPLEX,
    CONFIG_TYPE_INT, CONFIG_TYPE_STRING, CONFIG_WORKFLOW_THRESHOLDS, CONFIG_WORKFLOW_TRANSITIONS,
    EMAIL_NOTIFICATION_EVENTS,
};
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Deserialize, Default)]
pub struct ConfigScopeQuery {
    pub project_id: Option<i64>,
    pub msg: Option<String>,
    pub err: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct ConfigReportQuery {
    pub project_id: Option<String>,
    pub user_id: Option<String>,
    pub config_id: Option<String>,
    pub msg: Option<String>,
    pub err: Option<String>,
}

fn resolve_target_project_id(ctx: &AuthContext, query_pid: Option<i64>) -> i64 {
    query_pid.unwrap_or(ctx.active_project_id).max(0)
}

fn can_manage_config_scope(db: &Db, ctx: &AuthContext, project_id: i64) -> bool {
    if project_id == 0 {
        ctx.user.access_level >= 90
    } else {
        ctx.user.access_level >= 90
            || db
                .effective_access_level(&ctx.user, project_id)
                .unwrap_or(0)
                >= 70
    }
}

fn project_display_name(db: &Db, project_id: i64) -> String {
    if project_id == 0 {
        "All Projects".to_string()
    } else {
        db.get_project_by_id(project_id)
            .ok()
            .flatten()
            .map(|p| p.name)
            .unwrap_or_else(|| format!("Project #{}", project_id))
    }
}

pub async fn adm_permissions_report(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<ConfigScopeQuery>,
) -> Response {
    let project_id = resolve_target_project_id(&ctx, q.project_id);
    if !can_manage_config_scope(&db, &ctx, project_id) {
        return crate::views::render_access_denied_page(&ctx);
    }
    let project_name = project_display_name(&db, project_id);
    let thresholds = db.get_workflow_thresholds(project_id, 0);
    crate::views::config::render_permissions_report_page(
        &ctx,
        project_id,
        &project_name,
        &thresholds,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

pub async fn manage_config_work_threshold(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<ConfigScopeQuery>,
) -> Response {
    let project_id = resolve_target_project_id(&ctx, q.project_id);
    if !can_manage_config_scope(&db, &ctx, project_id) {
        return crate::views::render_access_denied_page(&ctx);
    }
    let project_name = project_display_name(&db, project_id);
    let thresholds = db.get_workflow_thresholds(project_id, 0);
    crate::views::config::render_work_threshold_page(
        &ctx,
        project_id,
        &project_name,
        &thresholds,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

pub async fn manage_config_work_threshold_set(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form_data): axum::Form<Vec<(String, String)>>,
) -> Response {
    let form_map: HashMap<String, String> = form_data.into_iter().collect();
    let project_id: i64 = form_map
        .get("project_id")
        .and_then(|v| v.parse().ok())
        .unwrap_or(ctx.active_project_id)
        .max(0);

    if !can_manage_config_scope(&db, &ctx, project_id) {
        return crate::views::render_access_denied_page(&ctx);
    }

    let action = form_map.get("action").map(|s| s.as_str()).unwrap_or("save");
    if action == "reset" {
        if let Err(e) = db.delete_config(CONFIG_WORKFLOW_THRESHOLDS, project_id, 0) {
            return Redirect::to(&format!(
                "/manage_config_work_threshold?project_id={}&err={}",
                project_id,
                url_encode(&sanitize_error_message(&e.to_string()))
            ))
            .into_response();
        }
        return Redirect::to(&format!(
            "/manage_config_work_threshold?project_id={}&msg={}",
            project_id,
            url_encode("Workflow thresholds reset to parent/default.")
        ))
        .into_response();
    }

    let mut thresholds = db.get_workflow_thresholds(project_id, 0);
    let valid_levels: Vec<i32> = ALL_ACCESS_LEVELS.iter().map(|&(l, _)| l).collect();
    for desc in WorkflowThresholds::descriptors() {
        let field_name = format!("threshold_{}", desc.key);
        if let Some(val_str) = form_map.get(&field_name) {
            if let Ok(lvl) = val_str.parse::<i32>() {
                if valid_levels.contains(&lvl) {
                    (desc.setter)(&mut thresholds, lvl);
                }
            }
        }
    }

    if let Err(e) = db.set_workflow_thresholds(project_id, 0, &thresholds) {
        return Redirect::to(&format!(
            "/manage_config_work_threshold?project_id={}&err={}",
            project_id,
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }

    Redirect::to(&format!(
        "/manage_config_work_threshold?project_id={}&msg={}",
        project_id,
        url_encode("Workflow thresholds updated.")
    ))
    .into_response()
}

pub async fn manage_config_workflow(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<ConfigScopeQuery>,
) -> Response {
    let project_id = resolve_target_project_id(&ctx, q.project_id);
    if !can_manage_config_scope(&db, &ctx, project_id) {
        return crate::views::render_access_denied_page(&ctx);
    }
    let project_name = project_display_name(&db, project_id);
    let thresholds = db.get_workflow_thresholds(project_id, 0);
    let transitions = db.get_workflow_transitions(project_id, 0);
    crate::views::config::render_workflow_transitions_page(
        &ctx,
        project_id,
        &project_name,
        &transitions,
        &thresholds,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

pub async fn manage_config_workflow_set(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form_data): axum::Form<Vec<(String, String)>>,
) -> Response {
    let form_map: HashMap<String, String> = form_data.into_iter().collect();
    let project_id: i64 = form_map
        .get("project_id")
        .and_then(|v| v.parse().ok())
        .unwrap_or(ctx.active_project_id)
        .max(0);

    if !can_manage_config_scope(&db, &ctx, project_id) {
        return crate::views::render_access_denied_page(&ctx);
    }

    let action = form_map.get("action").map(|s| s.as_str()).unwrap_or("save");
    if action == "reset" {
        if let Err(e) = db.delete_config(CONFIG_WORKFLOW_TRANSITIONS, project_id, 0) {
            return Redirect::to(&format!(
                "/manage_config_workflow?project_id={}&err={}",
                project_id,
                url_encode(&sanitize_error_message(&e.to_string()))
            ))
            .into_response();
        }
        return Redirect::to(&format!(
            "/manage_config_workflow?project_id={}&msg={}",
            project_id,
            url_encode("Workflow transitions reset to parent/default.")
        ))
        .into_response();
    }

    let mut transitions_map: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    for &(from_code, _) in ALL_STATUSES {
        let mut allowed = Vec::new();
        for &(to_code, _) in ALL_STATUSES {
            if from_code != to_code
                && form_map.contains_key(&format!("trans_{}_{}", from_code, to_code))
            {
                allowed.push(to_code);
            }
        }
        transitions_map.insert(from_code, allowed);
    }

    let valid_levels: Vec<i32> = ALL_ACCESS_LEVELS.iter().map(|&(l, _)| l).collect();
    let mut status_min_access: BTreeMap<i32, i32> = BTreeMap::new();
    let default_transitions = WorkflowTransitions::default();
    for &(code, _) in ALL_STATUSES {
        let fallback = default_transitions
            .status_min_access
            .get(&code)
            .copied()
            .unwrap_or(40);
        let parsed = form_map
            .get(&format!("min_access_{}", code))
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|lvl| valid_levels.contains(lvl))
            .unwrap_or(fallback);
        status_min_access.insert(code, parsed);
    }

    let allow_close_with_open_children = form_map.contains_key("allow_close_with_open_children");

    let wt = WorkflowTransitions {
        transitions: transitions_map,
        status_min_access,
        allow_close_with_open_children,
    };

    if let Err(e) = db.set_workflow_transitions(project_id, 0, &wt) {
        return Redirect::to(&format!(
            "/manage_config_workflow?project_id={}&err={}",
            project_id,
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }

    Redirect::to(&format!(
        "/manage_config_workflow?project_id={}&msg={}",
        project_id,
        url_encode("Workflow transitions updated.")
    ))
    .into_response()
}

pub async fn manage_config_email(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<ConfigScopeQuery>,
) -> Response {
    let project_id = resolve_target_project_id(&ctx, q.project_id);
    if !can_manage_config_scope(&db, &ctx, project_id) {
        return crate::views::render_access_denied_page(&ctx);
    }
    let project_name = project_display_name(&db, project_id);
    let matrix = db.get_email_notification_matrix(project_id, 0);
    crate::views::config::render_email_notifications_page(
        &ctx,
        project_id,
        &project_name,
        &matrix,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

pub async fn manage_config_email_set(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form_data): axum::Form<Vec<(String, String)>>,
) -> Response {
    let form_map: HashMap<String, String> = form_data.into_iter().collect();
    let project_id: i64 = form_map
        .get("project_id")
        .and_then(|v| v.parse().ok())
        .unwrap_or(ctx.active_project_id)
        .max(0);

    if !can_manage_config_scope(&db, &ctx, project_id) {
        return crate::views::render_access_denied_page(&ctx);
    }

    let action = form_map.get("action").map(|s| s.as_str()).unwrap_or("save");
    if action == "reset" {
        if let Err(e) = db.delete_config(CONFIG_EMAIL_NOTIFICATIONS, project_id, 0) {
            return Redirect::to(&format!(
                "/manage_config_email?project_id={}&err={}",
                project_id,
                url_encode(&sanitize_error_message(&e.to_string()))
            ))
            .into_response();
        }
        return Redirect::to(&format!(
            "/manage_config_email?project_id={}&msg={}",
            project_id,
            url_encode("Email notification matrix reset to parent/default.")
        ))
        .into_response();
    }

    let valid_levels: Vec<i32> = ALL_ACCESS_LEVELS.iter().map(|&(l, _)| l).collect();
    let mut events = BTreeMap::new();
    for &(event_key, _) in EMAIL_NOTIFICATION_EVENTS {
        let threshold_min = form_map
            .get(&format!("email_{}_min", event_key))
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|lvl| *lvl == 100 || valid_levels.contains(lvl))
            .unwrap_or(100);
        let mut threshold_max = form_map
            .get(&format!("email_{}_max", event_key))
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|lvl| valid_levels.contains(lvl))
            .unwrap_or(90);
        if threshold_min <= 90 && threshold_max < threshold_min {
            threshold_max = threshold_min;
        }
        let rule = EmailEventRule {
            reporter: form_map.contains_key(&format!("email_{}_reporter", event_key)),
            handler: form_map.contains_key(&format!("email_{}_handler", event_key)),
            monitor: form_map.contains_key(&format!("email_{}_monitor", event_key)),
            bugnotes: form_map.contains_key(&format!("email_{}_bugnotes", event_key)),
            threshold_min,
            threshold_max,
        };
        events.insert(event_key.to_string(), rule);
    }

    let matrix = EmailNotificationMatrix { events };
    if let Err(e) = db.set_email_notification_matrix(project_id, 0, &matrix) {
        return Redirect::to(&format!(
            "/manage_config_email?project_id={}&err={}",
            project_id,
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }

    Redirect::to(&format!(
        "/manage_config_email?project_id={}&msg={}",
        project_id,
        url_encode("Email notification matrix updated.")
    ))
    .into_response()
}

pub async fn adm_config_report(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<ConfigReportQuery>,
) -> Response {
    if ctx.user.access_level < 90 {
        return crate::views::render_access_denied_page(&ctx);
    }

    let filter_project_id = q
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok());
    let filter_user_id = q
        .user_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok());
    let filter_config_id = q.config_id.as_deref().unwrap_or("");

    let configs = db
        .list_configs(filter_project_id, filter_user_id, Some(filter_config_id))
        .unwrap_or_default();
    let projects = db.list_all_projects().unwrap_or_default();
    let users = db.list_users(None, true).unwrap_or_default();
    let allow_signup = db.is_signup_allowed();

    crate::views::config::render_config_report_page(
        &ctx,
        &configs,
        &projects,
        &users,
        filter_project_id,
        filter_user_id,
        filter_config_id,
        allow_signup,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

#[derive(Deserialize)]
pub struct AdmConfigSignupToggleForm {
    pub allow_signup: Option<String>,
}

pub async fn adm_config_signup_toggle(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<AdmConfigSignupToggleForm>,
) -> Response {
    if ctx.user.access_level < crate::models::ACCESS_ADMINISTRATOR {
        return crate::views::render_access_denied_page(&ctx);
    }

    let enabled = crate::controllers::parse_bool(form.allow_signup.as_deref());
    if let Err(e) = db.set_signup_allowed(enabled) {
        return Redirect::to(&format!(
            "/adm_config_report?err={}",
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }

    let msg = if enabled {
        "Account self-registration enabled."
    } else {
        "Account self-registration disabled."
    };
    Redirect::to(&format!("/adm_config_report?msg={}", url_encode(msg))).into_response()
}

#[derive(Deserialize)]
pub struct AdmConfigSetForm {
    pub config_id: String,
    pub project_id: i64,
    pub user_id: i64,
    pub config_type: i32,
    pub value: String,
}

pub async fn adm_config_set(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<AdmConfigSetForm>,
) -> Response {
    if ctx.user.access_level < 90 {
        return crate::views::render_access_denied_page(&ctx);
    }

    let config_id = form.config_id.trim();
    if config_id.is_empty() || config_id.len() > 64 {
        return Redirect::to(&format!(
            "/adm_config_report?err={}",
            url_encode("Config option name must be between 1 and 64 characters.")
        ))
        .into_response();
    }

    let config_type = match form.config_type {
        CONFIG_TYPE_INT => {
            if form.value.trim().parse::<i64>().is_err() {
                return Redirect::to(&format!(
                    "/adm_config_report?err={}",
                    url_encode("Value must be a valid integer for Integer config type.")
                ))
                .into_response();
            }
            CONFIG_TYPE_INT
        }
        CONFIG_TYPE_COMPLEX => {
            if serde_json::from_str::<serde_json::Value>(form.value.trim()).is_err() {
                return Redirect::to(&format!(
                    "/adm_config_report?err={}",
                    url_encode("Value must be valid JSON for Complex config type.")
                ))
                .into_response();
            }
            CONFIG_TYPE_COMPLEX
        }
        _ => CONFIG_TYPE_STRING,
    };

    if let Err(e) = db.set_config_entry(
        config_id,
        form.project_id.max(0),
        form.user_id.max(0),
        90,
        config_type,
        form.value.trim(),
    ) {
        return Redirect::to(&format!(
            "/adm_config_report?err={}",
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }

    Redirect::to(&format!(
        "/adm_config_report?msg={}",
        url_encode("Configuration option saved.")
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct AdmConfigDeleteForm {
    pub config_id: String,
    pub project_id: i64,
    pub user_id: i64,
}

pub async fn adm_config_delete(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<AdmConfigDeleteForm>,
) -> Response {
    if ctx.user.access_level < 90 {
        return crate::views::render_access_denied_page(&ctx);
    }

    if let Err(e) = db.delete_config(form.config_id.trim(), form.project_id, form.user_id) {
        return Redirect::to(&format!(
            "/adm_config_report?err={}",
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }

    Redirect::to(&format!(
        "/adm_config_report?msg={}",
        url_encode("Configuration override deleted.")
    ))
    .into_response()
}

pub fn router() -> Router<Db> {
    Router::new()
        .route("/adm_permissions_report", get(adm_permissions_report))
        .route(
            "/manage_config_work_threshold",
            get(manage_config_work_threshold),
        )
        .route(
            "/manage_config_work_threshold_set",
            post(manage_config_work_threshold_set),
        )
        .route("/manage_config_workflow", get(manage_config_workflow))
        .route(
            "/manage_config_workflow_set",
            post(manage_config_workflow_set),
        )
        .route("/manage_config_email", get(manage_config_email))
        .route("/manage_config_email_set", post(manage_config_email_set))
        .route("/adm_config_report", get(adm_config_report))
        .route("/adm_config_signup_toggle", post(adm_config_signup_toggle))
        .route("/adm_config_set", post(adm_config_set))
        .route("/adm_config_delete", post(adm_config_delete))
}

#[cfg(test)]
#[path = "config_test.rs"]
mod tests;
