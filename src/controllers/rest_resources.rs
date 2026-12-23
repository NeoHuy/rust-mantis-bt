use crate::auth::{generate_cookie_string, ApiAuth};
use crate::db::Db;
use crate::models::{
    is_sensitive_config_key, parse_query_pairs, AccessLevel, ApiToken, BugFilter, Config, Project,
    ProjectStatus, ProjectVersion, SavedFilter, User, ViewState, ALL_ACCESS_LEVELS,
    CONFIG_EMAIL_NOTIFICATIONS, CONFIG_TYPE_COMPLEX, CONFIG_TYPE_INT, CONFIG_TYPE_STRING,
    CONFIG_WORKFLOW_THRESHOLDS, CONFIG_WORKFLOW_TRANSITIONS, FILTER_MATCH_ALL, FILTER_MATCH_ANY,
    MAX_FILTER_CUSTOM_FIELDS, MAX_FILTER_VALUES_PER_FIELD,
};
use axum::body::Bytes;
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

// ─── Shared Response & Input Helpers ────────────────────────────────────────

fn json_err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "message": msg.into() }))).into_response()
}

fn bad_request(msg: impl Into<String>) -> Response {
    json_err(StatusCode::BAD_REQUEST, msg)
}

fn forbidden(msg: impl Into<String>) -> Response {
    json_err(StatusCode::FORBIDDEN, msg)
}

fn not_found(msg: impl Into<String>) -> Response {
    json_err(StatusCode::NOT_FOUND, msg)
}

fn conflict(msg: impl Into<String>) -> Response {
    json_err(StatusCode::CONFLICT, msg)
}

fn internal_error(msg: impl Into<String>) -> Response {
    json_err(StatusCode::INTERNAL_SERVER_ERROR, msg)
}

fn map_db_write_err(err: String) -> Response {
    if err.contains("UNIQUE constraint failed") {
        conflict(err)
    } else {
        bad_request(err)
    }
}

fn enum_obj(id: i32, name: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "label": name
    })
}

fn is_valid_access_level(level: i32) -> bool {
    ALL_ACCESS_LEVELS.iter().any(|&(lvl, _)| lvl == level)
}

fn access_level_name(level: i32) -> &'static str {
    AccessLevel::label_for_level(level).unwrap_or("viewer")
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum IdOrNameInput {
    Obj {
        id: Option<i64>,
        name: Option<String>,
    },
    Id(i64),
    Name(String),
}

impl IdOrNameInput {
    fn as_id_opt(&self) -> Option<i64> {
        match self {
            Self::Obj { id, .. } => *id,
            Self::Id(id) => Some(*id),
            Self::Name(_) => None,
        }
    }

    fn as_name_opt(&self) -> Option<&str> {
        match self {
            Self::Obj { name, .. } => name.as_deref(),
            Self::Name(n) => Some(n.as_str()),
            Self::Id(_) => None,
        }
    }

    fn resolve_project_status(&self) -> Result<i32, String> {
        if let Some(id) = self.as_id_opt() {
            let code = i32::try_from(id).map_err(|_| "Invalid project status".to_string())?;
            if ProjectStatus::from_i32(code).is_some() {
                return Ok(code);
            }
            return Err(format!("Invalid project status id: {}", id));
        }
        if let Some(name) = self.as_name_opt() {
            return match name.trim().to_ascii_lowercase().as_str() {
                "development" | "dev" => Ok(ProjectStatus::Development as i32),
                "release" => Ok(ProjectStatus::Release as i32),
                "stable" => Ok(ProjectStatus::Stable as i32),
                "obsolete" => Ok(ProjectStatus::Obsolete as i32),
                other => Err(format!("Invalid project status name: {}", other)),
            };
        }
        Err("Project status requires id or name".to_string())
    }

    fn resolve_view_state(&self) -> Result<i32, String> {
        if let Some(id) = self.as_id_opt() {
            let code = i32::try_from(id).map_err(|_| "Invalid view state".to_string())?;
            if ViewState::from_i32(code).is_some() {
                return Ok(code);
            }
            return Err(format!("Invalid view_state id: {}", id));
        }
        if let Some(name) = self.as_name_opt() {
            return match name.trim().to_ascii_lowercase().as_str() {
                "public" => Ok(ViewState::Public as i32),
                "private" => Ok(ViewState::Private as i32),
                other => Err(format!("Invalid view_state name: {}", other)),
            };
        }
        Err("view_state requires id or name".to_string())
    }

    fn resolve_access_level(&self) -> Result<i32, String> {
        if let Some(id) = self.as_id_opt() {
            let lvl = i32::try_from(id).map_err(|_| "Invalid access level".to_string())?;
            if is_valid_access_level(lvl) {
                return Ok(lvl);
            }
            return Err(format!("Invalid access_level id: {}", id));
        }
        if let Some(name) = self.as_name_opt() {
            return match name.trim().to_ascii_lowercase().as_str() {
                "viewer" => Ok(AccessLevel::Viewer as i32),
                "reporter" => Ok(AccessLevel::Reporter as i32),
                "updater" => Ok(AccessLevel::Updater as i32),
                "developer" => Ok(AccessLevel::Developer as i32),
                "manager" => Ok(AccessLevel::Manager as i32),
                "administrator" | "admin" => Ok(AccessLevel::Administrator as i32),
                other => Err(format!("Invalid access_level name: {}", other)),
            };
        }
        Err("access_level requires id or name".to_string())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum TimestampInput {
    Epoch(i64),
    Text(String),
}

impl TimestampInput {
    fn resolve(&self) -> Result<Option<i64>, String> {
        match self {
            Self::Epoch(ts) => {
                if *ts < 0 {
                    Err("Timestamp must be non-negative".to_string())
                } else {
                    Ok(Some(*ts))
                }
            }
            Self::Text(raw) => {
                let s = raw.trim();
                if s.is_empty() {
                    return Ok(None);
                }
                if let Ok(ts) = s.parse::<i64>() {
                    if ts < 0 {
                        return Err("Timestamp must be non-negative".to_string());
                    }
                    return Ok(Some(ts));
                }
                let date_part = s.get(..10).unwrap_or(s);
                let epoch = crate::views::parse_date_to_epoch(date_part);
                if epoch != 0 || date_part == "1970-01-01" {
                    Ok(Some(epoch))
                } else {
                    Err(format!("Invalid timestamp or date_order value: {}", s))
                }
            }
        }
    }
}

fn serialize_version(v: &ProjectVersion) -> Value {
    json!({
        "id": v.id,
        "project_id": v.project_id,
        "name": v.version,
        "description": v.description,
        "released": v.released != 0,
        "obsolete": v.obsolete != 0,
        "timestamp": v.date_order
    })
}

pub(super) fn serialize_project(db: &Db, p: &Project) -> Value {
    let cats: Vec<Value> = db
        .list_effective_categories(p.id)
        .unwrap_or_default()
        .into_iter()
        .map(|c| json!({ "id": c.id, "name": c.name, "project_id": c.project_id }))
        .collect();
    let versions: Vec<Value> = db
        .list_versions(p.id)
        .unwrap_or_default()
        .iter()
        .map(serialize_version)
        .collect();
    let status_name = ProjectStatus::from_i32(p.status)
        .map(|s| s.as_str())
        .unwrap_or("development");
    let vs_name = ViewState::from_i32(p.view_state)
        .map(|v| v.as_str())
        .unwrap_or("public");
    json!({
        "id": p.id,
        "name": p.name,
        "status": enum_obj(p.status, status_name),
        "description": p.description,
        "enabled": p.enabled != 0,
        "view_state": enum_obj(p.view_state, vs_name),
        "access_min": enum_obj(p.access_min, access_level_name(p.access_min)),
        "inherit_global": p.inherit_global != 0,
        "categories": cats,
        "versions": versions
    })
}

fn serialize_user(u: &User, include_email: bool) -> Value {
    let mut obj = json!({
        "id": u.id,
        "name": u.username,
        "username": u.username,
        "real_name": u.realname,
        "enabled": u.enabled != 0,
        "protected": u.protected != 0,
        "access_level": enum_obj(u.access_level, access_level_name(u.access_level)),
        "date_created": u.date_created,
        "last_visit": u.last_visit
    });
    if include_email {
        if let Some(map) = obj.as_object_mut() {
            map.insert("email".to_string(), json!(u.email));
        }
    }
    obj
}

fn serialize_token(t: &ApiToken) -> Value {
    json!({
        "id": t.id,
        "user_id": t.user_id,
        "name": t.name,
        "scope": t.scope,
        "date_created": t.date_created,
        "date_used": t.date_used
    })
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn check_project_view(db: &Db, user: &User, project_id: i64) -> Result<Project, Response> {
    let proj = match db.get_project_by_id(project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Err(not_found(format!("Project {} not found", project_id))),
        Err(e) => return Err(internal_error(e.to_string())),
    };
    let eff = db.effective_access_level(user, project_id).unwrap_or(0);
    if eff < 10 {
        return Err(not_found(format!("Project {} not found", project_id)));
    }
    Ok(proj)
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn check_project_manager(
    db: &Db,
    user: &User,
    project_id: i64,
) -> Result<(Project, i32), Response> {
    let proj = match db.get_project_by_id(project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Err(not_found(format!("Project {} not found", project_id))),
        Err(e) => return Err(internal_error(e.to_string())),
    };
    let eff = db.effective_access_level(user, project_id).unwrap_or(0);
    let is_global_manager = user.access_level >= 70;
    if eff < 10 && !is_global_manager {
        return Err(not_found(format!("Project {} not found", project_id)));
    }
    if proj.enabled == 0
        && user.access_level < 90
        && db
            .list_project_user_access_map(project_id)
            .map_err(|_| internal_error("Cannot load project membership"))?
            .get(&user.id)
            .is_some_and(|level| *level < 70)
    {
        return Err(forbidden("Project access override denies management"));
    }
    if !is_global_manager || (eff < 70 && proj.enabled != 0) {
        return Err(forbidden(
            "Manager (70) or higher access required for this project",
        ));
    }
    let effective_mgr = if is_global_manager && proj.enabled == 0 {
        user.access_level
    } else {
        eff
    };
    Ok((proj, effective_mgr))
}

// ─── Projects CRUD ──────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct RestCreateProjectPayload {
    pub name: String,
    pub status: Option<IdOrNameInput>,
    pub view_state: Option<IdOrNameInput>,
    pub enabled: Option<bool>,
    pub description: Option<String>,
    pub inherit_global: Option<bool>,
    pub access_min: Option<IdOrNameInput>,
}

pub async fn rest_create_project(
    State(db): State<Db>,
    auth: ApiAuth,
    Json(payload): Json<RestCreateProjectPayload>,
) -> Response {
    if auth.user.access_level < 70 {
        return forbidden("Manager (70) or higher access required to create projects");
    }

    let trimmed_name = payload.name.trim();
    if trimmed_name.is_empty() || trimmed_name.chars().count() > 128 {
        return bad_request("Project name must be between 1 and 128 characters");
    }

    let status = match payload.status {
        Some(ref s) => match s.resolve_project_status() {
            Ok(v) => v,
            Err(e) => return bad_request(e),
        },
        None => ProjectStatus::Development as i32,
    };
    let view_state = match payload.view_state {
        Some(ref v) => match v.resolve_view_state() {
            Ok(val) => val,
            Err(e) => return bad_request(e),
        },
        None => ViewState::Public as i32,
    };
    let access_min = match payload.access_min {
        Some(ref a) => match a.resolve_access_level() {
            Ok(val) => val,
            Err(e) => return bad_request(e),
        },
        None => AccessLevel::Viewer as i32,
    };

    let enabled = payload.enabled.unwrap_or(true);
    let inherit_global = payload.inherit_global.unwrap_or(true);
    let description = payload.description.unwrap_or_default();

    let proj_id = match db.create_project(
        trimmed_name,
        status,
        view_state,
        &description,
        inherit_global,
    ) {
        Ok(id) => id,
        Err(e) => return map_db_write_err(e),
    };

    if !enabled {
        if let Err(e) = db.update_project(
            proj_id,
            trimmed_name,
            status,
            false,
            view_state,
            &description,
            inherit_global,
        ) {
            return internal_error(e);
        }
    }
    if access_min != 10 {
        if let Err(e) = db.set_project_access_min(proj_id, access_min) {
            return internal_error(e);
        }
    }

    match db.get_project_by_id(proj_id) {
        Ok(Some(proj)) => (
            StatusCode::CREATED,
            Json(json!({ "project": serialize_project(&db, &proj) })),
        )
            .into_response(),
        Ok(None) => internal_error("Created project could not be loaded"),
        Err(e) => internal_error(e.to_string()),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RestUpdateProjectPayload {
    pub name: Option<String>,
    pub status: Option<IdOrNameInput>,
    pub view_state: Option<IdOrNameInput>,
    pub enabled: Option<bool>,
    pub description: Option<String>,
    pub inherit_global: Option<bool>,
    pub access_min: Option<IdOrNameInput>,
}

pub async fn rest_update_project(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestUpdateProjectPayload>,
) -> Response {
    let (existing, _) = match check_project_manager(&db, &auth.user, id) {
        Ok(v) => v,
        Err(res) => return res,
    };

    let name = match payload.name {
        Some(ref n) => {
            let t = n.trim();
            if t.is_empty() || t.chars().count() > 128 {
                return bad_request("Project name must be between 1 and 128 characters");
            }
            t.to_string()
        }
        None => existing.name.clone(),
    };

    let status = match payload.status {
        Some(ref s) => match s.resolve_project_status() {
            Ok(v) => v,
            Err(e) => return bad_request(e),
        },
        None => existing.status,
    };
    let view_state = match payload.view_state {
        Some(ref v) => match v.resolve_view_state() {
            Ok(val) => val,
            Err(e) => return bad_request(e),
        },
        None => existing.view_state,
    };
    let access_min = match payload.access_min {
        Some(ref a) => match a.resolve_access_level() {
            Ok(val) => Some(val),
            Err(e) => return bad_request(e),
        },
        None => None,
    };

    let enabled = payload.enabled.unwrap_or(existing.enabled != 0);
    let inherit_global = payload
        .inherit_global
        .unwrap_or(existing.inherit_global != 0);
    let description = payload.description.unwrap_or(existing.description);

    if let Err(e) = db.update_project(
        id,
        &name,
        status,
        enabled,
        view_state,
        &description,
        inherit_global,
    ) {
        return map_db_write_err(e);
    }

    if let Some(min_lvl) = access_min {
        if let Err(e) = db.set_project_access_min(id, min_lvl) {
            return internal_error(e);
        }
    }

    match db.get_project_by_id(id) {
        Ok(Some(proj)) => Json(json!({ "project": serialize_project(&db, &proj) })).into_response(),
        Ok(None) => not_found(format!("Project {} not found", id)),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_delete_project(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }
    match db.delete_project(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => bad_request(e),
    }
}

// ─── Project Versions CRUD ──────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
pub struct VersionsListQuery {
    pub released: Option<bool>,
    pub obsolete: Option<bool>,
}

pub async fn rest_list_project_versions(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Query(q): Query<VersionsListQuery>,
) -> Response {
    if let Err(res) = check_project_view(&db, &auth.user, id) {
        return res;
    }

    let versions = match db.list_versions(id) {
        Ok(list) => list,
        Err(e) => return internal_error(e.to_string()),
    };

    let filtered: Vec<Value> = versions
        .iter()
        .filter(|v| q.released.map(|r| (v.released != 0) == r).unwrap_or(true))
        .filter(|v| q.obsolete.map(|o| (v.obsolete != 0) == o).unwrap_or(true))
        .map(serialize_version)
        .collect();

    Json(json!({ "versions": filtered })).into_response()
}

#[derive(Debug, Deserialize)]
pub struct RestCreateVersionPayload {
    #[serde(alias = "version")]
    pub name: String,
    pub description: Option<String>,
    pub released: Option<bool>,
    pub obsolete: Option<bool>,
    #[serde(alias = "date_order")]
    pub timestamp: Option<TimestampInput>,
}

pub async fn rest_create_project_version(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestCreateVersionPayload>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }

    let trimmed = payload.name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return bad_request("Version name must be between 1 and 64 characters");
    }

    let date_order = match payload.timestamp {
        Some(ref t) => match t.resolve() {
            Ok(v) => v,
            Err(e) => return bad_request(e),
        },
        None => None,
    };

    let ver_id = match db.add_version_with_order(
        id,
        trimmed,
        payload.description.as_deref().unwrap_or(""),
        payload.released.unwrap_or(false),
        payload.obsolete.unwrap_or(false),
        date_order,
    ) {
        Ok(vid) => vid,
        Err(e) => return map_db_write_err(e),
    };

    match db.get_version_by_id(ver_id) {
        Ok(Some(v)) => (
            StatusCode::CREATED,
            Json(json!({ "version": serialize_version(&v) })),
        )
            .into_response(),
        Ok(None) => internal_error("Created version could not be loaded"),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_get_project_version(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, version_id)): Path<(i64, i64)>,
) -> Response {
    if let Err(res) = check_project_view(&db, &auth.user, id) {
        return res;
    }

    match db.get_version_by_id(version_id) {
        Ok(Some(v)) if v.project_id == id => {
            Json(json!({ "version": serialize_version(&v) })).into_response()
        }
        Ok(_) => not_found(format!(
            "Version {} not found in project {}",
            version_id, id
        )),
        Err(e) => internal_error(e.to_string()),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RestUpdateVersionPayload {
    #[serde(alias = "version")]
    pub name: Option<String>,
    pub description: Option<String>,
    pub released: Option<bool>,
    pub obsolete: Option<bool>,
    #[serde(alias = "date_order")]
    pub timestamp: Option<TimestampInput>,
}

pub async fn rest_update_project_version(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, version_id)): Path<(i64, i64)>,
    Json(payload): Json<RestUpdateVersionPayload>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }

    let existing = match db.get_version_by_id(version_id) {
        Ok(Some(v)) if v.project_id == id => v,
        Ok(_) => {
            return not_found(format!(
                "Version {} not found in project {}",
                version_id, id
            ))
        }
        Err(e) => return internal_error(e.to_string()),
    };

    let name = match payload.name {
        Some(ref n) => {
            let t = n.trim();
            if t.is_empty() || t.chars().count() > 64 {
                return bad_request("Version name must be between 1 and 64 characters");
            }
            t.to_string()
        }
        None => existing.version.clone(),
    };

    let date_order = match payload.timestamp {
        Some(ref t) => match t.resolve() {
            Ok(v) => v,
            Err(e) => return bad_request(e),
        },
        None => None,
    };

    let description = payload.description.unwrap_or(existing.description);
    let released = payload.released.unwrap_or(existing.released != 0);
    let obsolete = payload.obsolete.unwrap_or(existing.obsolete != 0);

    if let Err(e) = db.update_version_with_order(
        version_id,
        &name,
        &description,
        released,
        obsolete,
        date_order,
    ) {
        return map_db_write_err(e);
    }

    match db.get_version_by_id(version_id) {
        Ok(Some(v)) => Json(json!({ "version": serialize_version(&v) })).into_response(),
        Ok(None) => not_found(format!("Version {} not found", version_id)),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_delete_project_version(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, version_id)): Path<(i64, i64)>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }

    match db.get_version_by_id(version_id) {
        Ok(Some(v)) if v.project_id == id => {}
        Ok(_) => {
            return not_found(format!(
                "Version {} not found in project {}",
                version_id, id
            ))
        }
        Err(e) => return internal_error(e.to_string()),
    }

    match db.delete_version(version_id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => bad_request(e),
    }
}

// ─── Project Subprojects CRUD ───────────────────────────────────────────────

fn serialize_subproject(child: &Project, inherit_parent: bool) -> Value {
    let status_name = ProjectStatus::from_i32(child.status)
        .map(|s| s.as_str())
        .unwrap_or("development");
    let vs_name = ViewState::from_i32(child.view_state)
        .map(|v| v.as_str())
        .unwrap_or("public");
    json!({
        "project": {
            "id": child.id,
            "name": child.name,
            "status": enum_obj(child.status, status_name),
            "enabled": child.enabled != 0,
            "view_state": enum_obj(child.view_state, vs_name)
        },
        "inherit_parent": inherit_parent
    })
}

pub async fn rest_list_subprojects(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    if let Err(res) = check_project_view(&db, &auth.user, id) {
        return res;
    }

    let subprojects = match db.list_subprojects(id) {
        Ok(list) => list,
        Err(e) => return internal_error(e.to_string()),
    };

    let visible: Vec<Value> = subprojects
        .iter()
        .filter(|(child, _)| db.effective_access_level(&auth.user, child.id).unwrap_or(0) >= 10)
        .map(|(child, inherit)| serialize_subproject(child, *inherit))
        .collect();

    Json(json!({ "subprojects": visible })).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct RestAddSubprojectPayload {
    pub project: Option<IdOrNameInput>,
    pub project_id: Option<i64>,
    pub child_id: Option<i64>,
    pub inherit_parent: Option<bool>,
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn resolve_subproject_child_id(
    db: &Db,
    payload: &RestAddSubprojectPayload,
) -> Result<i64, Response> {
    if let Some(cid) = payload.project_id.or(payload.child_id) {
        return if cid > 0 {
            Ok(cid)
        } else {
            Err(bad_request("Subproject id must be positive"))
        };
    }
    if let Some(ref proj_ref) = payload.project {
        if let Some(cid) = proj_ref.as_id_opt() {
            return if cid > 0 {
                Ok(cid)
            } else {
                Err(bad_request("Subproject project.id must be positive"))
            };
        }
        if let Some(name) = proj_ref.as_name_opt() {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(bad_request("Subproject project.name cannot be empty"));
            }
            let all = db
                .list_all_projects()
                .map_err(|e| internal_error(e.to_string()))?;
            if let Some(found) = all
                .into_iter()
                .find(|p| p.name.eq_ignore_ascii_case(trimmed))
            {
                return Ok(found.id);
            }
            return Err(not_found(format!("Project '{}' not found", trimmed)));
        }
    }
    Err(bad_request(
        "project.id, project.name, project_id, or child_id is required",
    ))
}

pub async fn rest_add_subproject(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestAddSubprojectPayload>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }

    let child_id = match resolve_subproject_child_id(&db, &payload) {
        Ok(cid) => cid,
        Err(res) => return res,
    };

    let child = match db.get_project_by_id(child_id) {
        Ok(Some(p)) => p,
        Ok(None) => return not_found(format!("Subproject {} not found", child_id)),
        Err(e) => return internal_error(e.to_string()),
    };

    if child.enabled == 0 {
        if let Err(response) = check_project_manager(&db, &auth.user, child_id) {
            return response;
        }
    } else if db.effective_access_level(&auth.user, child_id).unwrap_or(0) < 10 {
        return forbidden("You do not have access to the target subproject");
    }

    let inherit_parent = payload.inherit_parent.unwrap_or(true);
    if let Err(e) = db.add_subproject(id, child_id, inherit_parent) {
        return bad_request(e);
    }

    (
        StatusCode::CREATED,
        Json(json!({ "subproject": serialize_subproject(&child, inherit_parent) })),
    )
        .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct RestUpdateSubprojectPayload {
    pub inherit_parent: bool,
}

pub async fn rest_update_subproject(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, subproject_id)): Path<(i64, i64)>,
    Json(payload): Json<RestUpdateSubprojectPayload>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }

    let existing_child = match db.list_subprojects(id) {
        Ok(list) => list.into_iter().find(|(c, _)| c.id == subproject_id),
        Err(e) => return internal_error(e.to_string()),
    };

    let (child, _) = match existing_child {
        Some(pair) => pair,
        None => {
            return not_found(format!(
                "Subproject {} is not linked to project {}",
                subproject_id, id
            ))
        }
    };

    if let Err(e) = db.add_subproject(id, subproject_id, payload.inherit_parent) {
        return bad_request(e);
    }

    Json(json!({
        "subproject": serialize_subproject(&child, payload.inherit_parent)
    }))
    .into_response()
}

pub async fn rest_remove_subproject(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, subproject_id)): Path<(i64, i64)>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }

    let linked = match db.list_subprojects(id) {
        Ok(list) => list.iter().any(|(c, _)| c.id == subproject_id),
        Err(e) => return internal_error(e.to_string()),
    };
    if !linked {
        return not_found(format!(
            "Subproject {} is not linked to project {}",
            subproject_id, id
        ));
    }

    match db.remove_subproject(id, subproject_id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => bad_request(e),
    }
}

// ─── Project Users & Handlers ───────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
pub struct ProjectUsersQuery {
    pub include_inherited: Option<bool>,
    pub all: Option<bool>,
    pub access_level: Option<i32>,
}

fn serialize_project_member(u: &User, project_access: i32, include_email: bool) -> Value {
    let mut obj = json!({
        "id": u.id,
        "name": u.username,
        "real_name": u.realname,
        "enabled": u.enabled != 0,
        "access_level": enum_obj(project_access, access_level_name(project_access))
    });
    if include_email {
        if let Some(map) = obj.as_object_mut() {
            map.insert("email".to_string(), json!(u.email));
        }
    }
    obj
}

pub async fn rest_list_project_users(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Query(q): Query<ProjectUsersQuery>,
) -> Response {
    if let Err(res) = check_project_view(&db, &auth.user, id) {
        return res;
    }
    let caller_eff = db.effective_access_level(&auth.user, id).unwrap_or(0);
    let can_see_email = caller_eff >= 55 || auth.user.access_level >= 70;

    let include_all =
        q.include_inherited.unwrap_or(false) || q.all.unwrap_or(false) || q.access_level.is_some();

    let users_json: Vec<Value> = if include_all {
        let min_lvl = q.access_level.unwrap_or(10).max(10);
        let users = match db.list_assignable_users_for_project(id, min_lvl) {
            Ok(list) => list,
            Err(e) => return internal_error(e.to_string()),
        };
        let access_map = match db.list_project_user_access_map(id) {
            Ok(map) => map,
            Err(e) => return internal_error(e.to_string()),
        };
        users
            .iter()
            .map(|u| {
                let eff = if u.access_level >= 90 {
                    90
                } else {
                    access_map.get(&u.id).copied().unwrap_or(u.access_level)
                };
                serialize_project_member(u, eff, can_see_email || u.id == auth.user.id)
            })
            .collect()
    } else {
        let members = match db.list_project_users(id) {
            Ok(list) => list,
            Err(e) => return internal_error(e.to_string()),
        };
        members
            .iter()
            .map(|(u, lvl)| {
                serialize_project_member(u, *lvl, can_see_email || u.id == auth.user.id)
            })
            .collect()
    };

    Json(json!({ "users": users_json })).into_response()
}

#[derive(Debug, Deserialize)]
pub struct RestUpsertProjectUserPayload {
    pub user_id: Option<i64>,
    pub username: Option<String>,
    pub user: Option<IdOrNameInput>,
    pub access_level: IdOrNameInput,
}

#[derive(Debug, Deserialize)]
pub struct RestUpdateProjectUserAccessPayload {
    pub access_level: IdOrNameInput,
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn resolve_target_user_from_project_payload(
    db: &Db,
    payload: &RestUpsertProjectUserPayload,
) -> Result<User, Response> {
    if let Some(uid) = payload.user_id {
        return match db.get_user_by_id(uid) {
            Ok(Some(u)) => Ok(u),
            Ok(None) => Err(not_found(format!("User {} not found", uid))),
            Err(e) => Err(internal_error(e.to_string())),
        };
    }
    if let Some(ref uname) = payload.username {
        let trimmed = uname.trim();
        if trimmed.is_empty() {
            return Err(bad_request("username cannot be empty"));
        }
        return match db.get_user_by_username(trimmed) {
            Ok(Some(u)) => Ok(u),
            Ok(None) => Err(not_found(format!("User '{}' not found", trimmed))),
            Err(e) => Err(internal_error(e.to_string())),
        };
    }
    if let Some(ref uref) = payload.user {
        if let Some(uid) = uref.as_id_opt() {
            return match db.get_user_by_id(uid) {
                Ok(Some(u)) => Ok(u),
                Ok(None) => Err(not_found(format!("User {} not found", uid))),
                Err(e) => Err(internal_error(e.to_string())),
            };
        }
        if let Some(uname) = uref.as_name_opt() {
            let trimmed = uname.trim();
            if trimmed.is_empty() {
                return Err(bad_request("user.name cannot be empty"));
            }
            return match db.get_user_by_username(trimmed) {
                Ok(Some(u)) => Ok(u),
                Ok(None) => Err(not_found(format!("User '{}' not found", trimmed))),
                Err(e) => Err(internal_error(e.to_string())),
            };
        }
    }
    Err(bad_request(
        "user_id, username, or user {id|name} is required",
    ))
}

fn apply_project_user_membership(
    db: &Db,
    actor: &User,
    project_id: i64,
    target_user: &User,
    level_input: &IdOrNameInput,
    created_status: StatusCode,
) -> Response {
    let (_, caller_mgr_lvl) = match check_project_manager(db, actor, project_id) {
        Ok(v) => v,
        Err(res) => return res,
    };

    let target_level = match level_input.resolve_access_level() {
        Ok(lvl) => lvl,
        Err(e) => return bad_request(e),
    };

    if actor.access_level < 90 && target_level > caller_mgr_lvl.min(actor.access_level) {
        return forbidden("Cannot assign an access level higher than your own");
    }

    if let Err(e) = db.set_project_user(project_id, target_user.id, target_level) {
        return bad_request(e);
    }

    (
        created_status,
        Json(json!({
            "project_id": project_id,
            "user": serialize_project_member(target_user, target_level, true)
        })),
    )
        .into_response()
}

pub async fn rest_upsert_project_user(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestUpsertProjectUserPayload>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }
    let target_user = match resolve_target_user_from_project_payload(&db, &payload) {
        Ok(u) => u,
        Err(res) => return res,
    };
    apply_project_user_membership(
        &db,
        &auth.user,
        id,
        &target_user,
        &payload.access_level,
        StatusCode::CREATED,
    )
}

pub async fn rest_upsert_project_user_by_id(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, user_id)): Path<(i64, i64)>,
    Json(payload): Json<RestUpdateProjectUserAccessPayload>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }
    let target_user = match db.get_user_by_id(user_id) {
        Ok(Some(u)) => u,
        Ok(None) => return not_found(format!("User {} not found", user_id)),
        Err(e) => return internal_error(e.to_string()),
    };
    apply_project_user_membership(
        &db,
        &auth.user,
        id,
        &target_user,
        &payload.access_level,
        StatusCode::OK,
    )
}

pub async fn rest_remove_project_user(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, user_id)): Path<(i64, i64)>,
) -> Response {
    if let Err(res) = check_project_manager(&db, &auth.user, id) {
        return res;
    }

    let exists = match db.list_project_users(id) {
        Ok(list) => list.iter().any(|(u, _)| u.id == user_id),
        Err(e) => return internal_error(e.to_string()),
    };
    if !exists {
        return not_found(format!(
            "User {} is not a member of project {}",
            user_id, id
        ));
    }

    match db.remove_project_user(id, user_id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => bad_request(e),
    }
}

pub async fn rest_list_project_handlers(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    let caller_eff = if id > 0 {
        if let Err(res) = check_project_view(&db, &auth.user, id) {
            return res;
        }
        db.effective_access_level(&auth.user, id).unwrap_or(0)
    } else if id == 0 {
        auth.user.access_level
    } else {
        return bad_request("Invalid project id");
    };

    let thresholds = db.get_workflow_thresholds(id, 0);
    let handlers = match db.list_assignable_users_for_project(id, thresholds.handle_bug) {
        Ok(list) => list,
        Err(e) => return internal_error(e.to_string()),
    };
    let access_map = db.list_project_user_access_map(id).unwrap_or_default();
    let can_see_email = caller_eff >= 55 || auth.user.access_level >= 70;

    let handlers_json: Vec<Value> = handlers
        .iter()
        .map(|u| {
            let eff = access_map.get(&u.id).copied().unwrap_or(u.access_level);
            serialize_project_member(u, eff, can_see_email || u.id == auth.user.id)
        })
        .collect();

    Json(json!({ "handlers": handlers_json })).into_response()
}

// ─── Users CRUD, Reset & Tokens ─────────────────────────────────────────────

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn resolve_user_identifier(db: &Db, id_or_name: &str) -> Result<Option<User>, Response> {
    let trimmed = id_or_name.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if let Ok(uid) = trimmed.parse::<i64>() {
        if uid <= 0 {
            return Ok(None);
        }
        return db
            .get_user_by_id(uid)
            .map_err(|e| internal_error(e.to_string()));
    }
    db.get_user_by_username(trimmed)
        .map_err(|e| internal_error(e.to_string()))
}

fn validate_username(username: &str) -> Result<String, String> {
    let trimmed = username.trim();
    if trimmed.is_empty() {
        return Err("Username cannot be empty".to_string());
    }
    if trimmed.chars().count() > 32 {
        return Err("Username cannot exceed 32 characters".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
    {
        return Err(
            "Username contains invalid characters. Only ASCII letters, numbers, '.', '_' and '-' are allowed".to_string(),
        );
    }
    if trimmed.eq_ignore_ascii_case("me")
        || trimmed.eq_ignore_ascii_case("reset")
        || trimmed.eq_ignore_ascii_case("tokens")
    {
        return Err(format!("Reserved username '{}' cannot be used", trimmed));
    }
    Ok(trimmed.to_string())
}

fn validate_optional_email(email: &str) -> Result<String, String> {
    let trimmed = email.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.chars().any(char::is_whitespace) || !trimmed.contains('@') || !trimmed.contains('.')
    {
        return Err("Invalid email address format".to_string());
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Default, Deserialize)]
pub struct UsersListQuery {
    pub search: Option<String>,
    pub enabled: Option<bool>,
    pub prefix: Option<String>,
}

pub async fn rest_list_users(
    State(db): State<Db>,
    auth: ApiAuth,
    Query(q): Query<UsersListQuery>,
) -> Response {
    if auth.user.access_level < 90 {
        return forbidden("Administrator (90) access required to list users");
    }

    let search = q.search.as_deref().filter(|s| !s.trim().is_empty());
    let enabled_only = q.enabled.unwrap_or(false);
    let prefix = q.prefix.as_deref().filter(|s| !s.trim().is_empty());

    let users = match db.list_users_filtered(search, enabled_only, prefix) {
        Ok(list) => list,
        Err(e) => return internal_error(e.to_string()),
    };

    let users_json: Vec<Value> = users.iter().map(|u| serialize_user(u, true)).collect();
    Json(json!({ "users": users_json })).into_response()
}

#[derive(Debug, Deserialize)]
pub struct RestCreateUserPayload {
    #[serde(alias = "name")]
    pub username: String,
    #[serde(alias = "realname")]
    pub real_name: Option<String>,
    pub email: Option<String>,
    pub password: Option<String>,
    pub access_level: Option<IdOrNameInput>,
    pub enabled: Option<bool>,
    pub protected: Option<bool>,
}

pub async fn rest_create_user(
    State(db): State<Db>,
    auth: ApiAuth,
    Json(payload): Json<RestCreateUserPayload>,
) -> Response {
    if auth.user.access_level < 90 {
        return forbidden("Administrator (90) access required to create users");
    }

    let username = match validate_username(&payload.username) {
        Ok(u) => u,
        Err(e) => return bad_request(e),
    };
    let email = match validate_optional_email(payload.email.as_deref().unwrap_or("")) {
        Ok(e) => e,
        Err(e) => return bad_request(e),
    };
    let access_level = match payload.access_level {
        Some(ref a) => match a.resolve_access_level() {
            Ok(lvl) => lvl,
            Err(e) => return bad_request(e),
        },
        None => AccessLevel::Reporter as i32,
    };

    let password = match payload.password {
        Some(pw) => {
            if pw.trim().is_empty() || pw.len() < 6 {
                return bad_request("Password must be at least 6 characters long");
            }
            pw
        }
        None => generate_cookie_string(),
    };

    let realname = payload.real_name.unwrap_or_default().trim().to_string();
    let enabled = payload.enabled.unwrap_or(true);
    let protected = payload.protected.unwrap_or(false);

    if let Ok(users) = db.list_users_filtered(Some(&username), false, None) {
        if users
            .iter()
            .any(|u| u.username.eq_ignore_ascii_case(&username))
        {
            return conflict(format!("Username '{}' already exists", username));
        }
    }

    let db_clone = db.clone();
    let uname_clone = username.clone();
    let create_res = tokio::task::spawn_blocking(move || {
        db_clone.create_user(
            &uname_clone,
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

    let uid = match create_res {
        Ok(id) => id,
        Err(e) => return map_db_write_err(e),
    };

    match db.get_user_by_id(uid) {
        Ok(Some(u)) => (
            StatusCode::CREATED,
            Json(json!({ "user": serialize_user(&u, true) })),
        )
            .into_response(),
        Ok(None) => internal_error("Created user could not be loaded"),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_get_user(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id_or_name): Path<String>,
) -> Response {
    let target = match resolve_user_identifier(&db, &id_or_name) {
        Ok(Some(u)) => u,
        Ok(None) => return not_found(format!("User '{}' not found", id_or_name)),
        Err(res) => return res,
    };

    if auth.user.access_level < 90 && auth.user.id != target.id {
        return forbidden("Administrator access required to view other users");
    }

    Json(json!({ "users": [serialize_user(&target, true)] })).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct RestUpdateUserPayload {
    #[serde(alias = "realname")]
    pub real_name: Option<String>,
    pub email: Option<String>,
    pub password: Option<String>,
    pub access_level: Option<IdOrNameInput>,
    pub enabled: Option<bool>,
    pub protected: Option<bool>,
}

pub async fn rest_update_user(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id_or_name): Path<String>,
    Json(payload): Json<RestUpdateUserPayload>,
) -> Response {
    let target = match resolve_user_identifier(&db, &id_or_name) {
        Ok(Some(u)) => u,
        Ok(None) => return not_found(format!("User '{}' not found", id_or_name)),
        Err(res) => return res,
    };

    let is_admin = auth.user.access_level >= 90;
    if !is_admin && auth.user.id != target.id {
        return forbidden("Administrator access required to update other users");
    }

    if !is_admin
        && (payload.access_level.is_some()
            || payload.enabled.is_some()
            || payload.protected.is_some())
    {
        return forbidden(
            "Administrator access required to modify access_level, enabled, or protected flags",
        );
    }

    if !is_admin && (payload.password.is_some() || payload.email.is_some()) {
        return forbidden("Use the verified account workflow to change email or password");
    }
    let realname = payload
        .real_name
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| target.realname.clone());

    let email = match payload.email {
        Some(ref raw) => match validate_optional_email(raw) {
            Ok(e) => e,
            Err(e) => return bad_request(e),
        },
        None => target.email.clone(),
    };

    let new_password = match payload.password {
        Some(ref pw) if !pw.is_empty() => {
            if pw.trim().is_empty() || pw.len() < 6 {
                return bad_request("Password must be at least 6 characters long");
            }
            Some(pw.clone())
        }
        Some(_) => return bad_request("Password cannot be empty"),
        None => None,
    };

    let access_level = match payload.access_level {
        Some(ref a) => match a.resolve_access_level() {
            Ok(lvl) => lvl,
            Err(e) => return bad_request(e),
        },
        None => target.access_level,
    };

    let enabled = payload.enabled.unwrap_or(target.enabled != 0);
    let protected = payload.protected.unwrap_or(target.protected != 0);

    if target.protected == 1
        && (new_password.is_some() || access_level != target.access_level || !enabled)
    {
        return forbidden("Cannot modify password, access level, or disable a protected user");
    }

    if target.id == auth.user.id && (access_level < auth.user.access_level || !enabled) {
        return bad_request("Cannot demote or disable your own account");
    }

    let db_clone = db.clone();
    let tid = target.id;
    let update_res = tokio::task::spawn_blocking(move || {
        db_clone.update_user(
            tid,
            &realname,
            &email,
            new_password.as_deref(),
            access_level,
            enabled,
            protected,
        )
    })
    .await
    .unwrap_or_else(|_| Err("Update user task failed".to_string()));

    if let Err(e) = update_res {
        return bad_request(e);
    }

    match db.get_user_by_id(target.id) {
        Ok(Some(u)) => Json(json!({ "user": serialize_user(&u, true) })).into_response(),
        Ok(None) => not_found(format!("User {} not found", target.id)),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_delete_user(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id_or_name): Path<String>,
) -> Response {
    if auth.user.access_level < 90 {
        return forbidden("Administrator (90) access required to delete users");
    }

    let target = match resolve_user_identifier(&db, &id_or_name) {
        Ok(Some(u)) => u,
        Ok(None) => return not_found(format!("User '{}' not found", id_or_name)),
        Err(res) => return res,
    };

    if target.id == auth.user.id {
        return bad_request("Cannot delete your own account");
    }

    if target.protected == 1 {
        return forbidden("Cannot delete a protected user");
    }

    match db.delete_user(target.id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => bad_request(e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RestResetUserPayload {
    pub password: Option<String>,
    pub token: Option<String>,
    pub identifier: Option<String>,
    pub username: Option<String>,
    pub email: Option<String>,
}

async fn perform_user_reset(db: &Db, target: &User, direct_password: Option<String>) -> Response {
    if target.protected == 1 {
        return forbidden("Cannot reset password of a protected user");
    }

    if let Some(pw) = direct_password {
        if pw.trim().is_empty() || pw.len() < 6 {
            return bad_request("Password must be at least 6 characters long");
        }
        let db_upd = db.clone();
        let u = target.clone();
        let res = tokio::task::spawn_blocking(move || {
            db_upd.update_user(
                u.id,
                &u.realname,
                &u.email,
                Some(&pw),
                u.access_level,
                u.enabled == 1,
                u.protected == 1,
            )
        })
        .await
        .unwrap_or_else(|_| Err("Password reset task failed".to_string()));

        if let Err(e) = res {
            return bad_request(e);
        }
        let _ = db.invalidate_user_tokens(target.id, "password_reset");
        let _ = db.unlock_user(target.id);
        return Json(json!({
            "reset": true,
            "user_id": target.id,
            "password_updated": true
        }))
        .into_response();
    }

    if target.enabled == 0 {
        return bad_request("Cannot send password reset for a disabled user");
    }

    let raw_token = match db.create_user_token(target.id, "password_reset", "", 3600) {
        Ok(t) => t,
        Err(e) => return internal_error(e.to_string()),
    };

    let mut email_queued = false;
    if !target.email.trim().is_empty() {
        let link = format!(
            "{}/verify_reset_page?token={}",
            db.base_url().trim_end_matches('/'),
            crate::models::url_encode(&raw_token)
        );
        let body = format!(
            "Hello {},\n\nA password reset was requested for your account. Visit:\n{}\n\nThis link expires in 60 minutes.\n",
            target.username, link
        );
        if db
            .queue_direct_email(&target.email, "MantisBT Password Reset", &body)
            .is_ok()
        {
            email_queued = true;
        }
    }

    Json(json!({
        "reset": true,
        "user_id": target.id,
        "email_queued": email_queued
    }))
    .into_response()
}

pub async fn rest_reset_user_password(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id_or_name): Path<String>,
    body: Bytes,
) -> Response {
    let payload: RestResetUserPayload = if body.is_empty() {
        RestResetUserPayload::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(p) => p,
            Err(e) => return bad_request(format!("Invalid JSON payload: {}", e)),
        }
    };

    let target = match resolve_user_identifier(&db, &id_or_name) {
        Ok(Some(u)) => u,
        Ok(None) => return not_found(format!("User '{}' not found", id_or_name)),
        Err(res) => return res,
    };

    if auth.user.access_level < 90 && auth.user.id != target.id {
        return forbidden("Administrator access required to reset another user's password");
    }

    if payload.password.is_some() && auth.user.access_level < 90 {
        return forbidden("A verified reset token is required to set a password");
    }
    perform_user_reset(&db, &target, payload.password).await
}

pub async fn rest_reset_user_self_or_lookup(
    State(db): State<Db>,
    auth: ApiAuth,
    Json(payload): Json<RestResetUserPayload>,
) -> Response {
    if let Some(ref raw_token) = payload.token {
        let token = raw_token.trim();
        let pw = match payload.password {
            Some(ref p) if !p.trim().is_empty() && p.len() >= 6 => p.clone(),
            Some(_) => return bad_request("Password must be at least 6 characters long"),
            None => return bad_request("password is required when redeeming a reset token"),
        };
        if token.is_empty() {
            return bad_request("Reset token cannot be empty");
        }
        let valid_tok = match db.get_valid_user_token(token, "password_reset") {
            Ok(Some(t)) => t,
            Ok(None) => return bad_request("Invalid or expired password reset token"),
            Err(e) => return internal_error(e.to_string()),
        };
        if auth.user.access_level < 90 && valid_tok.user_id != auth.user.id {
            return forbidden("Cannot redeem another user's password reset token");
        }
        let target = match db.get_user_by_id(valid_tok.user_id) {
            Ok(Some(u)) => u,
            Ok(None) => return not_found("User account not found"),
            Err(e) => return internal_error(e.to_string()),
        };
        if target.protected == 1 {
            return forbidden("Cannot reset password of a protected user");
        }
        if !matches!(db.consume_user_token(token, "password_reset"), Ok(Some(_))) {
            return bad_request("Invalid or expired password reset token");
        }
        return perform_user_reset(&db, &target, Some(pw)).await;
    }

    let ident = payload
        .identifier
        .as_deref()
        .or(payload.username.as_deref())
        .or(payload.email.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let target = if let Some(ident_str) = ident {
        let found = db
            .get_user_by_username(ident_str)
            .ok()
            .flatten()
            .or_else(|| {
                db.get_user_by_email_case_insensitive(ident_str)
                    .ok()
                    .flatten()
            });
        match found {
            Some(u) => u,
            None => return not_found(format!("User '{}' not found", ident_str)),
        }
    } else {
        auth.user.clone()
    };

    if auth.user.access_level < 90 && target.id != auth.user.id {
        return forbidden("Administrator access required to reset another user's password");
    }

    if payload.password.is_some() && auth.user.access_level < 90 {
        return forbidden("A verified reset token is required to set a password");
    }
    perform_user_reset(&db, &target, payload.password).await
}

// ─── User API Tokens CRUD ───────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct RestCreateTokenPayload {
    pub name: String,
    pub scope: Option<String>,
}

fn list_tokens_for_target(db: &Db, actor: &User, target: &User) -> Response {
    if actor.access_level < 90 && actor.id != target.id {
        return forbidden("Administrator access required to view another user's tokens");
    }
    match db.list_api_tokens(target.id) {
        Ok(tokens) => {
            let list: Vec<Value> = tokens.iter().map(serialize_token).collect();
            let mut res = Json(json!({ "tokens": list })).into_response();
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-store, private"),
            );
            res
        }
        Err(e) => internal_error(e.to_string()),
    }
}

fn create_token_for_target(
    db: &Db,
    actor: &User,
    target: &User,
    payload: RestCreateTokenPayload,
) -> Response {
    if actor.access_level < 90 && actor.id != target.id {
        return forbidden("Administrator access required to create tokens for another user");
    }
    if target.access_level < 25 {
        return forbidden("Reporter (25) or higher access level required to create API tokens");
    }

    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return bad_request("Token name must be between 1 and 64 characters");
    }
    let scope = match payload.scope.as_deref().map(str::trim) {
        None | Some("") => "api".to_string(),
        Some(s) => s.to_ascii_lowercase(),
    };
    if scope != "api" && scope != "rss" {
        return bad_request("Invalid token scope. Expected 'api' or 'rss'");
    }

    match db.create_api_token_with_scope(target.id, name, &scope) {
        Ok((id, raw_token)) => {
            let mut res = (
                StatusCode::CREATED,
                Json(json!({
                    "id": id,
                    "user_id": target.id,
                    "name": name,
                    "scope": scope,
                    "token": raw_token
                })),
            )
                .into_response();
            res.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-store, private"),
            );
            res
        }
        Err(e) => map_db_write_err(e),
    }
}

fn revoke_token_for_target(db: &Db, actor: &User, target: &User, token_id: i64) -> Response {
    if actor.access_level < 90 && actor.id != target.id {
        return forbidden("Administrator access required to revoke another user's tokens");
    }
    match db.revoke_api_token(token_id, target.id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => not_found(format!(
            "Token {} not found for user {}",
            token_id, target.id
        )),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_list_my_tokens(State(db): State<Db>, auth: ApiAuth) -> Response {
    list_tokens_for_target(&db, &auth.user, &auth.user)
}

pub async fn rest_create_my_token(
    State(db): State<Db>,
    auth: ApiAuth,
    Json(payload): Json<RestCreateTokenPayload>,
) -> Response {
    create_token_for_target(&db, &auth.user, &auth.user, payload)
}

pub async fn rest_revoke_my_token(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(token_id): Path<i64>,
) -> Response {
    revoke_token_for_target(&db, &auth.user, &auth.user, token_id)
}

pub async fn rest_list_user_tokens(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id_or_name): Path<String>,
) -> Response {
    let target = match resolve_user_identifier(&db, &id_or_name) {
        Ok(Some(u)) => u,
        Ok(None) => return not_found(format!("User '{}' not found", id_or_name)),
        Err(res) => return res,
    };
    list_tokens_for_target(&db, &auth.user, &target)
}

pub async fn rest_create_user_token(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id_or_name): Path<String>,
    Json(payload): Json<RestCreateTokenPayload>,
) -> Response {
    let target = match resolve_user_identifier(&db, &id_or_name) {
        Ok(Some(u)) => u,
        Ok(None) => return not_found(format!("User '{}' not found", id_or_name)),
        Err(res) => return res,
    };
    create_token_for_target(&db, &auth.user, &target, payload)
}

pub async fn rest_revoke_user_token(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id_or_name, token_id)): Path<(String, i64)>,
) -> Response {
    let target = match resolve_user_identifier(&db, &id_or_name) {
        Ok(Some(u)) => u,
        Ok(None) => return not_found(format!("User '{}' not found", id_or_name)),
        Err(res) => return res,
    };
    revoke_token_for_target(&db, &auth.user, &target, token_id)
}

// ─── Saved Filters CRUD ─────────────────────────────────────────────────────

fn filter_manager_access(db: &Db, user: &User, project_id: i64) -> i32 {
    if project_id > 0 {
        db.effective_access_level(user, project_id).unwrap_or(0)
    } else {
        user.access_level
    }
}

fn has_filter_reporter_access(db: &Db, user: &User, project_id: i64) -> bool {
    if project_id > 0 {
        db.effective_access_level(user, project_id).unwrap_or(0) >= 25
    } else if user.access_level >= 25 {
        true
    } else {
        db.list_visible_projects(user)
            .unwrap_or_default()
            .into_iter()
            .filter(|(p, _)| p.enabled != 0)
            .any(|(p, _)| db.effective_access_level(user, p.id).unwrap_or(0) >= 25)
    }
}

fn sanitize_bug_filter_for_user(
    db: &Db,
    user: &User,
    project_id: i64,
    mut bf: BugFilter,
) -> BugFilter {
    bf.project_id = if project_id > 0 {
        Some(project_id)
    } else {
        None
    };
    bf.match_type = if bf.match_type == FILTER_MATCH_ANY {
        FILTER_MATCH_ANY
    } else {
        FILTER_MATCH_ALL
    };
    let allowed_cf_ids: HashSet<i64> = db
        .list_accessible_custom_fields_for_user(user, project_id)
        .unwrap_or_default()
        .into_iter()
        .filter(|cf| cf.filter_by != 0)
        .map(|cf| cf.id)
        .collect();
    bf.retain_custom_fields(&allowed_cf_ids);
    let keys: Vec<i64> = bf
        .custom_fields
        .keys()
        .copied()
        .take(MAX_FILTER_CUSTOM_FIELDS)
        .collect();
    bf.custom_fields.retain(|k, v| {
        if !keys.contains(k) {
            return false;
        }
        v.truncate(MAX_FILTER_VALUES_PER_FIELD);
        !v.is_empty()
    });
    bf
}

fn serialize_saved_filter(db: &Db, user: &User, sf: &SavedFilter, mut bf: BugFilter) -> Value {
    let allowed_cf_ids: HashSet<i64> = db
        .list_accessible_custom_fields_for_user(user, sf.project_id)
        .unwrap_or_default()
        .into_iter()
        .filter(|cf| cf.filter_by != 0)
        .map(|cf| cf.id)
        .collect();
    bf.retain_custom_fields(&allowed_cf_ids);
    json!({
        "id": sf.id,
        "name": sf.name,
        "user_id": sf.user_id,
        "project_id": sf.project_id,
        "project": { "id": sf.project_id },
        "is_public": sf.is_public != 0,
        "filter": bf
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct FiltersListQuery {
    pub project_id: Option<i64>,
}

pub async fn rest_list_filters(
    State(db): State<Db>,
    auth: ApiAuth,
    Query(q): Query<FiltersListQuery>,
) -> Response {
    let project_id = q.project_id.unwrap_or(0).max(0);
    if project_id > 0 {
        if let Err(res) = check_project_view(&db, &auth.user, project_id) {
            return res;
        }
    }

    let filters = match db.list_visible_filters_for_user(&auth.user, project_id) {
        Ok(list) => list,
        Err(e) => return internal_error(e.to_string()),
    };

    let mut out = Vec::with_capacity(filters.len());
    for sf in filters {
        let bf: BugFilter = serde_json::from_str(&sf.filter_string).unwrap_or_default();
        out.push(serialize_saved_filter(&db, &auth.user, &sf, bf));
    }
    Json(json!({ "filters": out })).into_response()
}

pub async fn rest_get_filter(State(db): State<Db>, auth: ApiAuth, Path(id): Path<i64>) -> Response {
    let (sf, bf) = match db.get_filter(id) {
        Ok(Some(pair)) => pair,
        Ok(None) => return not_found(format!("Filter {} not found", id)),
        Err(e) => return internal_error(e.to_string()),
    };

    if sf.project_id > 0
        && db
            .effective_access_level(&auth.user, sf.project_id)
            .unwrap_or(0)
            < 10
    {
        return forbidden("You do not have access to this filter's project");
    }
    if sf.is_public == 0 && sf.user_id != auth.user.id {
        return forbidden("Private saved filters can only be viewed by their owner");
    }

    Json(json!({ "filters": [serialize_saved_filter(&db, &auth.user, &sf, bf)] })).into_response()
}

#[derive(Debug, Deserialize)]
pub struct RestCreateFilterPayload {
    pub name: String,
    pub project_id: Option<i64>,
    pub project: Option<IdOrNameInput>,
    pub is_public: Option<bool>,
    #[serde(alias = "criteria")]
    pub filter: Option<BugFilter>,
}

#[allow(clippy::result_large_err)]
fn resolve_optional_filter_project_id(
    db: &Db,
    project_id: Option<i64>,
    project: Option<&IdOrNameInput>,
) -> Result<Option<i64>, Response> {
    if let Some(pid) = project_id {
        return Ok(Some(pid));
    }
    let Some(proj_ref) = project else {
        return Ok(None);
    };
    if let Some(pid) = proj_ref.as_id_opt() {
        return Ok(Some(pid));
    }
    if let Some(name) = proj_ref.as_name_opt() {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(bad_request("project.name cannot be empty"));
        }
        let all = db
            .list_all_projects()
            .map_err(|e| internal_error(e.to_string()))?;
        if let Some(found) = all
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(trimmed))
        {
            return Ok(Some(found.id));
        }
        return Err(not_found(format!("Project '{}' not found", trimmed)));
    }
    Err(bad_request("project requires id or name"))
}

pub async fn rest_create_filter(
    State(db): State<Db>,
    auth: ApiAuth,
    Json(payload): Json<RestCreateFilterPayload>,
) -> Response {
    let project_id =
        match resolve_optional_filter_project_id(&db, payload.project_id, payload.project.as_ref())
        {
            Ok(opt) => opt.unwrap_or(0),
            Err(res) => return res,
        };
    if project_id < 0 {
        return bad_request("project_id must be >= 0");
    }
    if project_id > 0 {
        if let Err(res) = check_project_view(&db, &auth.user, project_id) {
            return res;
        }
    }
    if !has_filter_reporter_access(&db, &auth.user, project_id) {
        return forbidden("Reporter (25) or higher access required to save filters");
    }

    let is_public = payload.is_public.unwrap_or(false);
    if is_public && filter_manager_access(&db, &auth.user, project_id) < 70 {
        return forbidden("Manager (70) or higher access required to create public filters");
    }

    let bf = sanitize_bug_filter_for_user(
        &db,
        &auth.user,
        project_id,
        payload.filter.unwrap_or_default(),
    );

    let fid = match db.save_filter(auth.user.id, project_id, is_public, &payload.name, &bf) {
        Ok(id) => id,
        Err(e) => return bad_request(e),
    };

    match db.get_filter(fid) {
        Ok(Some((sf, loaded_bf))) => (
            StatusCode::CREATED,
            Json(json!({ "filter": serialize_saved_filter(&db, &auth.user, &sf, loaded_bf) })),
        )
            .into_response(),
        Ok(None) => internal_error("Created filter could not be loaded"),
        Err(e) => internal_error(e.to_string()),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RestUpdateFilterPayload {
    pub name: Option<String>,
    pub project_id: Option<i64>,
    pub project: Option<IdOrNameInput>,
    pub is_public: Option<bool>,
    #[serde(alias = "criteria")]
    pub filter: Option<BugFilter>,
}

pub async fn rest_update_filter(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestUpdateFilterPayload>,
) -> Response {
    let (sf, existing_bf) = match db.get_filter(id) {
        Ok(Some(pair)) => pair,
        Ok(None) => return not_found(format!("Filter {} not found", id)),
        Err(e) => return internal_error(e.to_string()),
    };

    if sf.project_id > 0
        && db
            .effective_access_level(&auth.user, sf.project_id)
            .unwrap_or(0)
            < 10
    {
        return forbidden("You do not have access to this filter's project");
    }
    if !has_filter_reporter_access(&db, &auth.user, sf.project_id) {
        return forbidden("Reporter access required to manage saved filters");
    }

    let cur_proj_mgr = filter_manager_access(&db, &auth.user, sf.project_id) >= 70;
    if sf.is_public == 0 {
        if sf.user_id != auth.user.id {
            return forbidden("Private saved filters can only be edited by their owner");
        }
    } else if sf.user_id != auth.user.id && !cur_proj_mgr {
        return forbidden("Cannot edit another user's public filter");
    }

    let new_project_id =
        match resolve_optional_filter_project_id(&db, payload.project_id, payload.project.as_ref())
        {
            Ok(opt) => opt.unwrap_or(sf.project_id),
            Err(res) => return res,
        };
    if new_project_id < 0 {
        return bad_request("project_id must be >= 0");
    }
    if new_project_id > 0 {
        if let Err(res) = check_project_view(&db, &auth.user, new_project_id) {
            return res;
        }
    }
    if !has_filter_reporter_access(&db, &auth.user, new_project_id) {
        return forbidden("Reporter access required on the destination project");
    }

    let can_toggle_public =
        sf.user_id == auth.user.id && filter_manager_access(&db, &auth.user, new_project_id) >= 70;
    let new_is_public = match payload.is_public {
        Some(requested) => {
            if requested != (sf.is_public != 0) && !can_toggle_public {
                return forbidden(
                    "Only the filter owner with Manager privileges may change filter visibility",
                );
            }
            requested
        }
        None => sf.is_public != 0,
    };

    if new_is_public
        && new_project_id != sf.project_id
        && filter_manager_access(&db, &auth.user, new_project_id) < 70
    {
        return forbidden(
            "Manager access required on the destination project to keep a filter public",
        );
    }

    let new_name = payload.name.unwrap_or_else(|| sf.name.clone());
    let next_bf = sanitize_bug_filter_for_user(
        &db,
        &auth.user,
        new_project_id,
        payload.filter.unwrap_or(existing_bf),
    );

    if let Err(e) = db.update_filter(id, &new_name, new_is_public, new_project_id, Some(&next_bf)) {
        return bad_request(e);
    }

    match db.get_filter(id) {
        Ok(Some((updated_sf, loaded_bf))) => Json(json!({
            "filter": serialize_saved_filter(&db, &auth.user, &updated_sf, loaded_bf)
        }))
        .into_response(),
        Ok(None) => not_found(format!("Filter {} not found", id)),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_delete_filter(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    let (sf, _) = match db.get_filter(id) {
        Ok(Some(pair)) => pair,
        Ok(None) => return not_found(format!("Filter {} not found", id)),
        Err(e) => return internal_error(e.to_string()),
    };

    if sf.project_id > 0
        && db
            .effective_access_level(&auth.user, sf.project_id)
            .unwrap_or(0)
            < 10
    {
        return forbidden("You do not have access to this filter's project");
    }

    if sf.is_public == 0 {
        if sf.user_id != auth.user.id && auth.user.access_level < 90 {
            return forbidden(
                "Private saved filters can only be deleted by their owner or an Administrator",
            );
        }
    } else if sf.user_id != auth.user.id
        && filter_manager_access(&db, &auth.user, sf.project_id) < 70
    {
        return forbidden("Cannot delete another user's public filter");
    }

    match db.delete_filter(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => internal_error(e.to_string()),
    }
}

// ─── Configuration CRUD ─────────────────────────────────────────────────────

fn is_manager_project_config_key(config_id: &str) -> bool {
    matches!(
        config_id.trim(),
        CONFIG_WORKFLOW_THRESHOLDS | CONFIG_WORKFLOW_TRANSITIONS | CONFIG_EMAIL_NOTIFICATIONS
    )
}

fn can_manage_config_entry(
    db: &Db,
    user: &User,
    config_id: &str,
    project_id: i64,
    user_id: i64,
) -> bool {
    if user.access_level >= 90 {
        return true;
    }
    project_id > 0
        && user_id == 0
        && is_manager_project_config_key(config_id)
        && db.effective_access_level(user, project_id).unwrap_or(0) >= 70
}

fn serialize_config_entry(cfg: &Config) -> Value {
    if is_sensitive_config_key(&cfg.config_id) {
        return json!({
            "config_id": cfg.config_id,
            "option": cfg.config_id,
            "project_id": cfg.project_id,
            "user_id": cfg.user_id,
            "access_reqd": cfg.access_reqd,
            "type": cfg.config_type,
            "value": Value::Null,
            "raw_value": "********",
            "redacted": true
        });
    }

    let typed_val = match cfg.config_type {
        CONFIG_TYPE_INT => cfg
            .value
            .trim()
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or_else(|_| Value::String(cfg.value.clone())),
        CONFIG_TYPE_COMPLEX => serde_json::from_str::<Value>(&cfg.value)
            .unwrap_or_else(|_| Value::String(cfg.value.clone())),
        _ => Value::String(cfg.value.clone()),
    };

    json!({
        "config_id": cfg.config_id,
        "option": cfg.config_id,
        "project_id": cfg.project_id,
        "user_id": cfg.user_id,
        "access_reqd": cfg.access_reqd,
        "type": cfg.config_type,
        "value": typed_val,
        "raw_value": cfg.value
    })
}

fn validate_config_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return Err("config_id must be between 1 and 64 characters".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("config_id contains invalid control characters".to_string());
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ConfigTypeInput {
    Code(i32),
    Name(String),
}

impl ConfigTypeInput {
    fn resolve(&self) -> Result<i32, String> {
        match self {
            Self::Code(c) => match *c {
                CONFIG_TYPE_INT | CONFIG_TYPE_STRING | CONFIG_TYPE_COMPLEX => Ok(*c),
                _ => Err(format!(
                    "Invalid config type {}. Expected 1 (int), 2 (string), or 3 (complex)",
                    c
                )),
            },
            Self::Name(s) => match s.trim().to_ascii_lowercase().as_str() {
                "int" | "integer" => Ok(CONFIG_TYPE_INT),
                "string" | "str" => Ok(CONFIG_TYPE_STRING),
                "complex" | "json" => Ok(CONFIG_TYPE_COMPLEX),
                other => Err(format!("Invalid config type '{}'", other)),
            },
        }
    }
}

fn resolve_config_type_and_value(
    explicit_type: Option<&ConfigTypeInput>,
    raw_value: &Value,
) -> Result<(i32, String), String> {
    let config_type = match explicit_type {
        Some(t) => t.resolve()?,
        None => match raw_value {
            Value::Number(n) if n.as_i64().is_some() => CONFIG_TYPE_INT,
            Value::String(_) => CONFIG_TYPE_STRING,
            _ => CONFIG_TYPE_COMPLEX,
        },
    };

    match config_type {
        CONFIG_TYPE_INT => {
            if let Some(n) = raw_value.as_i64() {
                Ok((CONFIG_TYPE_INT, n.to_string()))
            } else if let Some(s) = raw_value.as_str() {
                let parsed = s
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| "Value must be a valid integer for Integer config type")?;
                Ok((CONFIG_TYPE_INT, parsed.to_string()))
            } else {
                Err("Value must be a valid integer for Integer config type".to_string())
            }
        }
        CONFIG_TYPE_COMPLEX => {
            if let Some(s) = raw_value.as_str() {
                let trimmed = s.trim();
                serde_json::from_str::<Value>(trimmed)
                    .map_err(|_| "Value must be valid JSON for Complex config type")?;
                Ok((CONFIG_TYPE_COMPLEX, trimmed.to_string()))
            } else {
                let serialized = serde_json::to_string(raw_value).map_err(|e| e.to_string())?;
                Ok((CONFIG_TYPE_COMPLEX, serialized))
            }
        }
        _ => {
            let s = match raw_value {
                Value::String(text) => text.trim().to_string(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            Ok((CONFIG_TYPE_STRING, s))
        }
    }
}

fn find_exact_config(
    db: &Db,
    config_id: &str,
    project_id: i64,
    user_id: i64,
) -> rusqlite::Result<Option<Config>> {
    let rows = db.list_configs(Some(project_id), Some(user_id), None)?;
    Ok(rows.into_iter().find(|c| c.config_id == config_id))
}

pub async fn rest_list_configs(
    State(db): State<Db>,
    auth: ApiAuth,
    RawQuery(raw_q): RawQuery,
) -> Response {
    let pairs = raw_q.as_deref().map(parse_query_pairs).unwrap_or_default();

    let mut options: Vec<String> = Vec::new();
    let mut filter_config_id: Option<String> = None;
    let mut project_id: Option<i64> = None;
    let mut user_id: Option<i64> = None;
    let mut effective = false;

    for (raw_k, v) in pairs {
        let k = raw_k.strip_suffix("[]").unwrap_or(&raw_k);
        let trimmed = v.trim();
        match k {
            "option" => {
                if !trimmed.is_empty() {
                    options.push(trimmed.to_string());
                }
            }
            "config_id" => {
                if !trimmed.is_empty() {
                    filter_config_id = Some(trimmed.to_string());
                }
            }
            "project_id" => {
                if !trimmed.is_empty() {
                    match trimmed.parse::<i64>() {
                        Ok(pid) if pid >= 0 => project_id = Some(pid),
                        _ => return bad_request("project_id must be a non-negative integer"),
                    }
                }
            }
            "user_id" => {
                if !trimmed.is_empty() {
                    match trimmed.parse::<i64>() {
                        Ok(uid) if uid >= 0 => user_id = Some(uid),
                        _ => return bad_request("user_id must be a non-negative integer"),
                    }
                }
            }
            "effective" => {
                effective = trimmed == "1" || trimmed.eq_ignore_ascii_case("true");
            }
            _ => {}
        }
    }

    let is_admin = auth.user.access_level >= 90;
    if !is_admin {
        let pid = project_id.unwrap_or(0);
        let uid = user_id.unwrap_or(0);
        if pid <= 0 || uid != 0 || db.effective_access_level(&auth.user, pid).unwrap_or(0) < 70 {
            return forbidden("Administrator access required to inspect global or user configs");
        }
    }

    if !options.is_empty() || effective {
        let pid = project_id.unwrap_or(0);
        let uid = user_id.unwrap_or(0);
        let keys = if !options.is_empty() {
            options
        } else if let Some(cid) = filter_config_id {
            vec![cid]
        } else {
            return bad_request("option or config_id is required when effective=true");
        };

        let mut out = Vec::new();
        for key in keys {
            if !is_admin && !is_manager_project_config_key(&key) {
                return forbidden(format!(
                    "Administrator access required to read config '{}'",
                    key
                ));
            }
            match db.get_effective_config(&key, pid, uid) {
                Ok(Some(cfg)) => out.push(serialize_config_entry(&cfg)),
                Ok(None) => {}
                Err(e) => return internal_error(e.to_string()),
            }
        }
        return Json(json!({ "configs": out })).into_response();
    }

    let configs = match db.list_configs(
        project_id,
        if is_admin { user_id } else { Some(0) },
        filter_config_id.as_deref(),
    ) {
        Ok(list) => list,
        Err(e) => return internal_error(e.to_string()),
    };

    let filtered: Vec<Value> = configs
        .iter()
        .filter(|c| is_admin || is_manager_project_config_key(&c.config_id))
        .map(serialize_config_entry)
        .collect();

    Json(json!({ "configs": filtered })).into_response()
}

pub async fn rest_get_config(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(config_id): Path<String>,
    Query(q): Query<ConfigKeyQuery>,
) -> Response {
    let cid = match validate_config_id(&config_id) {
        Ok(c) => c,
        Err(e) => return bad_request(e),
    };
    let pid = q.project_id.unwrap_or(0);
    let uid = q.user_id.unwrap_or(0);
    if pid < 0 || uid < 0 {
        return bad_request("project_id and user_id must be >= 0");
    }

    if !can_manage_config_entry(&db, &auth.user, &cid, pid, uid) {
        return forbidden("Insufficient access to view this configuration entry");
    }

    let use_effective = q.effective.unwrap_or(false);
    let cfg_opt = if use_effective {
        db.get_effective_config(&cid, pid, uid)
    } else {
        find_exact_config(&db, &cid, pid, uid)
    };

    match cfg_opt {
        Ok(Some(cfg)) => Json(json!({ "config": serialize_config_entry(&cfg) })).into_response(),
        Ok(None) => not_found(format!(
            "Config '{}' not found for project {} user {}",
            cid, pid, uid
        )),
        Err(e) => internal_error(e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub struct RestSetConfigPayload {
    #[serde(alias = "option")]
    pub config_id: Option<String>,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
    #[serde(alias = "type")]
    pub config_type: Option<ConfigTypeInput>,
    pub access_reqd: Option<IdOrNameInput>,
    pub value: Value,
}

fn save_config_common(
    db: &Db,
    actor: &User,
    config_id: &str,
    payload: &RestSetConfigPayload,
) -> Response {
    let cid = match validate_config_id(config_id) {
        Ok(c) => c,
        Err(e) => return bad_request(e),
    };
    let pid = payload.project_id.unwrap_or(0);
    let uid = payload.user_id.unwrap_or(0);
    if pid < 0 || uid < 0 {
        return bad_request("project_id and user_id must be >= 0");
    }

    if !can_manage_config_entry(db, actor, &cid, pid, uid) {
        return forbidden("Insufficient access to modify this configuration entry");
    }

    if pid > 0 {
        match db.get_project_by_id(pid) {
            Ok(Some(_)) => {}
            Ok(None) => return not_found(format!("Project {} not found", pid)),
            Err(e) => return internal_error(e.to_string()),
        }
    }
    if uid > 0 {
        match db.get_user_by_id(uid) {
            Ok(Some(_)) => {}
            Ok(None) => return not_found(format!("User {} not found", uid)),
            Err(e) => return internal_error(e.to_string()),
        }
    }

    let (config_type, stored_val) =
        match resolve_config_type_and_value(payload.config_type.as_ref(), &payload.value) {
            Ok(v) => v,
            Err(e) => return bad_request(e),
        };

    let access_reqd = match payload.access_reqd {
        Some(ref a) => match a.resolve_access_level() {
            Ok(lvl) => lvl,
            Err(e) => return bad_request(e),
        },
        None => {
            if is_manager_project_config_key(&cid) {
                70
            } else {
                90
            }
        }
    };

    if let Err(e) = db.set_config_entry(&cid, pid, uid, access_reqd, config_type, &stored_val) {
        return internal_error(e.to_string());
    }

    match find_exact_config(db, &cid, pid, uid) {
        Ok(Some(cfg)) => Json(json!({ "config": serialize_config_entry(&cfg) })).into_response(),
        Ok(None) => internal_error("Saved configuration entry could not be loaded"),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_set_config(
    State(db): State<Db>,
    auth: ApiAuth,
    Json(payload): Json<RestSetConfigPayload>,
) -> Response {
    let cid = match payload.config_id.as_deref() {
        Some(c) => c.to_string(),
        None => return bad_request("config_id (or option) is required"),
    };
    save_config_common(&db, &auth.user, &cid, &payload)
}

pub async fn rest_set_config_by_id(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(config_id): Path<String>,
    Json(payload): Json<RestSetConfigPayload>,
) -> Response {
    save_config_common(&db, &auth.user, &config_id, &payload)
}

#[derive(Debug, Default, Deserialize)]
pub struct ConfigKeyQuery {
    #[serde(alias = "option")]
    pub config_id: Option<String>,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
    pub effective: Option<bool>,
}

fn delete_config_common(
    db: &Db,
    actor: &User,
    config_id: &str,
    project_id: i64,
    user_id: i64,
) -> Response {
    let cid = match validate_config_id(config_id) {
        Ok(c) => c,
        Err(e) => return bad_request(e),
    };
    if project_id < 0 || user_id < 0 {
        return bad_request("project_id and user_id must be >= 0");
    }

    if !can_manage_config_entry(db, actor, &cid, project_id, user_id) {
        return forbidden("Insufficient access to delete this configuration entry");
    }

    match find_exact_config(db, &cid, project_id, user_id) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return not_found(format!(
                "Config '{}' not found for project {} user {}",
                cid, project_id, user_id
            ))
        }
        Err(e) => return internal_error(e.to_string()),
    }

    match db.delete_config(&cid, project_id, user_id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => internal_error(e.to_string()),
    }
}

pub async fn rest_delete_config_query(
    State(db): State<Db>,
    auth: ApiAuth,
    Query(q): Query<ConfigKeyQuery>,
    body: Bytes,
) -> Response {
    let body_key: ConfigKeyQuery = if body.is_empty() {
        ConfigKeyQuery::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => return bad_request(format!("Invalid JSON payload: {}", e)),
        }
    };

    let cid = match q.config_id.or(body_key.config_id) {
        Some(c) => c,
        None => return bad_request("config_id (or option) is required"),
    };
    let pid = q.project_id.or(body_key.project_id).unwrap_or(0);
    let uid = q.user_id.or(body_key.user_id).unwrap_or(0);

    delete_config_common(&db, &auth.user, &cid, pid, uid)
}

pub async fn rest_delete_config_by_id(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(config_id): Path<String>,
    Query(q): Query<ConfigKeyQuery>,
) -> Response {
    let pid = q.project_id.unwrap_or(0);
    let uid = q.user_id.unwrap_or(0);
    delete_config_common(&db, &auth.user, &config_id, pid, uid)
}

// ─── Router ─────────────────────────────────────────────────────────────────

pub fn router() -> Router<Db> {
    Router::new()
        // Projects (GET /api/rest/projects and GET /api/rest/projects/:id are in controllers::api)
        .route("/api/rest/projects", post(rest_create_project))
        .route(
            "/api/rest/projects/:id",
            patch(rest_update_project)
                .put(rest_update_project)
                .delete(rest_delete_project),
        )
        // Project Versions
        .route(
            "/api/rest/projects/:id/versions",
            get(rest_list_project_versions).post(rest_create_project_version),
        )
        .route(
            "/api/rest/projects/:id/versions/:version_id",
            get(rest_get_project_version)
                .patch(rest_update_project_version)
                .put(rest_update_project_version)
                .delete(rest_delete_project_version),
        )
        // Project Subprojects
        .route(
            "/api/rest/projects/:id/subprojects",
            get(rest_list_subprojects).post(rest_add_subproject),
        )
        .route(
            "/api/rest/projects/:id/subprojects/:subproject_id",
            patch(rest_update_subproject)
                .put(rest_update_subproject)
                .delete(rest_remove_subproject),
        )
        // Project Users & Handlers
        .route(
            "/api/rest/projects/:id/users",
            get(rest_list_project_users)
                .post(rest_upsert_project_user)
                .put(rest_upsert_project_user),
        )
        .route(
            "/api/rest/projects/:id/users/:user_id",
            put(rest_upsert_project_user_by_id)
                .patch(rest_upsert_project_user_by_id)
                .delete(rest_remove_project_user),
        )
        .route(
            "/api/rest/projects/:id/handlers",
            get(rest_list_project_handlers),
        )
        // Users, Resets & Tokens (GET /api/rest/users/me is in controllers::api)
        .route(
            "/api/rest/users",
            get(rest_list_users).post(rest_create_user),
        )
        .route(
            "/api/rest/users/reset",
            post(rest_reset_user_self_or_lookup),
        )
        .route(
            "/api/rest/users/tokens",
            get(rest_list_my_tokens).post(rest_create_my_token),
        )
        .route(
            "/api/rest/users/tokens/:token_id",
            delete(rest_revoke_my_token),
        )
        .route(
            "/api/rest/users/me/tokens",
            get(rest_list_my_tokens).post(rest_create_my_token),
        )
        .route("/api/rest/users/me/token", post(rest_create_my_token))
        .route(
            "/api/rest/users/me/tokens/:token_id",
            delete(rest_revoke_my_token),
        )
        .route(
            "/api/rest/users/:id",
            get(rest_get_user)
                .patch(rest_update_user)
                .put(rest_update_user)
                .delete(rest_delete_user),
        )
        .route(
            "/api/rest/users/:id/reset",
            put(rest_reset_user_password).post(rest_reset_user_password),
        )
        .route(
            "/api/rest/users/:id/tokens",
            get(rest_list_user_tokens).post(rest_create_user_token),
        )
        .route("/api/rest/users/:id/token", post(rest_create_user_token))
        .route(
            "/api/rest/users/:id/tokens/:token_id",
            delete(rest_revoke_user_token),
        )
        // Saved Filters
        .route(
            "/api/rest/filters",
            get(rest_list_filters).post(rest_create_filter),
        )
        .route(
            "/api/rest/filters/:id",
            get(rest_get_filter)
                .patch(rest_update_filter)
                .put(rest_update_filter)
                .delete(rest_delete_filter),
        )
        // Configuration
        .route(
            "/api/rest/config",
            get(rest_list_configs)
                .post(rest_set_config)
                .put(rest_set_config)
                .patch(rest_set_config)
                .delete(rest_delete_config_query),
        )
        .route(
            "/api/rest/config/:config_id",
            get(rest_get_config)
                .put(rest_set_config_by_id)
                .patch(rest_set_config_by_id)
                .delete(rest_delete_config_by_id),
        )
}

#[cfg(test)]
#[path = "rest_resources_test.rs"]
mod tests;
