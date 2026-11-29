use crate::auth::AuthContext;
use crate::models::ProjectFile;
use crate::views::{format_timestamp, html_escape, layout};
use axum::response::Html;

fn render_flash(msg: Option<&str>, err: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(m) = msg {
        if !m.trim().is_empty() {
            out.push_str(&format!(
                r#"<div class="flash-message">{}</div>"#,
                html_escape(m)
            ));
        }
    }
    if let Some(e) = err {
        if !e.trim().is_empty() {
            out.push_str(&format!(
                r#"<div class="flash-error">{}</div>"#,
                html_escape(e)
            ));
        }
    }
    out
}

pub fn render_proj_doc_page(
    ctx: &AuthContext,
    project_id: i64,
    project_name: &str,
    files: &[ProjectFile],
    can_manage_docs: bool,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let flash = render_flash(msg, err);

    let add_btn = if can_manage_docs && project_id > 0 {
        format!(
            r#"<a href="/proj_doc_add_page?project_id={}" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-upload" aria-hidden="true"></i> Add Documentation</a>"#,
            project_id
        )
    } else {
        String::new()
    };

    let mut rows = String::new();
    if files.is_empty() {
        rows.push_str(r#"<tr><td colspan="5" class="text-center text-gray-500">No project documentation uploaded yet.</td></tr>"#);
    } else {
        for (idx, f) in files.iter().enumerate() {
            let row_cls = if idx % 2 == 0 {
                "zebra-odd"
            } else {
                "zebra-even"
            };
            let title_display = if f.title.trim().is_empty() {
                &f.filename
            } else {
                &f.title
            };
            let manage_actions = if can_manage_docs {
                format!(
                    r#" <a href="/proj_doc_edit_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-pencil" aria-hidden="true"></i> Edit</a>
                        <form method="POST" action="/proj_doc_delete/{}" class="inline-form" data-confirm="Delete this document?">
                            <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> Delete</button>
                        </form>"#,
                    f.id, f.id
                )
            } else {
                String::new()
            };
            rows.push_str(&format!(
                r#"<tr class="{row_cls}">
                    <td><strong>{title}</strong><div class="text-xs text-gray-600">{desc}</div></td>
                    <td>{filename}</td>
                    <td>{size} bytes</td>
                    <td>{date}</td>
                    <td class="whitespace-nowrap">
                        <a href="/proj_doc_download/{id}" class="btn btn-white btn-round btn-sm"><i class="fa fa-download" aria-hidden="true"></i> Download</a>
                        {manage_actions}
                    </td>
                </tr>"#,
                row_cls = row_cls,
                title = html_escape(title_display),
                desc = html_escape(&f.description),
                filename = html_escape(&f.filename),
                size = f.filesize,
                date = html_escape(&format_timestamp(f.date_added)),
                id = f.id,
                manage_actions = manage_actions,
            ));
        }
    }

    let content = format!(
        r#"{flash}
        <div class="section-title flex items-center justify-between flex-wrap gap-2">
            <span><i class="fa fa-book" aria-hidden="true"></i> Project Documentation &mdash; {project_name}</span>
            {add_btn}
        </div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-files-o" aria-hidden="true"></i> Documents</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>Title / Description</th>
                                <th>Filename</th>
                                <th>Size</th>
                                <th>Uploaded</th>
                                <th>Actions</th>
                            </tr>
                        </thead>
                        <tbody>{rows}</tbody>
                    </table>
                </div>
            </div>
        </div>"#,
        flash = flash,
        project_name = html_escape(project_name),
        add_btn = add_btn,
        rows = rows,
    );

    layout::render_layout("Project Documentation", ctx, None, &content)
}

pub fn render_proj_doc_add_page(
    ctx: &AuthContext,
    project_id: i64,
    project_name: &str,
    err: Option<&str>,
) -> Html<String> {
    let flash = render_flash(None, err);
    let content = format!(
        r#"{flash}
        <div class="section-title"><i class="fa fa-upload" aria-hidden="true"></i> Add Project Documentation &mdash; {project_name}</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-file" aria-hidden="true"></i> Upload Document</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/proj_doc_add" enctype="multipart/form-data">
                    <input type="hidden" name="project_id" value="{project_id}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col"><label for="doc_title">Title</label></td>
                                <td class="input-col"><input type="text" id="doc_title" name="title" required></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="doc_desc">Description</label></td>
                                <td class="input-col"><textarea id="doc_desc" name="description" rows="3"></textarea></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="doc_file">Select File</label></td>
                                <td class="input-col"><input type="file" id="doc_file" name="file" required></td>
                            </tr>
                        </table>
                    </div>
                    <div class="widget-toolbox flex gap-2 mt-4">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-upload" aria-hidden="true"></i> Upload File</button>
                        <a href="/proj_doc_page?project_id={project_id}" class="btn btn-white btn-round btn-sm">Cancel</a>
                    </div>
                </form>
            </div>
        </div>"#,
        flash = flash,
        project_name = html_escape(project_name),
        project_id = project_id,
    );

    layout::render_layout("Project Documentation", ctx, None, &content)
}

pub fn render_proj_doc_edit_page(
    ctx: &AuthContext,
    file: &ProjectFile,
    err: Option<&str>,
) -> Html<String> {
    let flash = render_flash(None, err);
    let content = format!(
        r#"{flash}
        <div class="section-title"><i class="fa fa-pencil" aria-hidden="true"></i> Edit Document</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-file-text-o" aria-hidden="true"></i> {filename}</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/proj_doc_update/{id}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col"><label for="doc_title">Title</label></td>
                                <td class="input-col"><input type="text" id="doc_title" name="title" value="{title}" required></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="doc_desc">Description</label></td>
                                <td class="input-col"><textarea id="doc_desc" name="description" rows="3">{desc}</textarea></td>
                            </tr>
                        </table>
                    </div>
                    <div class="widget-toolbox flex gap-2 mt-4">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> Update Document</button>
                        <a href="/proj_doc_page?project_id={project_id}" class="btn btn-white btn-round btn-sm">Cancel</a>
                    </div>
                </form>
            </div>
        </div>"#,
        flash = flash,
        filename = html_escape(&file.filename),
        id = file.id,
        title = html_escape(&file.title),
        desc = html_escape(&file.description),
        project_id = file.project_id,
    );

    layout::render_layout("Project Documentation", ctx, None, &content)
}

#[cfg(test)]
#[path = "proj_doc_test.rs"]
mod tests;
