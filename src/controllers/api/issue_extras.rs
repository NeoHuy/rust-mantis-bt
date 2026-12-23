use super::common::{
    enum_obj, json_error, load_viewable_bug, resolve_or_create_tag_id, resolve_relationship_type,
    resolve_user_ref, resolve_view_state, validate_tag_input, IdNameRef, RestTagInput,
};
use crate::auth::ApiAuth;
use crate::db::Db;
use crate::models::{
    BugStatus, RelationshipType, User, ViewState, ACCESS_DEVELOPER, ACCESS_REPORTER,
    VIEW_STATE_PRIVATE,
};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

// ─── Notes ───────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct RestAddNotePayload {
    pub text: String,
    pub view_state: Option<IdNameRef>,
    pub time_tracking: Option<i32>,
}

#[derive(Deserialize, Default)]
pub struct RestPatchNotePayload {
    pub text: Option<String>,
    pub view_state: Option<IdNameRef>,
}

fn serialize_note_json(db: &Db, note: &crate::models::Bugnote) -> Value {
    let vs_str = ViewState::from_i32(note.view_state)
        .map(|s| s.as_str())
        .unwrap_or("public");
    let reporter_name = db
        .get_user_by_id(note.reporter_id)
        .ok()
        .flatten()
        .map(|u| u.username)
        .unwrap_or_default();
    json!({
        "id": note.id,
        "reporter": { "id": note.reporter_id, "name": reporter_name },
        "text": note.note,
        "view_state": enum_obj(note.view_state, vs_str),
        "time_tracking": note.time_tracking,
        "created_at": note.date_submitted,
        "updated_at": note.last_modified
    })
}

pub async fn rest_list_issue_notes(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let notes: Vec<Value> = db
        .list_bugnotes(id, eff)
        .unwrap_or_default()
        .into_iter()
        .map(|n| serialize_note_json(&db, &n))
        .collect();

    Json(json!({ "notes": notes })).into_response()
}

pub async fn rest_add_issue_note(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestAddNotePayload>,
) -> Response {
    let (bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let thresholds = db.get_workflow_thresholds(bug.project_id, 0);
    if eff < thresholds.bugnote_add {
        return json_error(StatusCode::FORBIDDEN, "Insufficient access to add bugnotes");
    }

    let vs = match payload.view_state.as_ref() {
        Some(r) => match resolve_view_state(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        },
        None => crate::models::VIEW_STATE_PUBLIC,
    };
    if vs == VIEW_STATE_PRIVATE && eff < thresholds.view_private_bugnote {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to add private bugnotes",
        );
    }

    let raw_time = payload.time_tracking.unwrap_or(0);
    if raw_time > 0 && eff < ACCESS_DEVELOPER {
        return json_error(
            StatusCode::FORBIDDEN,
            "Developer access required to record time tracking",
        );
    }
    let mins = if eff >= ACCESS_DEVELOPER {
        crate::models::clamp_time_tracking_minutes(i64::from(raw_time))
    } else {
        0
    };

    let trimmed = payload.text.trim();
    if trimmed.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "Note text cannot be empty");
    }

    let mentions = crate::models::collect_mentions(&[trimmed]);

    match db.add_bugnote_with_time_and_mentions(id, auth.user.id, trimmed, vs, mins, &mentions) {
        Ok(note_id) => {
            if !mentions.is_empty() {
                if let Err(e) = db.notify_bug_mentions(
                    id,
                    auth.user.id,
                    &mentions,
                    vs == VIEW_STATE_PRIVATE,
                    trimmed,
                ) {
                    eprintln!("[rest] failed to notify mentions on add_note: {}", e);
                }
            }

            let note_json = match db.get_bugnote_by_id(note_id).ok().flatten() {
                Some(n) => serialize_note_json(&db, &n),
                None => {
                    let vs_str = ViewState::from_i32(vs)
                        .map(|s| s.as_str())
                        .unwrap_or("public");
                    json!({
                        "id": note_id,
                        "reporter": { "id": auth.user.id, "name": auth.user.username },
                        "text": trimmed,
                        "view_state": enum_obj(vs, vs_str),
                        "time_tracking": mins
                    })
                }
            };
            (StatusCode::CREATED, Json(json!({ "note": note_json }))).into_response()
        }
        Err(e) => json_error(StatusCode::BAD_REQUEST, e),
    }
}

pub async fn rest_update_issue_note(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, note_id)): Path<(i64, i64)>,
    Json(payload): Json<RestPatchNotePayload>,
) -> Response {
    let (bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let note = match db.get_bugnote_by_id(note_id) {
        Ok(Some(n)) if n.bug_id == id => n,
        Ok(_) => {
            return json_error(
                StatusCode::NOT_FOUND,
                format!("Note #{} not found on issue #{}", note_id, id),
            )
        }
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        }
    };

    let thresholds = db.get_workflow_thresholds(bug.project_id, 0);
    if note.view_state == VIEW_STATE_PRIVATE && eff < thresholds.view_private_bugnote {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to edit private bugnote",
        );
    }

    let can_edit = eff >= thresholds.update_bugnote
        || (eff >= thresholds.bugnote_add && note.reporter_id == auth.user.id);
    if !can_edit {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to edit this bugnote",
        );
    }

    let target_vs = match payload.view_state.as_ref() {
        Some(r) => Some(match resolve_view_state(r) {
            Ok(v) => v,
            Err(resp) => return resp,
        }),
        None => None,
    };

    if let Some(new_vs) = target_vs {
        if new_vs != note.view_state && eff < ACCESS_DEVELOPER {
            return json_error(
                StatusCode::FORBIDDEN,
                "Developer access required to change bugnote visibility",
            );
        }
    }

    if let Some(ref new_text) = payload.text {
        if new_text.trim().is_empty() {
            return json_error(StatusCode::BAD_REQUEST, "Note text cannot be empty");
        }
    }

    if let Some(new_vs) = target_vs {
        if new_vs != note.view_state {
            if let Err(e) = db.set_bugnote_view_state(note_id, auth.user.id, new_vs) {
                return json_error(StatusCode::BAD_REQUEST, e);
            }
        }
    }

    if let Some(ref new_text) = payload.text {
        let old_mentions: HashSet<String> = crate::models::extract_mentions(&note.note)
            .into_iter()
            .map(|m| m.to_ascii_lowercase())
            .collect();
        let new_mentions = crate::models::collect_mentions(&[new_text]);
        let fresh_mentions = crate::models::diff_new_mentions(&old_mentions, &new_mentions);

        if let Err(e) = db.update_bugnote(note_id, auth.user.id, new_text) {
            return json_error(StatusCode::BAD_REQUEST, e);
        }

        if !fresh_mentions.is_empty() {
            let final_vs = target_vs.unwrap_or(note.view_state);
            if let Err(e) = db.notify_bug_mentions(
                id,
                auth.user.id,
                &fresh_mentions,
                final_vs == VIEW_STATE_PRIVATE,
                new_text,
            ) {
                eprintln!("[rest] failed to notify mentions on update_note: {}", e);
            }
        }
    }

    let updated = db.get_bugnote_by_id(note_id).ok().flatten();
    let note_json = updated
        .map(|n| serialize_note_json(&db, &n))
        .unwrap_or_else(|| json!({ "id": note_id }));
    Json(json!({ "note": note_json })).into_response()
}

pub async fn rest_delete_issue_note(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, note_id)): Path<(i64, i64)>,
) -> Response {
    let (bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let note = match db.get_bugnote_by_id(note_id) {
        Ok(Some(n)) if n.bug_id == id => n,
        Ok(_) => {
            return json_error(
                StatusCode::NOT_FOUND,
                format!("Note #{} not found on issue #{}", note_id, id),
            )
        }
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        }
    };

    let thresholds = db.get_workflow_thresholds(bug.project_id, 0);
    if note.view_state == VIEW_STATE_PRIVATE && eff < thresholds.view_private_bugnote {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to delete private bugnotes",
        );
    }

    let can_delete = eff >= thresholds.delete_bugnote
        || (eff >= thresholds.bugnote_add && note.reporter_id == auth.user.id);
    if !can_delete {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to delete bugnotes",
        );
    }

    if let Err(e) = db.delete_bugnote(note_id) {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to delete bugnote: {}", e),
        );
    }

    StatusCode::NO_CONTENT.into_response()
}

// ─── Tags ────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
#[serde(untagged)]
pub enum RestAttachTagsPayload {
    Many { tags: Vec<RestTagInput> },
    Single { tag: RestTagInput },
    Direct(RestTagInput),
}

fn serialize_bug_tags(db: &Db, bug_id: i64) -> Vec<Value> {
    db.list_bug_tags(bug_id)
        .unwrap_or_default()
        .into_iter()
        .map(|t| {
            json!({
                "id": t.tag_id,
                "name": t.tag_name,
                "user_id": t.user_id,
                "created_at": t.date_attached
            })
        })
        .collect()
}

pub async fn rest_list_issue_tags(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    if let Err(resp) = load_viewable_bug(&db, &auth.user, id) {
        return resp;
    }
    Json(json!({ "tags": serialize_bug_tags(&db, id) })).into_response()
}

pub async fn rest_attach_issue_tags(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestAttachTagsPayload>,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    if eff < ACCESS_REPORTER {
        return json_error(
            StatusCode::FORBIDDEN,
            "Reporter access required to attach tags",
        );
    }

    let inputs = match payload {
        RestAttachTagsPayload::Many { tags } => tags,
        RestAttachTagsPayload::Single { tag } => vec![tag],
        RestAttachTagsPayload::Direct(tag) => vec![tag],
    };

    if inputs.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "At least one tag is required");
    }

    let mut validated = Vec::with_capacity(inputs.len());
    for item in &inputs {
        match validate_tag_input(&db, item) {
            Ok(vt) => validated.push(vt),
            Err(resp) => return resp,
        }
    }

    for vt in &validated {
        let tag_id = match resolve_or_create_tag_id(&db, auth.user.id, vt) {
            Ok(tid) => tid,
            Err(resp) => return resp,
        };
        if let Err(e) = db.attach_tag_to_bug(id, tag_id, auth.user.id) {
            return json_error(StatusCode::BAD_REQUEST, e);
        }
    }

    (
        StatusCode::CREATED,
        Json(json!({ "tags": serialize_bug_tags(&db, id) })),
    )
        .into_response()
}

pub async fn rest_detach_issue_tag(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, tag_id)): Path<(i64, i64)>,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let bug_tags = db.list_bug_tags(id).unwrap_or_default();
    let Some(attached) = bug_tags.iter().find(|bt| bt.tag_id == tag_id) else {
        return json_error(
            StatusCode::NOT_FOUND,
            format!("Tag #{} is not attached to issue #{}", tag_id, id),
        );
    };

    let attached_by_me = attached.user_id == auth.user.id;
    if eff < ACCESS_DEVELOPER && !(eff >= ACCESS_REPORTER && attached_by_me) {
        return json_error(
            StatusCode::FORBIDDEN,
            "Developer access required to detach tags",
        );
    }

    if let Err(e) = db.detach_tag_from_bug(id, tag_id, auth.user.id) {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to detach tag: {}", e),
        );
    }

    StatusCode::NO_CONTENT.into_response()
}

// ─── Monitors ────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
#[serde(untagged)]
enum RestMonitorsPayload {
    Many { users: Vec<IdNameRef> },
    Single { user: IdNameRef },
    Direct(IdNameRef),
}

pub fn serialize_visible_monitors(db: &Db, bug_id: i64, user_id: i64, eff: i32) -> Vec<Value> {
    let monitors = db.list_bug_monitor_users(bug_id).unwrap_or_default();
    monitors
        .into_iter()
        .filter(|u| eff >= ACCESS_DEVELOPER || u.id == user_id)
        .map(|u| {
            json!({
                "id": u.id,
                "name": u.username,
                "real_name": u.realname
            })
        })
        .collect()
}

pub async fn rest_list_issue_monitors(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let monitors = serialize_visible_monitors(&db, id, auth.user.id, eff);
    Json(json!({ "monitors": monitors })).into_response()
}

pub async fn rest_add_issue_monitors(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    body: Bytes,
) -> Response {
    let (bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let thresholds = db.get_workflow_thresholds(bug.project_id, 0);
    if eff < thresholds.monitor_bug {
        return json_error(
            StatusCode::FORBIDDEN,
            "Insufficient access to monitor this issue",
        );
    }

    let targets: Vec<User> = if body.iter().all(|b| b.is_ascii_whitespace()) {
        vec![auth.user.clone()]
    } else {
        let payload: RestMonitorsPayload = match serde_json::from_slice(&body) {
            Ok(p) => p,
            Err(e) => {
                return json_error(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid monitors payload: {}", e),
                )
            }
        };
        let refs = match payload {
            RestMonitorsPayload::Many { users } => {
                if users.is_empty() {
                    return json_error(StatusCode::BAD_REQUEST, "At least one user is required");
                }
                users
            }
            RestMonitorsPayload::Single { user } => vec![user],
            RestMonitorsPayload::Direct(u) => vec![u],
        };

        let mut resolved = Vec::with_capacity(refs.len());
        for r in refs {
            if r.id.is_none() && r.name.as_deref().map(str::trim).is_none_or(str::is_empty) {
                resolved.push(auth.user.clone());
                continue;
            }
            match resolve_user_ref(&db, &r) {
                Ok(Some(u)) => resolved.push(u),
                Ok(None) => {
                    return json_error(StatusCode::BAD_REQUEST, "Valid user id or name is required")
                }
                Err(resp) => return resp,
            }
        }
        resolved
    };

    for target in &targets {
        if target.id != auth.user.id {
            if eff < ACCESS_DEVELOPER {
                return json_error(
                    StatusCode::FORBIDDEN,
                    "Developer access required to manage monitors for other users",
                );
            }
            if target.enabled == 0 {
                return json_error(StatusCode::BAD_REQUEST, "Target user is disabled");
            }
            let target_eff = db
                .effective_access_level(target, bug.project_id)
                .unwrap_or(0);
            if !Db::can_view_bug(target.id, target_eff, &bug) {
                return json_error(
                    StatusCode::FORBIDDEN,
                    "Target user does not have access to this issue",
                );
            }
        }
    }

    for target in &targets {
        if let Err(e) = db.add_bug_monitor_with_actor(id, target.id, auth.user.id) {
            return json_error(StatusCode::BAD_REQUEST, e);
        }
    }

    let monitors = serialize_visible_monitors(&db, id, auth.user.id, eff);
    (StatusCode::CREATED, Json(json!({ "monitors": monitors }))).into_response()
}

pub async fn rest_remove_issue_monitor_user(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, user_id)): Path<(i64, i64)>,
) -> Response {
    if user_id <= 0 {
        return json_error(StatusCode::BAD_REQUEST, "Invalid user id");
    }
    remove_monitor_for_target(&db, &auth, id, user_id)
}

fn remove_monitor_for_target(
    db: &Db,
    auth: &ApiAuth,
    bug_id: i64,
    target_user_id: i64,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(db, &auth.user, bug_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    if target_user_id != auth.user.id && eff < ACCESS_DEVELOPER {
        return json_error(
            StatusCode::FORBIDDEN,
            "Developer access required to remove monitors for other users",
        );
    }

    let existing = db.list_bug_monitor_users(bug_id).unwrap_or_default();
    if !existing.iter().any(|u| u.id == target_user_id) {
        return json_error(
            StatusCode::NOT_FOUND,
            format!(
                "User #{} is not monitoring issue #{}",
                target_user_id, bug_id
            ),
        );
    }

    if let Err(e) = db.remove_bug_monitor_with_actor(bug_id, target_user_id, auth.user.id) {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to remove monitor: {}", e),
        );
    }

    StatusCode::NO_CONTENT.into_response()
}

// ─── Relationships ───────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct RestAddRelationshipPayload {
    pub issue: IdNameRef,
    #[serde(rename = "type")]
    pub rel_type: IdNameRef,
}

pub fn serialize_visible_relationships(db: &Db, user: &User, bug_id: i64) -> Vec<Value> {
    let rels = db.list_bug_relationships(bug_id).unwrap_or_default();
    let mut out = Vec::new();
    for r in rels {
        let Ok(Some(dest)) = db.get_bug(r.destination_bug_id) else {
            continue;
        };
        let dest_eff = db
            .effective_access_level(user, dest.project_id)
            .unwrap_or(0);
        if !Db::can_view_bug(user.id, dest_eff, &dest) {
            continue;
        }
        let type_str = RelationshipType::from_i32(r.relationship_type)
            .map(|t| t.as_str())
            .unwrap_or("related to");
        let status_str = BugStatus::from_i32(dest.status)
            .map(|s| s.as_str())
            .unwrap_or("new");
        out.push(json!({
            "id": r.id,
            "type": enum_obj(r.relationship_type, type_str),
            "issue": {
                "id": dest.id,
                "summary": dest.summary,
                "status": enum_obj(dest.status, status_str)
            }
        }));
    }
    out
}

pub async fn rest_list_issue_relationships(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    if let Err(resp) = load_viewable_bug(&db, &auth.user, id) {
        return resp;
    }

    let relationships = serialize_visible_relationships(&db, &auth.user, id);
    Json(json!({ "relationships": relationships })).into_response()
}

pub async fn rest_add_issue_relationship(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    Json(payload): Json<RestAddRelationshipPayload>,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    if eff < ACCESS_DEVELOPER {
        return json_error(
            StatusCode::FORBIDDEN,
            "Developer access required to manage relationships",
        );
    }

    let rel_type = match resolve_relationship_type(&payload.rel_type) {
        Ok(rt) => rt,
        Err(resp) => return resp,
    };

    let dest_id = payload.issue.id.unwrap_or(0);
    if dest_id <= 0 {
        return json_error(StatusCode::BAD_REQUEST, "issue.id is required");
    }
    if dest_id == id {
        return json_error(
            StatusCode::BAD_REQUEST,
            "An issue cannot have a relationship with itself",
        );
    }

    let dest_bug = match db.get_bug(dest_id) {
        Ok(Some(b)) => b,
        Ok(None) => {
            return json_error(
                StatusCode::NOT_FOUND,
                format!("Target issue #{} not found", dest_id),
            )
        }
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        }
    };

    let dest_eff = db
        .effective_access_level(&auth.user, dest_bug.project_id)
        .unwrap_or(0);
    if dest_eff < 10 || (dest_bug.view_state == VIEW_STATE_PRIVATE && dest_eff < ACCESS_DEVELOPER) {
        return json_error(StatusCode::FORBIDDEN, "Insufficient access to target issue");
    }

    if let Err(e) = db.add_bug_relationship(id, dest_id, rel_type) {
        return json_error(StatusCode::BAD_REQUEST, e);
    }

    let visible = serialize_visible_relationships(&db, &auth.user, id);
    let created = visible
        .iter()
        .rev()
        .find(|v| {
            v["issue"]["id"].as_i64() == Some(dest_id)
                && v["type"]["id"].as_i64() == Some(i64::from(rel_type))
        })
        .cloned()
        .unwrap_or_else(|| {
            let type_str = RelationshipType::from_i32(rel_type)
                .map(|t| t.as_str())
                .unwrap_or("related to");
            json!({
                "type": enum_obj(rel_type, type_str),
                "issue": { "id": dest_id }
            })
        });

    (
        StatusCode::CREATED,
        Json(json!({
            "relationship": created,
            "relationships": visible
        })),
    )
        .into_response()
}

pub async fn rest_delete_issue_relationship(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, rel_id)): Path<(i64, i64)>,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    match db.get_bug_relationship_by_id(rel_id) {
        Ok(Some(r)) if r.source_bug_id == id => {
            if let Err(err) = load_viewable_bug(&db, &auth.user, r.destination_bug_id) {
                return err;
            }
        }
        Ok(_) => {
            return json_error(
                StatusCode::NOT_FOUND,
                format!("Relationship #{} not found on issue #{}", rel_id, id),
            )
        }
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        }
    }

    if eff < ACCESS_DEVELOPER {
        return json_error(
            StatusCode::FORBIDDEN,
            "Developer access required to manage relationships",
        );
    }

    if let Err(e) = db.delete_bug_relationship(rel_id) {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to delete relationship: {}", e),
        );
    }

    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
#[path = "issue_extras_test.rs"]
mod tests;
