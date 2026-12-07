use crate::auth::AuthContext;
use crate::controllers::{sanitize_error_message, url_encode};
use crate::db::Db;
use crate::models::{is_valid_timezone, UserPref};
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Default)]
pub struct PrefsQuery {
    pub project_id: Option<i64>,
    pub msg: Option<String>,
    pub err: Option<String>,
}

pub async fn account_prefs_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<PrefsQuery>,
) -> Response {
    let project_id = q.project_id.unwrap_or(0).max(0);
    let mut pref = db.get_effective_user_pref(ctx.user.id, project_id);
    pref.project_id = project_id;
    crate::views::prefs::render_account_prefs_page(&ctx, &pref, q.msg.as_deref(), q.err.as_deref())
        .into_response()
}

pub async fn account_prefs_update(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form_data): axum::Form<Vec<(String, String)>>,
) -> Response {
    let form: HashMap<String, String> = form_data.into_iter().collect();
    let project_id = form
        .get("project_id")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
        .max(0);
    let default_project = form
        .get("default_project")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
        .max(0);
    let refresh_delay = form
        .get("refresh_delay")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0)
        .clamp(0, 3600);
    let redirect_delay = form
        .get("redirect_delay")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(2)
        .clamp(0, 60);
    let bugnote_order = match form.get("bugnote_order").map(|s| s.trim()) {
        Some(s) if s.eq_ignore_ascii_case("DESC") => "DESC".to_string(),
        _ => "ASC".to_string(),
    };
    let email_bugnote_limit = form
        .get("email_bugnote_limit")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0)
        .clamp(0, 100);
    let tz_raw = form.get("timezone").map(|s| s.trim()).unwrap_or("UTC");
    let timezone = if is_valid_timezone(tz_raw) {
        tz_raw.to_string()
    } else {
        "UTC".to_string()
    };

    let chk = |key: &str| -> i32 {
        if form.contains_key(key) {
            1
        } else {
            0
        }
    };
    let sev = |key: &str| -> i32 {
        form.get(key)
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(10)
            .clamp(10, 80)
    };

    let pref = UserPref {
        id: 0,
        user_id: ctx.user.id,
        project_id,
        default_project,
        refresh_delay,
        redirect_delay,
        bugnote_order,
        email_on_new: chk("email_on_new"),
        email_on_assigned: chk("email_on_assigned"),
        email_on_feedback: chk("email_on_feedback"),
        email_on_resolved: chk("email_on_resolved"),
        email_on_closed: chk("email_on_closed"),
        email_on_reopened: chk("email_on_reopened"),
        email_on_bugnote: chk("email_on_bugnote"),
        email_on_status: chk("email_on_status"),
        email_on_priority: chk("email_on_priority"),
        email_on_new_min_severity: sev("email_on_new_min_severity"),
        email_on_assigned_min_severity: sev("email_on_assigned_min_severity"),
        email_on_feedback_min_severity: sev("email_on_feedback_min_severity"),
        email_on_resolved_min_severity: sev("email_on_resolved_min_severity"),
        email_on_closed_min_severity: sev("email_on_closed_min_severity"),
        email_on_reopened_min_severity: sev("email_on_reopened_min_severity"),
        email_on_bugnote_min_severity: sev("email_on_bugnote_min_severity"),
        email_on_status_min_severity: sev("email_on_status_min_severity"),
        email_on_priority_min_severity: sev("email_on_priority_min_severity"),
        email_bugnote_limit,
        timezone,
    };

    if let Err(e) = db.upsert_user_pref(&pref) {
        return Redirect::to(&format!(
            "/account_prefs_page?err={}",
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }

    Redirect::to(&format!(
        "/account_prefs_page?project_id={}&msg=Preferences+updated",
        project_id
    ))
    .into_response()
}

#[derive(Deserialize, Default)]
pub struct PrefResetForm {
    pub project_id: Option<i64>,
}

pub async fn account_prefs_reset(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<PrefResetForm>,
) -> Response {
    let project_id = form.project_id.unwrap_or(0).max(0);
    let _ = db.delete_user_pref(ctx.user.id, project_id);
    Redirect::to(&format!(
        "/account_prefs_page?project_id={}&msg=Preferences+reset+to+defaults",
        project_id
    ))
    .into_response()
}

pub async fn account_prof_menu_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<PrefsQuery>,
) -> Response {
    let profiles = db.list_user_profiles(ctx.user.id).unwrap_or_default();
    crate::views::prefs::render_profiles_page(
        &ctx,
        &profiles,
        false,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

#[derive(Deserialize)]
pub struct ProfileForm {
    pub platform: String,
    pub os: String,
    pub os_build: String,
    pub description: Option<String>,
}

pub async fn account_prof_add(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<ProfileForm>,
) -> Response {
    if form.platform.trim().is_empty()
        || form.os.trim().is_empty()
        || form.os_build.trim().is_empty()
    {
        return Redirect::to(
            "/account_prof_menu_page?err=Platform%2C+OS%2C+and+OS+Version+are+required",
        )
        .into_response();
    }
    if let Err(e) = db.create_user_profile(
        ctx.user.id,
        &form.platform,
        &form.os,
        &form.os_build,
        form.description.as_deref().unwrap_or(""),
    ) {
        return Redirect::to(&format!(
            "/account_prof_menu_page?err={}",
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }
    Redirect::to("/account_prof_menu_page?msg=Profile+added").into_response()
}

pub async fn account_prof_edit_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
    Query(q): Query<PrefsQuery>,
) -> Response {
    let profile = match db.get_user_profile(id) {
        Ok(Some(p)) if p.user_id == ctx.user.id => p,
        Ok(Some(_)) => return crate::views::render_access_denied_page(&ctx),
        _ => return crate::views::render_not_found_page(&ctx, "Profile not found."),
    };
    crate::views::prefs::render_profile_edit_page(&ctx, &profile, q.err.as_deref()).into_response()
}

pub async fn account_prof_update(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
    axum::Form(form): axum::Form<ProfileForm>,
) -> Response {
    let profile = match db.get_user_profile(id) {
        Ok(Some(p)) if p.user_id == ctx.user.id => p,
        Ok(Some(_)) => return crate::views::render_access_denied_page(&ctx),
        _ => return crate::views::render_not_found_page(&ctx, "Profile not found."),
    };
    let _ = profile;
    if form.platform.trim().is_empty()
        || form.os.trim().is_empty()
        || form.os_build.trim().is_empty()
    {
        return Redirect::to(&format!(
            "/account_prof_edit_page/{}?err=Platform%2C+OS%2C+and+OS+Version+are+required",
            id
        ))
        .into_response();
    }
    if let Err(e) = db.update_user_profile(
        id,
        &form.platform,
        &form.os,
        &form.os_build,
        form.description.as_deref().unwrap_or(""),
    ) {
        return Redirect::to(&format!(
            "/account_prof_edit_page/{}?err={}",
            id,
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }
    Redirect::to("/account_prof_menu_page?msg=Profile+updated").into_response()
}

pub async fn account_prof_delete(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
) -> Response {
    match db.get_user_profile(id) {
        Ok(Some(p)) if p.user_id == ctx.user.id => {}
        Ok(Some(_)) => return crate::views::render_access_denied_page(&ctx),
        _ => return crate::views::render_not_found_page(&ctx, "Profile not found."),
    }
    let _ = db.delete_user_profile(id);
    Redirect::to("/account_prof_menu_page?msg=Profile+deleted").into_response()
}

pub async fn manage_prof_menu_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<PrefsQuery>,
) -> Response {
    if ctx.user.access_level < 70 {
        return crate::views::render_access_denied_page(&ctx);
    }
    let profiles = db.list_user_profiles(0).unwrap_or_default();
    crate::views::prefs::render_profiles_page(
        &ctx,
        &profiles,
        true,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

pub async fn manage_prof_add(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<ProfileForm>,
) -> Response {
    if ctx.user.access_level < 70 {
        return crate::views::render_access_denied_page(&ctx);
    }
    if form.platform.trim().is_empty()
        || form.os.trim().is_empty()
        || form.os_build.trim().is_empty()
    {
        return Redirect::to(
            "/manage_prof_menu_page?err=Platform%2C+OS%2C+and+OS+Version+are+required",
        )
        .into_response();
    }
    if let Err(e) = db.create_user_profile(
        0,
        &form.platform,
        &form.os,
        &form.os_build,
        form.description.as_deref().unwrap_or(""),
    ) {
        return Redirect::to(&format!(
            "/manage_prof_menu_page?err={}",
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }
    Redirect::to("/manage_prof_menu_page?msg=Global+profile+added").into_response()
}

pub async fn manage_prof_delete(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
) -> Response {
    if ctx.user.access_level < 70 {
        return crate::views::render_access_denied_page(&ctx);
    }
    match db.get_user_profile(id) {
        Ok(Some(p)) if p.user_id == 0 => {}
        Ok(Some(_)) => return crate::views::render_access_denied_page(&ctx),
        _ => return crate::views::render_not_found_page(&ctx, "Profile not found."),
    }
    let _ = db.delete_user_profile(id);
    Redirect::to("/manage_prof_menu_page?msg=Global+profile+deleted").into_response()
}

pub fn router() -> Router<Db> {
    Router::new()
        .route("/account_prefs_page", get(account_prefs_page))
        .route("/account_prefs_update", post(account_prefs_update))
        .route("/account_prefs_reset", post(account_prefs_reset))
        .route("/account_prof_menu_page", get(account_prof_menu_page))
        .route("/account_prof_add", post(account_prof_add))
        .route("/account_prof_edit_page/:id", get(account_prof_edit_page))
        .route("/account_prof_update/:id", post(account_prof_update))
        .route("/account_prof_delete/:id", post(account_prof_delete))
        .route("/manage_prof_menu_page", get(manage_prof_menu_page))
        .route("/manage_prof_add", post(manage_prof_add))
        .route("/manage_prof_delete/:id", post(manage_prof_delete))
}

#[cfg(test)]
#[path = "prefs_test.rs"]
mod tests;
