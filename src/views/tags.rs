use crate::auth::AuthContext;
use crate::models::Tag;
use crate::views::html_escape;
use crate::views::layout::render_layout;
use axum::response::Html;

pub fn render_manage_tags_page(
    ctx: &AuthContext,
    tags: &[(Tag, i64)],
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let err_banner = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let mut rows_html = String::new();
    if tags.is_empty() {
        rows_html.push_str(
            if crate::views::locale::language()=="vi" {r#"<tr><td colspan="4" class="text-center py-3 text-gray-500">Chưa có thẻ.</td></tr>"#} else {r#"<tr><td colspan="4" class="text-center py-3 text-gray-500">No tags defined.</td></tr>"#},
        );
    } else {
        for (idx, (t, count)) in tags.iter().enumerate() {
            let row_class = if idx % 2 == 0 {
                "zebra-odd"
            } else {
                "zebra-even"
            };
            let actions = if ctx.user.access_level >= 70 {
                format!(
                    r#"<form method="POST" action="/tag_delete/{}" class="inline-block m-0" data-confirm="Delete tag?"><button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete}</button></form>"#,
                    t.id,
                    i18n_delete = crate::views::locale::tr("Delete"),
                )
            } else {
                String::new()
            };
            rows_html.push_str(&format!(
                r#"<tr class="{}">
                    <td><a href="/tag_view_page/{}"><strong>{}</strong></a></td>
                    <td>{}</td>
                    <td><a href="/view_all_bug_page?tag_id={}">{}</a></td>
                    <td>{}</td>
                </tr>"#,
                row_class,
                t.id,
                html_escape(&t.name),
                html_escape(&t.description),
                t.id,
                count,
                actions
            ));
        }
    }

    let create_form = if ctx.user.access_level >= 25 {
        if crate::views::locale::language() == "vi" {
            r#"<div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-plus-circle" aria-hidden="true"></i> Tạo thẻ</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/tag_create">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col">Tên thẻ <span class="required">*</span></td>
                                <td class="input-col"><input type="text" name="name" required></td>
                            </tr>
                            <tr>
                                <td class="label-col">Mô tả</td>
                                <td class="input-col"><textarea name="description"></textarea></td>
                            </tr>
                        </table>
                    </div>
                    <button type="submit" class="btn btn-primary mt-3"><i class="fa fa-plus" aria-hidden="true"></i> Tạo thẻ</button>
                </form>
            </div>
        </div>"#
        } else {
            r#"<div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-plus-circle" aria-hidden="true"></i> Create Tag</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/tag_create">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col">Tag Name <span class="required">*</span></td>
                                <td class="input-col"><input type="text" name="name" required></td>
                            </tr>
                            <tr>
                                <td class="label-col">Description</td>
                                <td class="input-col"><textarea name="description"></textarea></td>
                            </tr>
                        </table>
                    </div>
                    <button type="submit" class="btn btn-primary mt-3"><i class="fa fa-plus" aria-hidden="true"></i> Create Tag</button>
                </form>
            </div>
        </div>"#
        }
    } else {
        ""
    };

    let content = format!(
        r#"{}
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-tags" aria-hidden="true"></i> Manage Tags ({})</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>{i18n_name}</th>
                                <th>{i18n_description}</th>
                                <th>{i18n_issues}</th>
                                <th>{i18n_actions}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {}
                        </tbody>
                    </table>
                </div>
            </div>
        </div>
        {}"#,
        err_banner,
        tags.len(),
        rows_html,
        create_form,
        i18n_name = crate::views::locale::tr("Name"),
        i18n_description = crate::views::locale::tr("Description"),
        i18n_issues = crate::views::locale::tr("Issues"),
        i18n_actions = crate::views::locale::tr("Actions"),
    );

    render_layout("Manage Tags", ctx, msg, &content)
}

pub fn render_tag_view_page(
    ctx: &AuthContext,
    tag: &Tag,
    creator_username: &str,
    count: i64,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let err_banner = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let edit_form = if ctx.user.access_level >= 70 {
        format!(
            r#"<div class="widget-box widget-color-blue2">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-pencil" aria-hidden="true"></i> {i18n_edit_tag}</h4>
                </div>
                <div class="widget-body">
                    <form method="POST" action="/tag_update/{}">
                        <div class="table-responsive">
                            <table class="form-table">
                                <tr>
                                    <td class="label-col">{i18n_tag_name} <span class="required">*</span></td>
                                    <td class="input-col"><input type="text" name="name" value="{}" required></td>
                                </tr>
                                <tr>
                                    <td class="label-col">{i18n_description}</td>
                                    <td class="input-col"><textarea name="description">{}</textarea></td>
                                </tr>
                            </table>
                        </div>
                        <div class="mt-3.5">
                            <button type="submit" class="btn btn-primary"><i class="fa fa-save" aria-hidden="true"></i> {i18n_update_tag}</button>
                        </div>
                    </form>
                </div>
            </div>"#,
            tag.id,
            html_escape(&tag.name),
            html_escape(&tag.description),
            i18n_edit_tag = crate::views::locale::tr("Edit Tag"),
            i18n_tag_name = crate::views::locale::tr("Tag Name"),
            i18n_description = crate::views::locale::tr("Description"),
            i18n_update_tag = crate::views::locale::tr("Update Tag"),
        )
    } else {
        String::new()
    };

    let content = format!(
        r#"{err_banner}
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-tag" aria-hidden="true"></i> Tag: {name}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="form-table">
                        <tr>
                            <td class="label-col">{i18n_tag_name}</td>
                            <td class="input-col"><strong>{name}</strong></td>
                        </tr>
                        <tr>
                            <td class="label-col">{i18n_description}</td>
                            <td class="input-col">{desc}</td>
                        </tr>
                        <tr>
                            <td class="label-col">{i18n_created_by}</td>
                            <td class="input-col">{creator}</td>
                        </tr>
                        <tr>
                            <td class="label-col">{i18n_attached_issues}</td>
                            <td class="input-col">
                                <a href="/view_all_bug_page?tag_id={tag_id}" class="btn btn-white btn-round btn-sm">{count} issue(s) &nearr;</a>
                            </td>
                        </tr>
                    </table>
                </div>
                <div class="mt-3.5 flex flex-wrap gap-2">
                    <a href="/manage_tags_page" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_tags}</a>
                    <a href="/view_all_bug_page?tag_id={tag_id}" class="btn btn-white btn-round btn-sm"><i class="fa fa-list" aria-hidden="true"></i> {i18n_view_attached_issues}</a>
                </div>
            </div>
        </div>
        {edit_form}"#,
        err_banner = err_banner,
        name = html_escape(&tag.name),
        desc = html_escape(&tag.description),
        creator = html_escape(creator_username),
        count = count,
        tag_id = tag.id,
        edit_form = edit_form,
        i18n_tag_name = crate::views::locale::tr("Tag Name"),
        i18n_description = crate::views::locale::tr("Description"),
        i18n_created_by = crate::views::locale::tr("Created By"),
        i18n_attached_issues = crate::views::locale::tr("Attached Issues"),
        i18n_back_to_tags = crate::views::locale::tr("Back to Tags"),
        i18n_view_attached_issues = crate::views::locale::tr("View Attached Issues"),
    );

    render_layout("View Tag", ctx, msg, &content)
}

#[cfg(test)]
#[path = "tags_test.rs"]
mod tests;
