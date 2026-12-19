pub(super) fn iso_timestamp(timestamp: i64) -> String {
    if timestamp <= 0 {
        return String::new();
    }
    let date = crate::views::format_utc_timestamp(timestamp).replace(' ', "T");
    format!("{date}:{:02}+00:00", timestamp % 60)
}

use crate::db::Db;
use crate::models::{
    Bug, BugPriority, BugReproducibility, BugResolution, BugSeverity, BugStatus, RelationshipType,
    User, ViewState,
};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub fn enum_obj(id: i32, name: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "label": name
    })
}

pub fn json_error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "message": message.into() }))).into_response()
}

pub fn upload_dir() -> String {
    std::env::var("MANTIS_UPLOAD_DIR").unwrap_or_default()
}

#[derive(Deserialize, Default, Serialize, Clone, Debug)]
pub struct IdNameRef {
    pub id: Option<i64>,
    pub name: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(untagged)]
pub enum RestTagInput {
    Ref(IdNameRef),
    Name(String),
}

#[derive(Clone, Debug)]
pub enum ValidatedTag {
    ExistingId(i64),
    ByName(String),
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn load_viewable_bug(db: &Db, user: &User, bug_id: i64) -> Result<(Bug, i32), Response> {
    let bug = match db.get_bug(bug_id) {
        Ok(Some(b)) => b,
        Ok(None) => {
            return Err(json_error(
                StatusCode::NOT_FOUND,
                format!("Issue #{} not found", bug_id),
            ))
        }
        Err(e) => {
            return Err(json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            ))
        }
    };

    let eff = db.effective_access_level(user, bug.project_id).unwrap_or(0);
    if !Db::can_view_bug(user.id, eff, &bug) {
        return Err(json_error(
            StatusCode::FORBIDDEN,
            "Access denied to this issue",
        ));
    }

    Ok((bug, eff))
}

#[allow(clippy::result_large_err)]
fn resolve_enum_id<F>(
    r: &IdNameRef,
    label: &str,
    all_ids: &[i32],
    from_id: F,
    name_fn: fn(i32) -> &'static str,
) -> Result<i32, Response>
where
    F: Fn(i32) -> Option<i32>,
{
    if let Some(id) = r.id {
        let id_i32 = i32::try_from(id).map_err(|_| {
            json_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid {} id: {}", label, id),
            )
        })?;
        return from_id(id_i32).ok_or_else(|| {
            json_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid {} id: {}", label, id),
            )
        });
    }
    if let Some(ref name) = r.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(json_error(
                StatusCode::BAD_REQUEST,
                format!("{} id or name is required", label),
            ));
        }
        let norm = trimmed.replace(['_', '-'], " ");
        for &candidate in all_ids {
            let s = name_fn(candidate);
            if s.eq_ignore_ascii_case(trimmed) || s.eq_ignore_ascii_case(&norm) {
                return Ok(candidate);
            }
        }
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            format!("Invalid {} name: '{}'", label, trimmed),
        ));
    }
    Err(json_error(
        StatusCode::BAD_REQUEST,
        format!("{} id or name is required", label),
    ))
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_view_state(r: &IdNameRef) -> Result<i32, Response> {
    resolve_enum_id(
        r,
        "view_state",
        &[10, 50],
        |v| ViewState::from_i32(v).map(|x| x as i32),
        |v| ViewState::from_i32(v).map(|x| x.as_str()).unwrap_or(""),
    )
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_priority(r: &IdNameRef) -> Result<i32, Response> {
    resolve_enum_id(
        r,
        "priority",
        &[10, 20, 30, 40, 50, 60],
        |v| BugPriority::from_i32(v).map(|x| x as i32),
        |v| BugPriority::from_i32(v).map(|x| x.as_str()).unwrap_or(""),
    )
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_severity(r: &IdNameRef) -> Result<i32, Response> {
    resolve_enum_id(
        r,
        "severity",
        &[10, 20, 30, 40, 50, 60, 70, 80],
        |v| BugSeverity::from_i32(v).map(|x| x as i32),
        |v| BugSeverity::from_i32(v).map(|x| x.as_str()).unwrap_or(""),
    )
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_reproducibility(r: &IdNameRef) -> Result<i32, Response> {
    resolve_enum_id(
        r,
        "reproducibility",
        &[10, 30, 50, 70, 90, 100],
        |v| BugReproducibility::from_i32(v).map(|x| x as i32),
        |v| {
            BugReproducibility::from_i32(v)
                .map(|x| x.as_str())
                .unwrap_or("")
        },
    )
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_status(r: &IdNameRef) -> Result<i32, Response> {
    resolve_enum_id(
        r,
        "status",
        &[10, 20, 30, 40, 50, 80, 90],
        |v| BugStatus::from_i32(v).map(|x| x as i32),
        |v| BugStatus::from_i32(v).map(|x| x.as_str()).unwrap_or(""),
    )
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_resolution(r: &IdNameRef) -> Result<i32, Response> {
    resolve_enum_id(
        r,
        "resolution",
        &[10, 20, 30, 40, 50, 60, 70, 80, 90],
        |v| BugResolution::from_i32(v).map(|x| x as i32),
        |v| BugResolution::from_i32(v).map(|x| x.as_str()).unwrap_or(""),
    )
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_relationship_type(r: &IdNameRef) -> Result<i32, Response> {
    resolve_enum_id(
        r,
        "relationship type",
        &[0, 1, 2, 3, 4, 5, 6],
        |v| RelationshipType::from_i32(v).map(|x| x as i32),
        |v| {
            RelationshipType::from_i32(v)
                .map(|x| x.as_str())
                .unwrap_or("")
        },
    )
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_user_ref(db: &Db, r: &IdNameRef) -> Result<Option<User>, Response> {
    if let Some(id) = r.id {
        if id == 0 {
            return Ok(None);
        }
        if id < 0 {
            return Err(json_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid user id: {}", id),
            ));
        }
        return match db.get_user_by_id(id) {
            Ok(Some(u)) => Ok(Some(u)),
            Ok(None) => Err(json_error(
                StatusCode::BAD_REQUEST,
                format!("User #{} not found", id),
            )),
            Err(e) => Err(json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )),
        };
    }

    if let Some(ref name) = r.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        return match db.get_user_by_username(trimmed) {
            Ok(Some(u)) => Ok(Some(u)),
            Ok(None) => Err(json_error(
                StatusCode::BAD_REQUEST,
                format!("User '{}' not found", trimmed),
            )),
            Err(e) => Err(json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )),
        };
    }

    Ok(None)
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn validate_tag_input(db: &Db, input: &RestTagInput) -> Result<ValidatedTag, Response> {
    match input {
        RestTagInput::Ref(r) => {
            if let Some(id) = r.id {
                if id <= 0 {
                    return Err(json_error(StatusCode::BAD_REQUEST, "Invalid tag id"));
                }
                match db.get_tag_by_id(id) {
                    Ok(Some(_)) => Ok(ValidatedTag::ExistingId(id)),
                    Ok(None) => Err(json_error(
                        StatusCode::NOT_FOUND,
                        format!("Tag #{} not found", id),
                    )),
                    Err(e) => Err(json_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("Database error: {}", e),
                    )),
                }
            } else if let Some(ref name) = r.name {
                let trimmed = name.trim();
                if trimmed.is_empty() {
                    return Err(json_error(
                        StatusCode::BAD_REQUEST,
                        "Tag name cannot be empty",
                    ));
                }
                Ok(ValidatedTag::ByName(trimmed.to_string()))
            } else {
                Err(json_error(
                    StatusCode::BAD_REQUEST,
                    "Tag id or name is required",
                ))
            }
        }
        RestTagInput::Name(name) => {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(json_error(
                    StatusCode::BAD_REQUEST,
                    "Tag name cannot be empty",
                ));
            }
            Ok(ValidatedTag::ByName(trimmed.to_string()))
        }
    }
}

// Return the ready-to-send Axum rejection without a heap allocation.
#[allow(clippy::result_large_err)]
pub fn resolve_or_create_tag_id(
    db: &Db,
    actor_id: i64,
    vt: &ValidatedTag,
) -> Result<i64, Response> {
    match vt {
        ValidatedTag::ExistingId(id) => Ok(*id),
        ValidatedTag::ByName(name) => match db.get_tag_by_name(name) {
            Ok(Some(t)) => Ok(t.id),
            Ok(None) => db
                .create_tag(actor_id, name, "")
                .map_err(|e| json_error(StatusCode::BAD_REQUEST, e)),
            Err(e) => Err(json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )),
        },
    }
}

#[cfg(test)]
#[path = "common_test.rs"]
mod tests;
