use crate::auth::AuthContext;
use crate::controllers::bugs::{
    max_file_size, parse_multipart_data, sanitize_content_type, sanitize_download_filename,
    validate_attachment_filename,
};
use crate::controllers::{sanitize_error_message, url_encode};
use crate::db::Db;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Default)]
pub struct ProjDocQuery {
    pub project_id: Option<i64>,
    pub msg: Option<String>,
    pub err: Option<String>,
}

fn resolve_doc_project_id(ctx: &AuthContext, query_pid: Option<i64>) -> i64 {
    let pid = query_pid.unwrap_or(ctx.active_project_id);
    if pid > 0 {
        pid
    } else {
        ctx.visible_projects.first().map(|(p, _)| p.id).unwrap_or(0)
    }
}

pub async fn proj_doc_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<ProjDocQuery>,
) -> Response {
    let project_id = resolve_doc_project_id(&ctx, q.project_id);
    if project_id <= 0 {
        return crate::views::proj_doc::render_proj_doc_page(
            &ctx,
            0,
            "No Project Selected",
            &[],
            false,
            q.msg.as_deref(),
            q.err.as_deref(),
        )
        .into_response();
    }

    let eff = db
        .effective_access_level(&ctx.user, project_id)
        .unwrap_or(0);
    if eff < 10 {
        return crate::views::render_access_denied_page(&ctx);
    }

    let proj_name = db
        .get_project_by_id(project_id)
        .ok()
        .flatten()
        .map(|p| p.name)
        .unwrap_or_else(|| format!("Project #{}", project_id));
    let files = db.list_project_files(project_id).unwrap_or_default();
    let can_manage = eff >= 55;

    crate::views::proj_doc::render_proj_doc_page(
        &ctx,
        project_id,
        &proj_name,
        &files,
        can_manage,
        q.msg.as_deref(),
        q.err.as_deref(),
    )
    .into_response()
}

pub async fn proj_doc_add_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<ProjDocQuery>,
) -> Response {
    let project_id = resolve_doc_project_id(&ctx, q.project_id);
    if project_id <= 0 {
        return Redirect::to("/proj_doc_page?err=Select+a+project+first").into_response();
    }
    let eff = db
        .effective_access_level(&ctx.user, project_id)
        .unwrap_or(0);
    if eff < 55 {
        return crate::views::render_access_denied_page(&ctx);
    }
    let proj_name = db
        .get_project_by_id(project_id)
        .ok()
        .flatten()
        .map(|p| p.name)
        .unwrap_or_else(|| format!("Project #{}", project_id));

    crate::views::proj_doc::render_proj_doc_add_page(&ctx, project_id, &proj_name, q.err.as_deref())
        .into_response()
}

pub async fn proj_doc_add(
    State(db): State<Db>,
    ctx: AuthContext,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (form_data, uploaded_files) = parse_multipart_data(&headers, &body);
    let mut form_map: HashMap<String, String> = HashMap::new();
    for (k, v) in form_data {
        form_map.insert(k, v);
    }
    let project_id = form_map
        .get("project_id")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(ctx.active_project_id);
    if project_id <= 0 {
        return Redirect::to("/proj_doc_page?err=Invalid+project").into_response();
    }
    let eff = db
        .effective_access_level(&ctx.user, project_id)
        .unwrap_or(0);
    if eff < 55 {
        return crate::views::render_access_denied_page(&ctx);
    }

    let file = match uploaded_files.into_iter().next() {
        Some(f) if !f.filename.trim().is_empty() => f,
        _ => {
            return Redirect::to(&format!(
                "/proj_doc_add_page?project_id={}&err=File+is+required",
                project_id
            ))
            .into_response()
        }
    };

    if file.data.len() > max_file_size() {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            "File exceeds maximum allowed size",
        )
            .into_response();
    }
    if let Err(e) = validate_attachment_filename(&file.filename) {
        return Redirect::to(&format!(
            "/proj_doc_add_page?project_id={}&err={}",
            project_id,
            url_encode(&sanitize_error_message(&e))
        ))
        .into_response();
    }

    let title = form_map
        .get("title")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&file.filename);
    let desc = form_map.get("description").map(|s| s.trim()).unwrap_or("");

    if let Err(e) = db.create_project_file(
        project_id,
        ctx.user.id,
        title,
        desc,
        &file.filename,
        &file.content_type,
        &file.data,
    ) {
        return Redirect::to(&format!(
            "/proj_doc_add_page?project_id={}&err={}",
            project_id,
            url_encode(&sanitize_error_message(&e))
        ))
        .into_response();
    }

    Redirect::to(&format!(
        "/proj_doc_page?project_id={}&msg=Document+uploaded",
        project_id
    ))
    .into_response()
}

pub async fn proj_doc_edit_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
    Query(q): Query<ProjDocQuery>,
) -> Response {
    let file = match db.get_project_file_meta(id) {
        Ok(Some(f)) => f,
        _ => return crate::views::render_not_found_page(&ctx, "Document not found."),
    };
    let eff = db
        .effective_access_level(&ctx.user, file.project_id)
        .unwrap_or(0);
    if eff < 55 {
        return crate::views::render_access_denied_page(&ctx);
    }
    crate::views::proj_doc::render_proj_doc_edit_page(&ctx, &file, q.err.as_deref()).into_response()
}

#[derive(Deserialize)]
pub struct ProjDocUpdateForm {
    pub title: String,
    pub description: Option<String>,
}

pub async fn proj_doc_update(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
    axum::Form(form): axum::Form<ProjDocUpdateForm>,
) -> Response {
    let file = match db.get_project_file_meta(id) {
        Ok(Some(f)) => f,
        _ => return crate::views::render_not_found_page(&ctx, "Document not found."),
    };
    let eff = db
        .effective_access_level(&ctx.user, file.project_id)
        .unwrap_or(0);
    if eff < 55 {
        return crate::views::render_access_denied_page(&ctx);
    }
    if let Err(e) =
        db.update_project_file(id, &form.title, form.description.as_deref().unwrap_or(""))
    {
        return Redirect::to(&format!(
            "/proj_doc_edit_page/{}?err={}",
            id,
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }
    Redirect::to(&format!(
        "/proj_doc_page?project_id={}&msg=Document+updated",
        file.project_id
    ))
    .into_response()
}

pub async fn proj_doc_delete(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
) -> Response {
    let file = match db.get_project_file_meta(id) {
        Ok(Some(f)) => f,
        _ => return crate::views::render_not_found_page(&ctx, "Document not found."),
    };
    let eff = db
        .effective_access_level(&ctx.user, file.project_id)
        .unwrap_or(0);
    if eff < 55 {
        return crate::views::render_access_denied_page(&ctx);
    }
    let _ = db.delete_project_file(id);
    Redirect::to(&format!(
        "/proj_doc_page?project_id={}&msg=Document+deleted",
        file.project_id
    ))
    .into_response()
}

pub async fn proj_doc_download(
    State(db): State<Db>,
    ctx: AuthContext,
    Path(id): Path<i64>,
) -> Response {
    let (meta, data) = match db.get_project_file_content(id) {
        Ok(Some(res)) => res,
        _ => return crate::views::render_not_found_page(&ctx, "Document not found."),
    };
    let eff = db
        .effective_access_level(&ctx.user, meta.project_id)
        .unwrap_or(0);
    if eff < 10 {
        return crate::views::render_access_denied_page(&ctx);
    }
    let safe_ct = sanitize_content_type(&meta.file_type);
    let safe_name = sanitize_download_filename(&meta.filename);
    (
        [
            (header::CONTENT_TYPE, safe_ct),
            (
                header::CONTENT_DISPOSITION,
                format!(r#"attachment; filename="{}""#, safe_name),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        data,
    )
        .into_response()
}

pub fn router() -> Router<Db> {
    Router::new()
        .route("/proj_doc_page", get(proj_doc_page))
        .route("/proj_doc_add_page", get(proj_doc_add_page))
        .route(
            "/proj_doc_add",
            post(proj_doc_add).layer(axum::extract::DefaultBodyLimit::max(
                max_file_size() + 2 * 1024 * 1024,
            )),
        )
        .route("/proj_doc_edit_page/:id", get(proj_doc_edit_page))
        .route("/proj_doc_update/:id", post(proj_doc_update))
        .route("/proj_doc_delete/:id", post(proj_doc_delete))
        .route("/proj_doc_download/:id", get(proj_doc_download))
}

#[cfg(test)]
#[path = "proj_doc_test.rs"]
mod tests;
