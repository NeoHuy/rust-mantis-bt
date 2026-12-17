use super::common::{
    enum_obj, json_error, load_viewable_bug, resolve_or_create_tag_id, resolve_priority,
    resolve_reproducibility, resolve_resolution, resolve_severity, resolve_status,
    resolve_user_ref, resolve_view_state, validate_tag_input, IdNameRef, RestTagInput,
    ValidatedTag,
};
use super::issue_extras::{serialize_visible_monitors, serialize_visible_relationships};
use crate::auth::ApiAuth;
use crate::controllers::bugs::{resolve_bug_filter_for_user, FilterResolveError};
use crate::db::{BugCreateExtras, Db};
use crate::models::{
    parse_query_pairs, resolve_possible_values, sort_bugs, validate_custom_field_value,
    BugPriority, BugReproducibility, BugResolution, BugSeverity, BugStatus, BugUpdate, CustomField,
    ListBugsQuery, User, ViewState, ACCESS_DEVELOPER, ACCESS_REPORTER,
};
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Deserialize, Default)]
pub struct IssuesListQuery {
    pub project_id: Option<i64>,
    pub page: Option<usize>,
    pub page_size: Option<usize>,
    #[serde(default)]
    pub filter_id: Option<i64>,
    #[serde(default)]
    pub select: Option<String>,
}

#[derive(Deserialize, Default, Serialize, Clone, Debug)]
pub struct RestCustomFieldInput {
    pub field: IdNameRef,
    #[serde(default)]
    pub value: Value,
}

#[derive(Deserialize)]
pub struct RestCreateIssuePayload {
    pub files: Option<Vec<super::issue_files::JsonFileInput>>,
    pub summary: String,
    pub description: Option<String>,
    pub steps_to_reproduce: Option<String>,
    pub additional_information: Option<String>,
    pub project: IdNameRef,
    pub category: Option<IdNameRef>,
    pub handler: Option<IdNameRef>,
    pub priority: Option<IdNameRef>,
    pub severity: Option<IdNameRef>,
    pub reproducibility: Option<IdNameRef>,
    pub view_state: Option<IdNameRef>,
    pub version: Option<String>,
    pub target_version: Option<String>,
    pub os: Option<String>,
    pub os_build: Option<String>,
    pub platform: Option<String>,
    pub build: Option<String>,
    pub due_date: Option<i64>,
    pub sticky: Option<bool>,
    pub custom_fields: Option<Vec<RestCustomFieldInput>>,
    pub tags: Option<Vec<RestTagInput>>,
}

#[derive(Deserialize, Default)]
pub struct RestPatchIssuePayload {
    pub summary: Option<String>,
    pub description: Option<String>,
    pub steps_to_reproduce: Option<String>,
    pub additional_information: Option<String>,
    pub category: Option<IdNameRef>,
    pub status: Option<IdNameRef>,
    pub resolution: Option<IdNameRef>,
    pub handler: Option<IdNameRef>,
    pub priority: Option<IdNameRef>,
    pub severity: Option<IdNameRef>,
    pub reproducibility: Option<IdNameRef>,
    pub view_state: Option<IdNameRef>,
    pub version: Option<String>,
    pub target_version: Option<String>,
    pub fixed_in_version: Option<String>,
    pub os: Option<String>,
    pub os_build: Option<String>,
    pub platform: Option<String>,
    pub build: Option<String>,
    pub due_date: Option<i64>,
    pub sticky: Option<bool>,
    #[serde(alias = "last_updated")]
    pub updated_at: Option<i64>,
    pub custom_fields: Option<Vec<RestCustomFieldInput>>,
    pub tags: Option<Vec<RestTagInput>>,
}

fn parse_select_fields(raw_query: Option<&str>) -> Option<HashSet<String>> {
    let raw = raw_query?;
    let mut fields = HashSet::new();
    for (k, v) in parse_query_pairs(raw) {
        if k == "select" || k == "select[]" {
            for part in v.split(',') {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    fields.insert(trimmed.to_string());
                }
            }
        }
    }
    if fields.is_empty() {
        None
    } else {
        Some(fields)
    }
}

fn apply_select_projection(mut issue_val: Value, select: Option<&HashSet<String>>) -> Value {
    if let Some(fields) = select {
        if let Some(obj) = issue_val.as_object_mut() {
            obj.retain(|k, _| fields.contains(k));
        }
    }
    issue_val
}

pub fn serialize_issue_json(db: &Db, bug_id: i64, user: &User, user_access: i32) -> Option<Value> {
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
        .list_bugnotes(b.id, user_access)
        .unwrap_or_default()
        .into_iter()
        .map(|n| {
            let n_vs = ViewState::from_i32(n.view_state)
                .map(|s| s.as_str())
                .unwrap_or("public");
            let n_rep_name = db
                .get_user_by_id(n.reporter_id)
                .ok()
                .flatten()
                .map(|u| u.username)
                .unwrap_or_default();
            json!({
                "id": n.id,
                "reporter": { "id": n.reporter_id, "name": n_rep_name },
                "text": n.note,
                "view_state": enum_obj(n.view_state, n_vs),
                "time_tracking": n.time_tracking,
                "created_at": n.date_submitted,
                "updated_at": n.last_modified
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
                "content_type": f.file_type,
                "created_at": f.date_added,
                "user_id": f.user_id
            })
        })
        .collect();

    let monitors = serialize_visible_monitors(db, b.id, user.id, user_access);
    let relationships = serialize_visible_relationships(db, user, b.id);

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
        "os": b.os,
        "os_build": b.os_build,
        "platform": b.platform,
        "build": b.build,
        "sticky": b.sticky != 0,
        "due_date": b.due_date,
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
        "monitors": monitors,
        "relationships": relationships,
        "created_at": b.date_submitted,
        "updated_at": b.last_updated
    }))
}

pub async fn rest_list_issues(
    State(db): State<Db>,
    auth: ApiAuth,
    Query(q): Query<IssuesListQuery>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let list_q = ListBugsQuery::from_raw_query(raw_query.as_deref());
    let select_fields = parse_select_fields(raw_query.as_deref()).or_else(|| {
        q.select.as_deref().and_then(|s| {
            let set: HashSet<String> = s
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(String::from)
                .collect();
            if set.is_empty() {
                None
            } else {
                Some(set)
            }
        })
    });

    if let Some(fid) = list_q.filter_id.or(q.filter_id) {
        if fid <= 0 {
            return json_error(StatusCode::BAD_REQUEST, "Invalid filter_id");
        }
    }

    if let Some(pid) = q.project_id.or(list_q.project_id).filter(|&p| p > 0) {
        match db.get_project_by_id(pid) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return json_error(StatusCode::NOT_FOUND, format!("Project #{} not found", pid))
            }
            Err(e) => {
                return json_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Database error: {}", e),
                )
            }
        }
        if db.effective_access_level(&auth.user, pid).unwrap_or(0) < 10 {
            return json_error(
                StatusCode::FORBIDDEN,
                "You do not have access to this project",
            );
        }
    }

    let filter = match resolve_bug_filter_for_user(&db, &auth.user, 0, &list_q) {
        Ok(f) => f,
        Err(FilterResolveError::Forbidden(msg)) => return json_error(StatusCode::FORBIDDEN, msg),
        Err(FilterResolveError::NotFound(msg)) => return json_error(StatusCode::NOT_FOUND, msg),
        Err(FilterResolveError::Internal(msg)) => {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, msg)
        }
    };

    let mut bugs = match db.filter_bugs(&filter, &auth.user) {
        Ok(b) => b,
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to query issues: {}", e),
            )
        }
    };

    let effective_sort = list_q
        .sort
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(filter.sort.as_deref());
    let effective_dir = list_q
        .dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(filter.dir.as_deref());
    sort_bugs(&mut bugs, effective_sort, effective_dir);

    let page_size = q.page_size.or(filter.per_page).unwrap_or(50).clamp(1, 500);
    let page = q.page.unwrap_or(1).max(1);
    let start = (page - 1) * page_size;

    let mut issues_json = Vec::new();
    for b in bugs.into_iter().skip(start).take(page_size) {
        let eff = db
            .effective_access_level(&auth.user, b.project_id)
            .unwrap_or(0);
        if let Some(val) = serialize_issue_json(&db, b.id, &auth.user, eff) {
            issues_json.push(apply_select_projection(val, select_fields.as_ref()));
        }
    }

    Json(json!({ "issues": issues_json })).into_response()
}

pub async fn rest_get_issue(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    RawQuery(raw_query): RawQuery,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let select_fields = parse_select_fields(raw_query.as_deref());

    match serialize_issue_json(&db, id, &auth.user, eff) {
        Some(issue) => Json(json!({
            "issues": [apply_select_projection(issue, select_fields.as_ref())]
        }))
        .into_response(),
        None => json_error(StatusCode::NOT_FOUND, "Issue not found"),
    }
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn cf_json_value_to_string(v: &Value) -> Result<String, Response> {
    match v {
        Value::Null => Ok(String::new()),
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(if *b { "1".to_string() } else { String::new() }),
        Value::Array(items) => {
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(s) => {
                        let t = s.trim();
                        if !t.is_empty() {
                            parts.push(t.to_string());
                        }
                    }
                    Value::Number(n) => parts.push(n.to_string()),
                    Value::Bool(b) => parts.push(if *b { "1" } else { "0" }.to_string()),
                    _ => {
                        return Err(json_error(
                            StatusCode::BAD_REQUEST,
                            "Custom field array elements must be scalar values",
                        ))
                    }
                }
            }
            Ok(parts.join("|"))
        }
        Value::Object(_) => Err(json_error(
            StatusCode::BAD_REQUEST,
            "Custom field value must be a scalar or array",
        )),
    }
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn resolve_project_custom_field<'a>(
    project_cfs: &'a [CustomField],
    field_ref: &IdNameRef,
) -> Result<&'a CustomField, Response> {
    if let Some(fid) = field_ref.id {
        if fid <= 0 {
            return Err(json_error(
                StatusCode::BAD_REQUEST,
                "Custom field id must be positive",
            ));
        }
        return project_cfs.iter().find(|cf| cf.id == fid).ok_or_else(|| {
            json_error(
                StatusCode::BAD_REQUEST,
                format!("Custom field #{} not found or not linked to project", fid),
            )
        });
    }
    if let Some(ref fname) = field_ref.name {
        let trimmed = fname.trim();
        if trimmed.is_empty() {
            return Err(json_error(
                StatusCode::BAD_REQUEST,
                "Custom field id or name is required",
            ));
        }
        return project_cfs
            .iter()
            .find(|cf| cf.name.eq_ignore_ascii_case(trimmed))
            .ok_or_else(|| {
                json_error(
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Custom field '{}' not found or not linked to project",
                        trimmed
                    ),
                )
            });
    }
    Err(json_error(
        StatusCode::BAD_REQUEST,
        "Custom field id or name is required",
    ))
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
enum CustomFieldValidationMode<'a> {
    Create,
    Update {
        target_status: Option<i32>,
        existing_values: &'a [crate::models::CustomFieldValue],
    },
}

#[allow(clippy::result_large_err)]
fn validate_project_custom_field_inputs(
    db: &Db,
    project_id: i64,
    eff: i32,
    inputs: &[RestCustomFieldInput],
    mode: CustomFieldValidationMode<'_>,
) -> Result<Vec<(i64, String)>, Response> {
    let project_cfs = db
        .list_custom_fields_for_project(project_id)
        .unwrap_or_default();
    let versions = db.list_versions(project_id).unwrap_or_default();
    let cats = db.list_effective_categories(project_id).unwrap_or_default();

    let mut validated: Vec<(i64, String)> = Vec::with_capacity(inputs.len());
    let mut seen_ids = HashSet::new();
    let target_status = match mode {
        CustomFieldValidationMode::Create => None,
        CustomFieldValidationMode::Update { target_status, .. } => target_status,
    };

    for item in inputs {
        let cf = resolve_project_custom_field(&project_cfs, &item.field)?;
        if eff < cf.access_level_rw {
            return Err(json_error(
                StatusCode::FORBIDDEN,
                format!("Insufficient access to modify custom field '{}'", cf.name),
            ));
        }
        let val_str = cf_json_value_to_string(&item.value)?;
        let resolved = resolve_possible_values(&cf.possible_values, &versions, &cats);
        let is_req = match mode {
            CustomFieldValidationMode::Create => cf.require_report != 0,
            CustomFieldValidationMode::Update { .. } => {
                cf.require_update != 0
                    || (target_status == Some(80) && cf.require_resolved != 0)
                    || (target_status == Some(90) && cf.require_closed != 0)
            }
        };
        if let Err(e) = validate_custom_field_value(cf, &val_str, &resolved, is_req) {
            return Err(json_error(StatusCode::BAD_REQUEST, e));
        }
        seen_ids.insert(cf.id);
        // Preserve last write if duplicate field submitted in same payload
        if let Some(existing) = validated.iter_mut().find(|(id, _)| *id == cf.id) {
            existing.1 = val_str;
        } else {
            validated.push((cf.id, val_str));
        }
    }

    match mode {
        CustomFieldValidationMode::Create => {
            for cf in &project_cfs {
                if seen_ids.contains(&cf.id) {
                    continue;
                }
                if cf.display_report != 0 && cf.require_report != 0 && eff >= cf.access_level_rw {
                    let resolved = resolve_possible_values(&cf.possible_values, &versions, &cats);
                    if let Err(e) =
                        validate_custom_field_value(cf, &cf.default_value, &resolved, true)
                    {
                        return Err(json_error(StatusCode::BAD_REQUEST, e));
                    }
                }
            }
        }
        CustomFieldValidationMode::Update {
            target_status: Some(new_st),
            existing_values,
        } if new_st == 80 || new_st == 90 => {
            for cf in &project_cfs {
                if seen_ids.contains(&cf.id) || eff < cf.access_level_rw {
                    continue;
                }
                let (disp, req, verb) = if new_st == 90 {
                    (cf.display_closed != 0, cf.require_closed != 0, "close")
                } else {
                    (
                        cf.display_resolved != 0,
                        cf.require_resolved != 0,
                        "resolve",
                    )
                };
                if disp && req {
                    let cur = existing_values
                        .iter()
                        .find(|cv| cv.field_id == cf.id)
                        .map(|cv| cv.value.trim())
                        .unwrap_or("");
                    if cur.is_empty() {
                        return Err(json_error(
                            StatusCode::BAD_REQUEST,
                            format!(
                                "Custom field '{}' is required to {} this issue",
                                cf.name, verb
                            ),
                        ));
                    }
                }
            }
        }
        _ => {}
    }

    Ok(validated)
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn resolve_project_id_for_create(db: &Db, proj_ref: &IdNameRef) -> Result<i64, Response> {
    if let Some(pid) = proj_ref.id {
        if pid <= 0 {
            return Err(json_error(
                StatusCode::BAD_REQUEST,
                "project.id must be positive",
            ));
        }
        return match db.get_project_by_id(pid) {
            Ok(Some(p)) => Ok(p.id),
            Ok(None) => Err(json_error(
                StatusCode::NOT_FOUND,
                format!("Project #{} not found", pid),
            )),
            Err(e) => Err(json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )),
        };
    }

    if let Some(ref name) = proj_ref.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(json_error(
                StatusCode::BAD_REQUEST,
                "project.id or project.name is required",
            ));
        }
        let projects = db.list_all_projects().unwrap_or_default();
        return projects
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(trimmed))
            .map(|p| p.id)
            .ok_or_else(|| {
                json_error(
                    StatusCode::NOT_FOUND,
                    format!("Project '{}' not found", trimmed),
                )
            });
    }

    Err(json_error(
        StatusCode::BAD_REQUEST,
        "project.id is required",
    ))
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
fn resolve_category_id_for_project(
    db: &Db,
    project_id: i64,
    cat_ref: Option<&IdNameRef>,
) -> Result<i64, Response> {
    let effective_cats = db.list_effective_categories(project_id).unwrap_or_default();
    let Some(r) = cat_ref else {
        return Ok(effective_cats.first().map(|c| c.id).unwrap_or(1));
    };

    if let Some(cid) = r.id {
        if cid <= 0 {
            return Err(json_error(
                StatusCode::BAD_REQUEST,
                "category.id must be positive",
            ));
        }
        return effective_cats
            .iter()
            .find(|c| c.id == cid)
            .map(|c| c.id)
            .ok_or_else(|| {
                json_error(
                    StatusCode::BAD_REQUEST,
                    format!("Category #{} not found for project #{}", cid, project_id),
                )
            });
    }

    if let Some(ref cname) = r.name {
        let trimmed = cname.trim();
        if trimmed.is_empty() {
            return Err(json_error(
                StatusCode::BAD_REQUEST,
                "category.name cannot be empty",
            ));
        }
        return effective_cats
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(trimmed))
            .map(|c| c.id)
            .ok_or_else(|| {
                json_error(
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Category '{}' not found for project #{}",
                        trimmed, project_id
                    ),
                )
            });
    }

    Err(json_error(
        StatusCode::BAD_REQUEST,
        "category.id or category.name is required",
    ))
}

pub async fn rest_create_issue(
    State(db): State<Db>,
    auth: ApiAuth,
    Json(payload): Json<RestCreateIssuePayload>,
) -> Response {
    let project_id = match resolve_project_id_for_create(&db, &payload.project) {
        Ok(pid) => pid,
        Err(resp) => return resp,
    };

    let eff = db
        .effective_access_level(&auth.user, project_id)
        .unwrap_or(0);
    let thresholds = db.get_workflow_thresholds(project_id, 0);
    if eff < thresholds.report_bug {
        return json_error(
            StatusCode::FORBIDDEN,
            "Reporter access required to create issues",
        );
    }

    let trimmed_summary = payload.summary.trim();
    if trimmed_summary.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Summary cannot be empty");
    }

    let category_id =
        match resolve_category_id_for_project(&db, project_id, payload.category.as_ref()) {
            Ok(cid) => cid,
            Err(resp) => return resp,
        };

    let priority = match payload.priority.as_ref() {
        Some(r) => match resolve_priority(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        },
        None => 30,
    };
    let severity = match payload.severity.as_ref() {
        Some(r) => match resolve_severity(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        },
        None => 50,
    };
    let reproducibility = match payload.reproducibility.as_ref() {
        Some(r) => match resolve_reproducibility(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        },
        None => 70,
    };
    let view_state = match payload.view_state.as_ref() {
        Some(r) => match resolve_view_state(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        },
        None => 10,
    };

    let target_version = payload
        .target_version
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    if !target_version.is_empty() && eff < ACCESS_DEVELOPER {
        return json_error(
            StatusCode::FORBIDDEN,
            "Developer access required to set target version",
        );
    }

    let handler_id = match payload.handler.as_ref() {
        Some(h_ref) => match resolve_user_ref(&db, h_ref) {
            Ok(Some(target_user)) => {
                if eff < thresholds.assign_bug {
                    return json_error(
                        StatusCode::FORBIDDEN,
                        "Insufficient access to assign issues",
                    );
                }
                if target_user.enabled != 1 {
                    return json_error(StatusCode::BAD_REQUEST, "Assigned user is disabled");
                }
                let target_eff = db
                    .effective_access_level(&target_user, project_id)
                    .unwrap_or(0);
                if target_eff < thresholds.handle_bug.max(ACCESS_DEVELOPER) {
                    return json_error(
                        StatusCode::BAD_REQUEST,
                        "Assigned user does not have Developer/handle access on this project",
                    );
                }
                Some(target_user.id)
            }
            Ok(None) => None,
            Err(resp) => return resp,
        },
        None => None,
    };

    if payload.sticky == Some(true) && eff < thresholds.set_bug_sticky {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to set issue sticky",
        );
    }

    let cf_inputs = payload.custom_fields.as_deref().unwrap_or(&[]);
    let cf_values_to_set = match validate_project_custom_field_inputs(
        &db,
        project_id,
        eff,
        cf_inputs,
        CustomFieldValidationMode::Create,
    ) {
        Ok(vals) => vals,
        Err(resp) => return resp,
    };

    let mut validated_tags: Vec<ValidatedTag> = Vec::new();
    if let Some(ref tags) = payload.tags {
        if !tags.is_empty() && eff < ACCESS_REPORTER {
            return json_error(
                StatusCode::FORBIDDEN,
                "Reporter access required to attach tags",
            );
        }
        for item in tags {
            match validate_tag_input(&db, item) {
                Ok(vt) => validated_tags.push(vt),
                Err(resp) => return resp,
            }
        }
    }

    let desc = payload.description.as_deref().unwrap_or("");
    let steps = payload.steps_to_reproduce.as_deref().unwrap_or("");
    let add_info = payload.additional_information.as_deref().unwrap_or("");
    let mentions = crate::models::collect_mentions(&[desc, steps, add_info]);

    let extras = BugCreateExtras {
        build: payload.build.as_deref().map(str::trim).unwrap_or(""),
        target_version,
        due_date: payload.due_date.unwrap_or(0).max(0),
        handler_id,
    };

    let files = match super::issue_files::decode_inputs(payload.files.unwrap_or_default()) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    match db.create_bug_full_with_mentions(
        project_id,
        auth.user.id,
        category_id,
        trimmed_summary,
        desc,
        steps,
        add_info,
        priority,
        severity,
        reproducibility,
        payload.version.as_deref().unwrap_or(""),
        payload.os.as_deref().unwrap_or(""),
        payload.os_build.as_deref().unwrap_or(""),
        payload.platform.as_deref().unwrap_or(""),
        view_state,
        &mentions,
        extras,
    ) {
        Ok(bug_id) => {
            let dir = super::common::upload_dir();
            for f in files {
                if db
                    .add_bug_file(
                        bug_id,
                        auth.user.id,
                        &f.filename,
                        &f.content_type,
                        f.data,
                        &dir,
                    )
                    .is_err()
                {
                    return (StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"issue_id":bug_id,"message":"Issue created but an attachment could not be saved. Check the files before retrying."}))).into_response();
                }
            }
            if payload.sticky == Some(true) {
                let _ = db.update_bug_fields(
                    bug_id,
                    auth.user.id,
                    BugUpdate {
                        sticky: Some(1),
                        ..Default::default()
                    },
                );
            }

            for (cf_id, val) in cf_values_to_set {
                if let Err(e) = db.set_custom_field_value(cf_id, bug_id, auth.user.id, &val) {
                    return json_error(StatusCode::BAD_REQUEST, e);
                }
            }

            for vt in &validated_tags {
                let tid = match resolve_or_create_tag_id(&db, auth.user.id, vt) {
                    Ok(tid) => tid,
                    Err(resp) => return resp,
                };
                if let Err(e) = db.attach_tag_to_bug(bug_id, tid, auth.user.id) {
                    return json_error(StatusCode::BAD_REQUEST, e);
                }
            }

            if !mentions.is_empty() {
                let context_text =
                    crate::models::combine_context(trimmed_summary, &[desc, steps, add_info]);
                if let Err(e) =
                    db.notify_bug_mentions(bug_id, auth.user.id, &mentions, false, &context_text)
                {
                    eprintln!("[rest] failed to notify mentions on issue create: {}", e);
                }
            }

            let issue_json = serialize_issue_json(&db, bug_id, &auth.user, eff)
                .unwrap_or(json!({ "id": bug_id }));
            (StatusCode::CREATED, Json(json!({ "issue": issue_json }))).into_response()
        }
        Err(e) => json_error(StatusCode::BAD_REQUEST, e),
    }
}

pub async fn rest_update_issue(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestPatchIssuePayload>,
) -> Response {
    let (bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let thresholds = db.get_workflow_thresholds(bug.project_id, 0);
    let transitions = db.get_workflow_transitions(bug.project_id, 0);
    let can_edit = eff >= thresholds.update_bug
        || (eff >= thresholds.report_bug && bug.reporter_id == auth.user.id);
    if !can_edit {
        return json_error(StatusCode::FORBIDDEN, "Insufficient access to update issue");
    }

    if let Some(ref s) = payload.summary {
        if s.trim().is_empty() {
            return json_error(StatusCode::BAD_REQUEST, "Summary cannot be empty");
        }
    }

    if let Some(expected_ts) = payload.updated_at {
        if expected_ts != bug.last_updated {
            return json_error(
                StatusCode::CONFLICT,
                "CONFLICT: Issue has been modified by another user",
            );
        }
    }

    let handler_id = match payload.handler.as_ref() {
        Some(h_ref) => match resolve_user_ref(&db, h_ref) {
            Ok(Some(target_user)) => {
                if target_user.id != bug.handler_id {
                    if eff < thresholds.assign_bug {
                        return json_error(
                            StatusCode::FORBIDDEN,
                            "Insufficient access to assign issues",
                        );
                    }
                    if target_user.enabled != 1 {
                        return json_error(StatusCode::BAD_REQUEST, "Assigned user is disabled");
                    }
                    let target_eff = db
                        .effective_access_level(&target_user, bug.project_id)
                        .unwrap_or(0);
                    if target_eff < thresholds.handle_bug {
                        return json_error(
                            StatusCode::BAD_REQUEST,
                            "Assigned user does not have handle access on this project",
                        );
                    }
                }
                Some(target_user.id)
            }
            Ok(None) => {
                if bug.handler_id != 0 && eff < thresholds.assign_bug {
                    return json_error(
                        StatusCode::FORBIDDEN,
                        "Insufficient access to unassign issues",
                    );
                }
                Some(0)
            }
            Err(resp) => return resp,
        },
        None => None,
    };

    let category_id = match payload.category.as_ref() {
        Some(cat_ref) => {
            match resolve_category_id_for_project(&db, bug.project_id, Some(cat_ref)) {
                Ok(cid) => Some(cid),
                Err(resp) => return resp,
            }
        }
        None => None,
    };

    let priority = match payload.priority.as_ref() {
        Some(r) => Some(match resolve_priority(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        }),
        None => None,
    };
    let severity = match payload.severity.as_ref() {
        Some(r) => Some(match resolve_severity(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        }),
        None => None,
    };
    let reproducibility = match payload.reproducibility.as_ref() {
        Some(r) => Some(match resolve_reproducibility(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        }),
        None => None,
    };
    let view_state = match payload.view_state.as_ref() {
        Some(r) => {
            let vs = match resolve_view_state(r) {
                Ok(v) => v,
                Err(resp) => return resp,
            };
            if vs != bug.view_state && eff < thresholds.set_view_status {
                return json_error(
                    StatusCode::FORBIDDEN,
                    "Insufficient access to change issue view status",
                );
            }
            Some(vs)
        }
        None => None,
    };

    let sticky = match payload.sticky {
        Some(s) => {
            let val = if s { 1 } else { 0 };
            if val != bug.sticky && eff < thresholds.set_bug_sticky {
                return json_error(
                    StatusCode::FORBIDDEN,
                    "Insufficient access to change sticky status",
                );
            }
            Some(val)
        }
        None => None,
    };

    let requested_status = match payload.status.as_ref() {
        Some(s_ref) => Some(match resolve_status(s_ref) {
            Ok(st) => st,
            Err(resp) => return resp,
        }),
        None => None,
    };
    let requested_status_change = requested_status.filter(|&new_st| new_st != bug.status);

    let requested_resolution = match payload.resolution.as_ref() {
        Some(r_ref) => Some(match resolve_resolution(r_ref) {
            Ok(res) => res,
            Err(resp) => return resp,
        }),
        None => None,
    };

    if eff < ACCESS_DEVELOPER
        && (payload
            .target_version
            .as_ref()
            .is_some_and(|v| v != &bug.target_version)
            || payload
                .fixed_in_version
                .as_ref()
                .is_some_and(|v| v != &bug.fixed_in_version))
    {
        return json_error(
            StatusCode::FORBIDDEN,
            "Developer access required for target and fixed versions",
        );
    }
    if requested_status_change.is_none()
        && requested_resolution.is_some_and(|r| r != bug.resolution)
        && eff < thresholds.resolve_bug
    {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to change resolution",
        );
    }
    if let Some(new_st) = requested_status_change {
        if !transitions.is_transition_allowed(bug.status, new_st) {
            return json_error(
                StatusCode::BAD_REQUEST,
                "Status transition is not allowed by workflow configuration",
            );
        }
        let is_reporter_reopen = bug.status == 80
            && new_st == 20
            && eff >= thresholds.report_bug
            && bug.reporter_id == auth.user.id;
        if !is_reporter_reopen {
            let required_level = transitions.min_access_for_status(bug.status, new_st, &thresholds);
            if eff < required_level {
                return json_error(
                    StatusCode::FORBIDDEN,
                    "Insufficient access level for this status transition",
                );
            }
        }
        if (new_st == 80 || new_st == 90) && !transitions.allow_close_with_open_children {
            let blockers = db.find_open_blocking_bugs(id).unwrap_or_default();
            if !blockers.is_empty() {
                let ids_str = blockers
                    .iter()
                    .map(|bid| format!("#{:07}", bid))
                    .collect::<Vec<_>>()
                    .join(", ");
                return json_error(
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Cannot resolve or close issue while blocking/child issues remain open: {}",
                        ids_str
                    ),
                );
            }
        }
    }

    let existing_cf_vals = db.get_custom_field_values_for_bug(id).unwrap_or_default();
    let cf_inputs = payload.custom_fields.as_deref().unwrap_or(&[]);
    let cf_values_to_set = match validate_project_custom_field_inputs(
        &db,
        bug.project_id,
        eff,
        cf_inputs,
        CustomFieldValidationMode::Update {
            target_status: requested_status_change,
            existing_values: &existing_cf_vals,
        },
    ) {
        Ok(vals) => vals,
        Err(resp) => return resp,
    };

    let validated_tags_opt: Option<Vec<ValidatedTag>> = match payload.tags.as_ref() {
        Some(tags) => {
            if eff < ACCESS_REPORTER {
                return json_error(
                    StatusCode::FORBIDDEN,
                    "Reporter access required to modify tags",
                );
            }
            let mut v = Vec::with_capacity(tags.len());
            for item in tags {
                match validate_tag_input(&db, item) {
                    Ok(vt) => v.push(vt),
                    Err(resp) => return resp,
                }
            }
            Some(v)
        }
        None => None,
    };

    // Resolve desired tag IDs and check detach permissions before mutating any fields
    let desired_tag_ids_opt: Option<Vec<i64>> = if let Some(ref vtags) = validated_tags_opt {
        let mut ids = Vec::with_capacity(vtags.len());
        for vt in vtags {
            match resolve_or_create_tag_id(&db, auth.user.id, vt) {
                Ok(tid) => {
                    if !ids.contains(&tid) {
                        ids.push(tid);
                    }
                }
                Err(resp) => return resp,
            }
        }
        let existing_tags = db.list_bug_tags(id).unwrap_or_default();
        for bt in &existing_tags {
            if !ids.contains(&bt.tag_id)
                && eff < ACCESS_DEVELOPER
                && !(eff >= ACCESS_REPORTER && bt.user_id == auth.user.id)
            {
                return json_error(
                    StatusCode::FORBIDDEN,
                    "Developer access required to detach tags added by other users",
                );
            }
        }
        Some(ids)
    } else {
        None
    };

    let old_full = db.get_bug_full(id).ok().flatten();
    let old_mentions: HashSet<String> = if let Some(ref f) = old_full {
        let mut m = HashSet::new();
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
        HashSet::new()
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
        category_id,
        priority,
        severity,
        reproducibility,
        version: payload.version,
        target_version: payload.target_version,
        fixed_in_version: payload.fixed_in_version,
        view_state,
        handler_id,
        description: payload.description,
        steps_to_reproduce: payload.steps_to_reproduce,
        additional_information: payload.additional_information,
        os: payload.os,
        os_build: payload.os_build,
        platform: payload.platform,
        build: payload.build,
        due_date: payload.due_date,
        sticky,
        expected_last_updated: payload.updated_at,
    };

    if let Err(e) = db.update_bug_fields(id, auth.user.id, update) {
        if e.starts_with("CONFLICT:") {
            return json_error(StatusCode::CONFLICT, e);
        }
        return json_error(StatusCode::BAD_REQUEST, e);
    }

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

    for (cf_id, val) in cf_values_to_set {
        if let Err(e) = db.set_custom_field_value(cf_id, id, auth.user.id, &val) {
            return json_error(StatusCode::BAD_REQUEST, e);
        }
    }

    if let Some(desired_ids) = desired_tag_ids_opt {
        let existing_tags = db.list_bug_tags(id).unwrap_or_default();
        for bt in &existing_tags {
            if !desired_ids.contains(&bt.tag_id) {
                let _ = db.detach_tag_from_bug(id, bt.tag_id, auth.user.id);
            }
        }
        for tid in desired_ids {
            if !existing_tags.iter().any(|bt| bt.tag_id == tid) {
                if let Err(e) = db.attach_tag_to_bug(id, tid, auth.user.id) {
                    return json_error(StatusCode::BAD_REQUEST, e);
                }
            }
        }
    }

    if let Some(new_st) = requested_status_change {
        let res_code = requested_resolution.unwrap_or(bug.resolution);
        if let Err(e) = db.change_bug_status_with_exclude(
            id,
            auth.user.id,
            new_st,
            res_code,
            None,
            &newly_added,
        ) {
            return json_error(StatusCode::BAD_REQUEST, e);
        }
    } else if let Some(res_code) = requested_resolution {
        if res_code != bug.resolution {
            if let Err(e) = db.change_bug_status_with_exclude(
                id,
                auth.user.id,
                bug.status,
                res_code,
                None,
                &newly_added,
            ) {
                return json_error(StatusCode::BAD_REQUEST, e);
            }
        }
    }

    let issue_json = serialize_issue_json(&db, id, &auth.user, eff).unwrap_or(json!({ "id": id }));
    Json(json!({ "issues": [issue_json] })).into_response()
}

pub async fn rest_delete_issue(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    let bug = match db.get_bug(id) {
        Ok(Some(b)) => b,
        Ok(None) => return json_error(StatusCode::NOT_FOUND, format!("Issue #{} not found", id)),
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        }
    };

    let eff = db
        .effective_access_level(&auth.user, bug.project_id)
        .unwrap_or(0);
    let thresholds = db.get_workflow_thresholds(bug.project_id, 0);
    if !Db::can_view_bug(auth.user.id, eff, &bug) || eff < thresholds.delete_bug {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to delete issues",
        );
    }

    if let Err(e) = db.delete_bug(id) {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to delete issue: {}", e),
        );
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
#[path = "issues_test.rs"]
mod tests;
