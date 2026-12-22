use super::common::{json_error, load_viewable_bug, upload_dir};
use crate::auth::ApiAuth;
use crate::controllers::bugs::{
    max_file_size, parse_multipart_data, sanitize_content_type, sanitize_download_filename,
    validate_attachment_filename, UploadedFile,
};
use crate::db::Db;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

/// Maximum number of files accepted in a single REST upload request.
pub(crate) const MAX_FILES_PER_REQUEST: usize = 10;
/// Base64 encoding expands 3 raw bytes into 4 ASCII characters.
const BASE64_EXPANSION_NUM: usize = 4;
const BASE64_EXPANSION_DEN: usize = 3;
/// Framing overhead for JSON keys or multipart boundaries.
const UPLOAD_ENVELOPE_BYTES: usize = 2 * 1024 * 1024;
const MIN_UPLOAD_BODY_BYTES: usize = 25 * 1024 * 1024;

pub(crate) fn upload_body_limit() -> usize {
    // Allow up to MAX_FILES_PER_REQUEST files, each up to max_file_size() with 4/3 base64 overhead,
    // plus framing headroom for multipart/JSON envelopes.
    let max_encoded_per_file = max_file_size()
        .saturating_mul(BASE64_EXPANSION_NUM)
        .div_ceil(BASE64_EXPANSION_DEN);
    max_encoded_per_file
        .saturating_mul(MAX_FILES_PER_REQUEST)
        .saturating_add(UPLOAD_ENVELOPE_BYTES)
        .max(MIN_UPLOAD_BODY_BYTES)
}

#[derive(Deserialize, Default)]
pub struct FileDownloadQuery {
    pub format: Option<String>,
    pub encoding: Option<String>,
}

#[derive(Deserialize)]
pub struct JsonFileInput {
    #[serde(alias = "filename")]
    name: String,
    content: String,
    content_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum JsonFilesUploadPayload {
    Many { files: Vec<JsonFileInput> },
    Single(JsonFileInput),
}

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3).saturating_mul(4));
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(B64_ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
        out.push(B64_ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if !cleaned.len().is_multiple_of(4) {
        return Err("Invalid base64 length".to_string());
    }

    let val_of = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let num_chunks = cleaned.len() / 4;
    for (idx, chunk) in cleaned.as_chunks::<4>().0.iter().enumerate() {
        let is_last = idx + 1 == num_chunks;
        let c0 = val_of(chunk[0]).ok_or_else(|| "Invalid base64 character".to_string())?;
        let c1 = val_of(chunk[1]).ok_or_else(|| "Invalid base64 character".to_string())?;

        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' {
                return Err("Invalid base64 padding".to_string());
            }
            out.push((c0 << 2) | (c1 >> 4));
        } else if chunk[3] == b'=' {
            if !is_last {
                return Err("Invalid base64 padding".to_string());
            }
            let c2 = val_of(chunk[2]).ok_or_else(|| "Invalid base64 character".to_string())?;
            out.push((c0 << 2) | (c1 >> 4));
            out.push(((c1 & 0x0f) << 4) | (c2 >> 2));
        } else {
            let c2 = val_of(chunk[2]).ok_or_else(|| "Invalid base64 character".to_string())?;
            let c3 = val_of(chunk[3]).ok_or_else(|| "Invalid base64 character".to_string())?;
            out.push((c0 << 2) | (c1 >> 4));
            out.push(((c1 & 0x0f) << 4) | (c2 >> 2));
            out.push(((c2 & 0x03) << 6) | c3);
        }
    }
    Ok(out)
}

fn infer_content_type(filename: &str, provided: Option<&str>) -> String {
    if let Some(ct) = provided.map(str::trim).filter(|s| !s.is_empty()) {
        return sanitize_content_type(ct);
    }
    let ext = std::path::Path::new(filename)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" | "log" | "md" | "diff" | "patch" | "csv" | "toml" | "yaml" | "yml" => "text/plain",
        "json" => "application/json",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
    .to_string()
}

#[allow(clippy::result_large_err)]
pub(super) fn decode_inputs(inputs: Vec<JsonFileInput>) -> Result<Vec<UploadedFile>, Response> {
    let max_bytes = max_file_size();
    let mut parsed_files = Vec::new();
    if inputs.len() > MAX_FILES_PER_REQUEST {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            format!("Maximum {} files allowed per upload", MAX_FILES_PER_REQUEST),
        ));
    }
    for item in inputs {
        let trimmed_name = item.name.trim().to_string();
        // Reject obviously oversized base64 payloads before allocating decoded buffer
        let approx_len = (item.content.len() / 4).saturating_mul(3);
        if approx_len > max_bytes.saturating_add(3) {
            return Err(json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "File exceeds maximum allowed size",
            ));
        }
        let data = match decode_base64(&item.content) {
            Ok(bytes) => bytes,
            Err(e) => {
                return Err(json_error(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid base64 content for '{}': {}", trimmed_name, e),
                ))
            }
        };
        let content_type = infer_content_type(&trimmed_name, item.content_type.as_deref());
        parsed_files.push(UploadedFile {
            filename: trimmed_name,
            content_type,
            data,
        });
    }

    for f in &parsed_files {
        if f.data.len() > max_bytes {
            return Err(json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "File exceeds maximum allowed size",
            ));
        }
        if let Err(e) = validate_attachment_filename(&f.filename) {
            return Err(json_error(StatusCode::BAD_REQUEST, e));
        }
    }
    Ok(parsed_files)
}

fn file_json(db: &Db, meta: &crate::models::BugFile, bytes: &[u8]) -> serde_json::Value {
    let name = db
        .get_user_by_id(meta.user_id)
        .ok()
        .flatten()
        .map(|u| u.username);
    json!({"id":meta.id,"reporter":{"id":meta.user_id,"name":name},"filename":meta.filename,"size":meta.filesize,
"content_type":meta.file_type,"created_at":super::common::iso_timestamp(meta.date_added),"user_id":meta.user_id,"content":encode_base64(bytes)})
}

pub async fn rest_list_issue_files(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    if let Err(resp) = load_viewable_bug(&db, &auth.user, id) {
        return resp;
    }

    let Ok(files) = db.list_bug_files(id) else {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list files");
    };
    let dir = upload_dir();
    let mut remaining = upload_body_limit();
    let mut files_json = Vec::new();
    for f in files {
        let encoded = (f.filesize as usize).div_ceil(3).saturating_mul(4);
        let Some(left) = remaining.checked_sub(encoded) else {
            return json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Download these files individually",
            );
        };
        remaining = left;
        let Ok(Some((meta, bytes))) = db.get_bug_file(f.id, &dir) else {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Attachment unavailable");
        };
        if bytes.len() as i64 != f.filesize {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Attachment size mismatch",
            );
        }
        if meta.bug_id != id {
            return json_error(StatusCode::NOT_FOUND, "Attachment not found");
        }
        files_json.push(file_json(&db, &meta, &bytes));
    }
    Json(json!({ "files": files_json })).into_response()
}

pub async fn rest_add_issue_files(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    if eff < crate::models::ACCESS_REPORTER {
        return json_error(
            StatusCode::FORBIDDEN,
            "Reporter access required to upload attachments",
        );
    }

    let is_multipart = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|ct| ct.to_ascii_lowercase().starts_with("multipart/form-data"))
        .unwrap_or(false);

    let max_bytes = max_file_size();
    let uploaded: Vec<UploadedFile> = if is_multipart {
        let (_, files) = parse_multipart_data(&headers, &body);
        files
    } else {
        let payload: JsonFilesUploadPayload = match serde_json::from_slice(&body) {
            Ok(p) => p,
            Err(e) => {
                return json_error(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid upload payload: {}", e),
                )
            }
        };
        let inputs = match payload {
            JsonFilesUploadPayload::Many { files } => files,
            JsonFilesUploadPayload::Single(file) => vec![file],
        };
        match decode_inputs(inputs) {
            Ok(v) => v,
            Err(resp) => return resp,
        }
    };

    if uploaded.is_empty() {
        if body.len() > max_bytes {
            return json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "File exceeds maximum allowed size",
            );
        }
        return json_error(StatusCode::BAD_REQUEST, "At least one file is required");
    }

    if uploaded.len() > MAX_FILES_PER_REQUEST {
        return json_error(
            StatusCode::BAD_REQUEST,
            format!("Maximum {} files allowed per upload", MAX_FILES_PER_REQUEST),
        );
    }

    for f in &uploaded {
        if f.data.len() > max_bytes {
            return json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("File '{}' exceeds maximum allowed size", f.filename),
            );
        }
        if let Err(e) = validate_attachment_filename(&f.filename) {
            return json_error(StatusCode::BAD_REQUEST, e);
        }
    }

    let dir = upload_dir();
    let mut created = Vec::with_capacity(uploaded.len());
    for f in uploaded {
        let size = f.data.len() as i64;
        let filename = f.filename.trim().to_string();
        let ct = sanitize_content_type(&f.content_type);
        match db.add_bug_file(id, auth.user.id, &filename, &ct, f.data, &dir) {
            Ok(file_id) => {
                let meta = db.get_bug_file_meta(file_id).ok().flatten();
                created.push(json!({
                    "id": file_id,
                    "filename": meta.as_ref().map(|m| m.filename.as_str()).unwrap_or(&filename),
                    "size": meta.as_ref().map(|m| m.filesize).unwrap_or(size),
                    "content_type": meta.as_ref().map(|m| m.file_type.as_str()).unwrap_or(&ct),
                    "created_at": meta.as_ref().map(|m| m.date_added).unwrap_or(0),
                    "user_id": auth.user.id
                }));
            }
            Err(e) => return json_error(StatusCode::BAD_REQUEST, e),
        }
    }

    (StatusCode::CREATED, Json(json!({ "files": created }))).into_response()
}

pub async fn rest_get_issue_file(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, file_id)): Path<(i64, i64)>,
    Query(q): Query<FileDownloadQuery>,
) -> Response {
    if let Err(resp) = load_viewable_bug(&db, &auth.user, id) {
        return resp;
    }

    let dir = upload_dir();
    let (meta, bytes) = match db.get_bug_file(file_id, &dir) {
        Ok(Some((m, b))) if m.bug_id == id => (m, b),
        Ok(_) => return json_error(StatusCode::NOT_FOUND, "Attachment not found"),
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        }
    };

    if meta.filesize < 0 || i64::try_from(bytes.len()).ok() != Some(meta.filesize) {
        eprintln!(
            "[rest] attachment #{} on issue #{} unavailable: expected {} bytes, read {} bytes",
            file_id,
            id,
            meta.filesize,
            bytes.len()
        );
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Attachment unavailable");
    }

    if !q
        .format
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("raw"))
        || q.encoding.as_deref() == Some("base64")
    {
        return Json(json!({"files":[file_json(&db,&meta,&bytes)]})).into_response();
    }

    let content_type = sanitize_content_type(&meta.file_type);
    let safe_filename = sanitize_download_filename(&meta.filename);
    let disp = format!("attachment; filename=\"{}\"", safe_filename);

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_DISPOSITION, disp),
            (
                header::HeaderName::from_static("x-content-type-options"),
                "nosniff".to_string(),
            ),
        ],
        bytes,
    )
        .into_response()
}

pub async fn rest_delete_issue_file(
    State(db): State<Db>,
    auth: ApiAuth,
    Path((id, file_id)): Path<(i64, i64)>,
) -> Response {
    let (_bug, eff) = match load_viewable_bug(&db, &auth.user, id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    match db.get_bug_file_meta(file_id) {
        Ok(Some(m)) if m.bug_id == id => {}
        Ok(_) => return json_error(StatusCode::NOT_FOUND, "Attachment not found"),
        Err(e) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        }
    }

    if eff < crate::models::ACCESS_MANAGER {
        return json_error(
            StatusCode::FORBIDDEN,
            "Manager access required to delete attachments",
        );
    }

    let dir = upload_dir();
    if let Err(e) = db.delete_bug_file(file_id, &dir) {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to delete attachment: {}", e),
        );
    }

    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
#[path = "issue_files_test.rs"]
mod tests;
