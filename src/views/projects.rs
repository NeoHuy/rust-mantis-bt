use crate::auth::AuthContext;
use crate::models::{
    AccessLevel, Category, Project, ProjectStatus, ProjectVersion, User, ViewState,
};
use crate::views::layout::render_layout;
use crate::views::{format_date, html_escape};
use axum::http::StatusCode;
use axum::response::Html;

pub fn render_manage_proj_page(
    ctx: &AuthContext,
    projects_hierarchy: &[(Project, usize)],
    global_cats: &[(Category, String)],
    users: &[User],
) -> Html<String> {
    let mut proj_rows = String::new();
    for (idx, (p, depth)) in projects_hierarchy.iter().enumerate() {
        let row_class = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let mut indent_str = String::new();
        for _ in 0..*depth {
            indent_str.push_str("&nbsp;&nbsp;&nbsp;&nbsp;");
        }
        let prefix = if *depth > 0 { "» " } else { "" };
        let status_str = ProjectStatus::from_i32(p.status)
            .map(|s| s.as_str())
            .unwrap_or("unknown");
        let view_str = ViewState::from_i32(p.view_state)
            .map(|v| v.as_str())
            .unwrap_or("unknown");
        let enabled_badge = if p.enabled == 1 {
            if crate::views::locale::language() == "vi" {
                r#"<span class="badge badge-success">đã bật</span>"#
            } else {
                r#"<span class="badge badge-success">enabled</span>"#
            }
        } else {
            if crate::views::locale::language() == "vi" {
                r#"<span class="badge badge-danger">đã tắt</span>"#
            } else {
                r#"<span class="badge badge-danger">disabled</span>"#
            }
        };

        proj_rows.push_str(&format!(
            r#"<tr class="{}">
                <td>{}{}<a href="/manage_proj_edit_page/{}"><strong>{}</strong></a></td>
                <td>{}</td>
                <td>{}</td>
                <td>{}</td>
                <td>{}</td>
                <td>
                    <a href="/manage_proj_edit_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-pencil" aria-hidden="true"></i> {i18n_edit}</a>
                </td>
            </tr>"#,
            row_class,
            indent_str,
            prefix,
            p.id,
            html_escape(&p.name),
            html_escape(status_str),
            enabled_badge,
            html_escape(view_str),
            html_escape(&p.description),
            p.id
        ,
        i18n_edit = crate::views::locale::tr("Edit"),
));
    }

    let mut cat_rows = String::new();
    for (idx, (c, assignee_name)) in global_cats.iter().enumerate() {
        let row_class = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };

        cat_rows.push_str(&format!(
            r#"<tr class="{}">
                <td><strong>{}</strong></td>
                <td>{}</td>
                <td>
                    <form action="/manage_proj_cat_delete/{}" method="POST" class="inline-block m-0" data-confirm="Delete category?">
                        <input type="hidden" name="project_id" value="0" />
                        <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete}</button>
                    </form>
                </td>
            </tr>"#,
            row_class,
            html_escape(&c.name),
            html_escape(assignee_name),
            c.id
        ,
        i18n_delete = crate::views::locale::tr("Delete"),
));
    }

    let mut user_opts = String::from(r#"<option value="0">- None -</option>"#);
    for u in users {
        user_opts.push_str(&format!(
            r#"<option value="{}">{}</option>"#,
            u.id,
            html_escape(&u.username)
        ));
    }

    let content = format!(
        r#"
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-folder-open" aria-hidden="true"></i> {i18n_projects}</h4>
                <div class="widget-toolbar">
                    <a href="/manage_proj_create_page" class="btn btn-white btn-round btn-sm"><i class="fa fa-plus" aria-hidden="true"></i> {i18n_create_new_project}</a>
                </div>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>{i18n_name}</th>
                                <th>{i18n_status}</th>
                                <th>{i18n_enabled}</th>
                                <th>{i18n_view_status}</th>
                                <th>{i18n_description}</th>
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

        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-tags" aria-hidden="true"></i> {i18n_global_categories}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>{i18n_category}</th>
                                <th>{i18n_assign_to}</th>
                                <th>{i18n_actions}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {}
                        </tbody>
                    </table>
                </div>

                <form method="POST" action="/manage_proj_cat_add" class="mt-3.5 flex flex-wrap items-center gap-2">
                    <input type="hidden" name="project_id" value="0" />
                    <input type="text" name="name" placeholder="New Global Category" required class="!w-52" />
                    <select name="user_id" class="!w-44">
                        {}
                    </select>
                    <button type="submit" class="btn btn-primary btn-sm"><i class="fa fa-plus" aria-hidden="true"></i> {i18n_add_category}</button>
                </form>
            </div>
        </div>
        "#,
        proj_rows,
        cat_rows,
        user_opts,
        i18n_projects = crate::views::locale::tr("Projects"),
        i18n_create_new_project = crate::views::locale::tr("Create New Project"),
        i18n_name = crate::views::locale::tr("Name"),
        i18n_status = crate::views::locale::tr("Status"),
        i18n_enabled = crate::views::locale::tr("Enabled"),
        i18n_view_status = crate::views::locale::tr("View Status"),
        i18n_description = crate::views::locale::tr("Description"),
        i18n_actions = crate::views::locale::tr("Actions"),
        i18n_global_categories = crate::views::locale::tr("Global Categories"),
        i18n_category = crate::views::locale::tr("Category"),
        i18n_assign_to = crate::views::locale::tr("Assign To"),
        i18n_add_category = crate::views::locale::tr("Add Category"),
    );

    render_layout("Manage Projects", ctx, None, &content)
}

pub fn render_proj_create_page(ctx: &AuthContext) -> Html<String> {
    let content = if crate::views::locale::language() == "vi" {
        r#"
    <div class="widget-box widget-color-blue2">
        <div class="widget-header">
            <h4 class="widget-title"><i class="fa fa-plus-circle" aria-hidden="true"></i> Tạo dự án</h4>
        </div>
        <div class="widget-body">
            <form method="POST" action="/manage_proj_create">
                <div class="table-responsive">
                    <table class="form-table">
                        <tr>
                            <td class="label-col">Tên dự án <span class="required">*</span></td>
                            <td class="input-col"><input type="text" name="name" required autofocus /></td>
                        </tr>
                        <tr>
                            <td class="label-col">Trạng thái</td>
                            <td class="input-col">
                                <select name="status">
                                    <option value="10" selected>đang phát triển</option>
                                    <option value="30">phát hành</option>
                                    <option value="50">ổn định</option>
                                    <option value="70">lỗi thời</option>
                                </select>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">Phạm vi hiển thị</td>
                            <td class="input-col">
                                <select name="view_state">
                                    <option value="10" selected>công khai</option>
                                    <option value="50">riêng tư</option>
                                </select>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">Kế thừa danh mục toàn hệ thống</td>
                            <td class="input-col">
                                <label class="inline-flex items-center cursor-pointer"><input type="checkbox" name="inherit_global" value="1" checked /> Kế thừa danh mục toàn hệ thống</label>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">Mô tả</td>
                            <td class="input-col"><textarea name="description"></textarea></td>
                        </tr>
                    </table>
                </div>
                <div class="mt-3.5 flex flex-wrap gap-2">
                    <button type="submit" class="btn btn-primary"><i class="fa fa-plus" aria-hidden="true"></i> Thêm dự án</button>
                    <a href="/manage_proj_page" class="btn btn-white btn-round">Hủy</a>
                </div>
            </form>
        </div>
    </div>
    "#
    } else {
        r#"
    <div class="widget-box widget-color-blue2">
        <div class="widget-header">
            <h4 class="widget-title"><i class="fa fa-plus-circle" aria-hidden="true"></i> Create Project</h4>
        </div>
        <div class="widget-body">
            <form method="POST" action="/manage_proj_create">
                <div class="table-responsive">
                    <table class="form-table">
                        <tr>
                            <td class="label-col">Project Name <span class="required">*</span></td>
                            <td class="input-col"><input type="text" name="name" required autofocus /></td>
                        </tr>
                        <tr>
                            <td class="label-col">Status</td>
                            <td class="input-col">
                                <select name="status">
                                    <option value="10" selected>development</option>
                                    <option value="30">release</option>
                                    <option value="50">stable</option>
                                    <option value="70">obsolete</option>
                                </select>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">View Status</td>
                            <td class="input-col">
                                <select name="view_state">
                                    <option value="10" selected>public</option>
                                    <option value="50">private</option>
                                </select>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">Inherit Global Categories</td>
                            <td class="input-col">
                                <label class="inline-flex items-center cursor-pointer"><input type="checkbox" name="inherit_global" value="1" checked /> Inherit global categories</label>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">Description</td>
                            <td class="input-col"><textarea name="description"></textarea></td>
                        </tr>
                    </table>
                </div>
                <div class="mt-3.5 flex flex-wrap gap-2">
                    <button type="submit" class="btn btn-primary"><i class="fa fa-plus" aria-hidden="true"></i> Add Project</button>
                    <a href="/manage_proj_page" class="btn btn-white btn-round">Cancel</a>
                </div>
            </form>
        </div>
    </div>
    "#
    };

    render_layout("Create Project", ctx, None, content)
}

#[allow(clippy::too_many_arguments)]
pub fn render_proj_edit_page(
    ctx: &AuthContext,
    project: &Project,
    subprojects: &[(Project, bool)],
    candidate_subprojs: &[Project],
    direct_cats: &[(Category, String)],
    versions: &[ProjectVersion],
    proj_users: &[(User, i32)],
    all_users: &[User],
) -> Html<String> {
    render_proj_edit_page_with_flash(
        ctx,
        project,
        subprojects,
        candidate_subprojs,
        direct_cats,
        versions,
        proj_users,
        all_users,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_proj_edit_page_with_flash(
    ctx: &AuthContext,
    project: &Project,
    subprojects: &[(Project, bool)],
    candidate_subprojs: &[Project],
    direct_cats: &[(Category, String)],
    versions: &[ProjectVersion],
    proj_users: &[(User, i32)],
    all_users: &[User],
    flash: Option<&str>,
) -> Html<String> {
    let mut subproj_rows = String::new();
    for (idx, (child, inherit_parent)) in subprojects.iter().enumerate() {
        let row_class = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let inherit_str = if *inherit_parent { "yes" } else { "no" };
        subproj_rows.push_str(&format!(
            r#"<tr class="{}">
                <td><a href="/manage_proj_edit_page/{}">{}</a></td>
                <td>{}</td>
                <td>
                    <form action="/manage_proj_subproj_delete/{}/{}" method="POST" class="inline-block m-0" data-confirm="Remove subproject relationship?">
                        <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_unlink}</button>
                    </form>
                </td>
            </tr>"#,
            row_class,
            child.id,
            html_escape(&child.name),
            inherit_str,
            project.id,
            child.id
        ,
        i18n_unlink = crate::views::locale::tr("Unlink"),
));
    }

    let mut candidate_subproj_opts = String::new();
    for p in candidate_subprojs {
        candidate_subproj_opts.push_str(&format!(
            r#"<option value="{}">{}</option>"#,
            p.id,
            html_escape(&p.name)
        ));
    }

    let mut cat_rows = String::new();
    for (idx, (c, assignee_name)) in direct_cats.iter().enumerate() {
        let row_class = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };

        let mut cat_user_opts = String::new();
        cat_user_opts.push_str(r#"<option value="0">- None -</option>"#);
        for u in all_users {
            let sel = if u.id == c.user_id { "selected" } else { "" };
            cat_user_opts.push_str(&format!(
                r#"<option value="{}" {}>{}</option>"#,
                u.id,
                sel,
                html_escape(&u.username)
            ));
        }

        cat_rows.push_str(&format!(
            r#"<tr class="{row_class}">
                <td><strong>{name}</strong></td>
                <td>{assignee}</td>
                <td>
                    <form action="/manage_proj_cat_delete/{cat_id}" method="POST" class="inline-block m-0" data-confirm="Delete category?">
                        <input type="hidden" name="project_id" value="{proj_id}" />
                        <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete}</button>
                    </form>
                </td>
            </tr>
            <tr class="{row_class} edit-row bg-[#f9fbfd]">
                <td colspan="3" class="px-3 py-1.5">
                    <form method="POST" action="/manage_proj_cat_update/{cat_id}" class="inline-flex flex-wrap items-center gap-2 m-0">
                        <input type="hidden" name="project_id" value="{proj_id}" />
                        <span class="text-xs text-gray-600 font-semibold">{i18n_edit}</span>
                        <input type="text" name="name" value="{name}" required class="!w-44" placeholder="Category Name" />
                        <label class="text-xs text-gray-600 ml-1">{i18n_assign_to}</label>
                        <select name="user_id" class="!w-40">
                            {cat_user_opts}
                        </select>
                        <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> {i18n_update_category}</button>
                    </form>
                </td>
            </tr>"#,
            row_class = row_class,
            name = html_escape(&c.name),
            assignee = html_escape(assignee_name),
            cat_id = c.id,
            proj_id = project.id,
            cat_user_opts = cat_user_opts
        ,
        i18n_delete = crate::views::locale::tr("Delete"),
        i18n_edit = crate::views::locale::tr("Edit:"),
        i18n_assign_to = crate::views::locale::tr("Assign To:"),
        i18n_update_category = crate::views::locale::tr("Update Category"),
));
    }

    let mut ver_rows = String::new();
    for (idx, v) in versions.iter().enumerate() {
        let row_class = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let rel_badge = if v.released == 1 { "yes" } else { "no" };
        let obs_badge = if v.obsolete == 1 { "yes" } else { "no" };
        let rel_checked = if v.released == 1 { "checked" } else { "" };
        let obs_checked = if v.obsolete == 1 { "checked" } else { "" };
        let date_str = format_date(v.date_order);
        let date_display = if date_str.is_empty() {
            "-".to_string()
        } else {
            date_str.clone()
        };

        ver_rows.push_str(&format!(
            r#"<tr class="{row_class}">
                <td><strong>{version}</strong></td>
                <td>{desc}</td>
                <td>{date_display}</td>
                <td>{rel_badge}</td>
                <td>{obs_badge}</td>
                <td>
                    <form action="/manage_proj_ver_delete/{ver_id}" method="POST" class="inline-block m-0" data-confirm="Delete version?">
                        <input type="hidden" name="project_id" value="{proj_id}" />
                        <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete}</button>
                    </form>
                </td>
            </tr>
            <tr class="{row_class} edit-row bg-[#f9fbfd]">
                <td colspan="6" class="px-3 py-1.5">
                    <form method="POST" action="/manage_proj_ver_update/{ver_id}" class="inline-flex flex-wrap items-center gap-2 m-0">
                        <input type="hidden" name="project_id" value="{proj_id}" />
                        <span class="text-xs text-gray-600 font-semibold">{i18n_edit}</span>
                        <input type="text" name="version" value="{version}" required class="!w-36" placeholder="Version" />
                        <input type="text" name="description" value="{desc}" placeholder="Description" class="!w-48" />
                        <input type="date" name="date_order" value="{date_str}" class="!w-32" title="Date Order" />
                        <label class="flex items-center gap-1 text-xs cursor-pointer"><input type="checkbox" name="released" value="1" {rel_checked} /> {i18n_released}</label>
                        <label class="flex items-center gap-1 text-xs cursor-pointer"><input type="checkbox" name="obsolete" value="1" {obs_checked} /> {i18n_obsolete}</label>
                        <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> {i18n_update_version}</button>
                    </form>
                </td>
            </tr>"#,
            row_class = row_class,
            version = html_escape(&v.version),
            desc = html_escape(&v.description),
            date_display = date_display,
            rel_badge = rel_badge,
            obs_badge = obs_badge,
            ver_id = v.id,
            proj_id = project.id,
            date_str = date_str,
            rel_checked = rel_checked,
            obs_checked = obs_checked,

        i18n_delete = crate::views::locale::tr("Delete"),
        i18n_edit = crate::views::locale::tr("Edit:"),
        i18n_released = crate::views::locale::tr("Released"),
        i18n_obsolete = crate::views::locale::tr("Obsolete"),
        i18n_update_version = crate::views::locale::tr("Update Version"),
));
    }

    let mut user_rows = String::new();
    for (idx, (u, access_level)) in proj_users.iter().enumerate() {
        let row_class = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let lvl_name = AccessLevel::from_i32(*access_level)
            .map(|a| a.as_str())
            .unwrap_or("unknown");
        user_rows.push_str(&format!(
            r#"<tr class="{}">
                <td>{}</td>
                <td>{} ({})</td>
                <td>
                    <form action="/manage_proj_user_remove/{}/{}" method="POST" class="inline-block m-0" data-confirm="Remove user from project?">
                        <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_remove}</button>
                    </form>
                </td>
            </tr>"#,
            row_class,
            html_escape(&u.username),
            html_escape(lvl_name),
            access_level,
            project.id,
            u.id
        ,
        i18n_remove = crate::views::locale::tr("Remove"),
));
    }

    let mut user_select_opts = String::new();
    for u in all_users {
        if !proj_users.iter().any(|(pu, _)| pu.id == u.id) {
            user_select_opts.push_str(&format!(
                r#"<option value="{}">{} ({})</option>"#,
                u.id,
                html_escape(&u.username),
                html_escape(&u.realname)
            ));
        }
    }

    let enabled_checked = if project.enabled == 1 { "checked" } else { "" };
    let inherit_global_checked = if project.inherit_global == 1 {
        "checked"
    } else {
        ""
    };

    let content = format!(
        r#"
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-pencil" aria-hidden="true"></i> Edit Project: {}</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/manage_proj_update/{}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col">{i18n_project_name} <span class="required">*</span></td>
                                <td class="input-col"><input type="text" name="name" value="{}" required /></td>
                            </tr>
                            <tr>
                                <td class="label-col">{i18n_status}</td>
                                <td class="input-col">
                                    <select name="status">
                                        <option value="10" {}>{i18n_development}</option>
                                        <option value="30" {}>{i18n_release}</option>
                                        <option value="50" {}>{i18n_stable}</option>
                                        <option value="70" {}>{i18n_obsolete}</option>
                                    </select>
                                </td>
                            </tr>
                            <tr>
                                <td class="label-col">{i18n_enabled}</td>
                                <td class="input-col">
                                    <label class="inline-flex items-center cursor-pointer"><input type="checkbox" name="enabled" value="1" {} /> {i18n_enabled}</label>
                                </td>
                            </tr>
                            <tr>
                                <td class="label-col">{i18n_view_status}</td>
                                <td class="input-col">
                                    <select name="view_state">
                                        <option value="10" {}>{i18n_public}</option>
                                        <option value="50" {}>{i18n_private}</option>
                                    </select>
                                </td>
                            </tr>
                        <tr>
                            <td class="label-col">{i18n_inherit_global_categories}</td>
                            <td class="input-col">
                                <label class="inline-flex items-center cursor-pointer"><input type="checkbox" name="inherit_global" value="1" {} /> {i18n_inherit_global_categories_alt}</label>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">{i18n_description}</td>
                            <td class="input-col"><textarea name="description">{}</textarea></td>
                        </tr>
                    </table>
                    </div>
                    <div class="mt-3.5 flex flex-wrap gap-2">
                        <button type="submit" class="btn btn-primary"><i class="fa fa-save" aria-hidden="true"></i> {i18n_update_project}</button>
                        <a href="/manage_proj_page" class="btn btn-white btn-round">{i18n_back_to_projects}</a>
                    </div>
                </form>
                <div class="mt-3 pt-3 border-t border-[#e0e6ed]">
                    <form action="/manage_proj_delete/{}" method="POST" class="inline-block m-0" data-confirm="Are you sure you want to delete this project? All associated data will be removed.">
                        <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete_project}</button>
                    </form>
                </div>
            </div>
        </div>

        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-sitemap" aria-hidden="true"></i> {i18n_subprojects}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>{i18n_subproject_name}</th>
                                <th>{i18n_inherit_parent_categories}</th>
                                <th>{i18n_actions}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {}
                        </tbody>
                    </table>
                </div>

                <form method="POST" action="/manage_proj_subproj_add/{}" class="mt-3.5 flex flex-wrap items-center gap-2">
                    <select name="child_id" required class="!w-64">
                        <option value="">- Select Subproject to Link -</option>
                        {}
                    </select>
                    <label class="flex items-center cursor-pointer">
                        <input type="checkbox" name="inherit_parent" value="1" checked /> {i18n_inherit_parent_categories}
                    </label>
                    <button type="submit" class="btn btn-primary btn-sm"><i class="fa fa-link" aria-hidden="true"></i> {i18n_link_subproject}</button>
                </form>
            </div>
        </div>

        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-tags" aria-hidden="true"></i> {i18n_categories}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>{i18n_category}</th>
                                <th>{i18n_assign_to}</th>
                                <th>{i18n_actions}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {}
                        </tbody>
                    </table>
                </div>

                <form method="POST" action="/manage_proj_cat_add" class="mt-3.5 flex flex-wrap items-center gap-2">
                    <input type="hidden" name="project_id" value="{}" />
                    <input type="text" name="name" placeholder="New Category Name" required class="!w-52" />
                    <select name="user_id" class="!w-44">
                        <option value="0">- None -</option>
                        {}
                    </select>
                    <button type="submit" class="btn btn-primary btn-sm"><i class="fa fa-plus" aria-hidden="true"></i> {i18n_add_category}</button>
                </form>
            </div>
        </div>

        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-code-fork" aria-hidden="true"></i> {i18n_versions}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>{i18n_version}</th>
                                <th>{i18n_description}</th>
                                <th>{i18n_date_order}</th>
                                <th>{i18n_released}</th>
                                <th>{i18n_obsolete_alt}</th>
                                <th>{i18n_actions}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {}
                        </tbody>
                    </table>
                </div>

                <form method="POST" action="/manage_proj_ver_add/{}" class="mt-3.5 flex flex-wrap items-center gap-2">
                    <input type="text" name="version" placeholder="Version (e.g. 1.0.0)" required class="!w-40" />
                    <input type="text" name="description" placeholder="Description" class="!w-56" />
                    <input type="date" name="date_order" class="!w-36" placeholder="YYYY-MM-DD" title="Date Order" />
                    <label class="flex items-center cursor-pointer"><input type="checkbox" name="released" value="1" /> {i18n_released}</label>
                    <label class="flex items-center cursor-pointer"><input type="checkbox" name="obsolete" value="1" /> {i18n_obsolete_alt}</label>
                    <button type="submit" class="btn btn-primary btn-sm"><i class="fa fa-plus" aria-hidden="true"></i> {i18n_add_version}</button>
                </form>
            </div>
        </div>

        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-users" aria-hidden="true"></i> {i18n_user_access_amp_overrides}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>{i18n_username}</th>
                                <th>{i18n_project_access_level}</th>
                                <th>{i18n_actions}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {}
                        </tbody>
                    </table>
                </div>

                <form method="POST" action="/manage_proj_user_add/{}" class="mt-3.5 flex flex-wrap items-center gap-2">
                    <select name="user_id" required class="!w-56">
                        <option value="">- Select User -</option>
                        {}
                    </select>
                    <select name="access_level" required class="!w-40">
                        <option value="10">{i18n_viewer_10}</option>
                        <option value="25" selected>{i18n_reporter_25}</option>
                        <option value="40">{i18n_updater_40}</option>
                        <option value="55">{i18n_developer_55}</option>
                        <option value="70">{i18n_manager_70}</option>
                        <option value="90">{i18n_administrator_90}</option>
                    </select>
                    <button type="submit" class="btn btn-primary btn-sm"><i class="fa fa-user-plus" aria-hidden="true"></i> {i18n_add_user}</button>
                </form>
            </div>
        </div>
        "#,
        html_escape(&project.name),
        project.id,
        html_escape(&project.name),
        if project.status == 10 { "selected" } else { "" },
        if project.status == 30 { "selected" } else { "" },
        if project.status == 50 { "selected" } else { "" },
        if project.status == 70 { "selected" } else { "" },
        enabled_checked,
        if project.view_state == 10 {
            "selected"
        } else {
            ""
        },
        if project.view_state == 50 {
            "selected"
        } else {
            ""
        },
        inherit_global_checked,
        html_escape(&project.description),
        project.id,
        subproj_rows,
        project.id,
        candidate_subproj_opts,
        cat_rows,
        project.id,
        {
            let mut opts = String::new();
            for u in all_users {
                opts.push_str(&format!(
                    r#"<option value="{}">{}</option>"#,
                    u.id,
                    html_escape(&u.username)
                ));
            }
            opts
        },
        ver_rows,
        project.id,
        user_rows,
        project.id,
        user_select_opts,
        i18n_project_name = crate::views::locale::tr("Project Name"),
        i18n_status = crate::views::locale::tr("Status"),
        i18n_development = crate::views::locale::tr("development"),
        i18n_release = crate::views::locale::tr("release"),
        i18n_stable = crate::views::locale::tr("stable"),
        i18n_obsolete = crate::views::locale::tr("obsolete"),
        i18n_enabled = crate::views::locale::tr("Enabled"),
        i18n_view_status = crate::views::locale::tr("View Status"),
        i18n_public = crate::views::locale::tr("public"),
        i18n_private = crate::views::locale::tr("private"),
        i18n_inherit_global_categories = crate::views::locale::tr("Inherit Global Categories"),
        i18n_inherit_global_categories_alt = crate::views::locale::tr("Inherit global categories"),
        i18n_description = crate::views::locale::tr("Description"),
        i18n_update_project = crate::views::locale::tr("Update Project"),
        i18n_back_to_projects = crate::views::locale::tr("Back to Projects"),
        i18n_delete_project = crate::views::locale::tr("Delete Project"),
        i18n_subprojects = crate::views::locale::tr("Subprojects"),
        i18n_subproject_name = crate::views::locale::tr("Subproject Name"),
        i18n_inherit_parent_categories = crate::views::locale::tr("Inherit Parent Categories"),
        i18n_actions = crate::views::locale::tr("Actions"),
        i18n_link_subproject = crate::views::locale::tr("Link Subproject"),
        i18n_categories = crate::views::locale::tr("Categories"),
        i18n_category = crate::views::locale::tr("Category"),
        i18n_assign_to = crate::views::locale::tr("Assign To"),
        i18n_add_category = crate::views::locale::tr("Add Category"),
        i18n_versions = crate::views::locale::tr("Versions"),
        i18n_version = crate::views::locale::tr("Version"),
        i18n_date_order = crate::views::locale::tr("Date Order"),
        i18n_released = crate::views::locale::tr("Released"),
        i18n_obsolete_alt = crate::views::locale::tr("Obsolete"),
        i18n_add_version = crate::views::locale::tr("Add Version"),
        i18n_user_access_amp_overrides = crate::views::locale::tr("User Access &amp; Overrides"),
        i18n_username = crate::views::locale::tr("Username"),
        i18n_project_access_level = crate::views::locale::tr("Project Access Level"),
        i18n_viewer_10 = crate::views::locale::tr("viewer (10)"),
        i18n_reporter_25 = crate::views::locale::tr("reporter (25)"),
        i18n_updater_40 = crate::views::locale::tr("updater (40)"),
        i18n_developer_55 = crate::views::locale::tr("developer (55)"),
        i18n_manager_70 = crate::views::locale::tr("manager (70)"),
        i18n_administrator_90 = crate::views::locale::tr("administrator (90)"),
        i18n_add_user = crate::views::locale::tr("Add User"),
    );

    render_layout("Edit Project", ctx, flash, &content)
}

pub fn render_proj_create_error(ctx: &AuthContext, err: &str) -> (StatusCode, Html<String>) {
    let content = format!(
        r#"<p>Failed to create project: {}</p>
        <p class="mt-3"><a href="/manage_proj_create_page" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back}</a></p>"#,
        html_escape(err),
        i18n_back = crate::views::locale::tr("Back"),
    );
    (
        StatusCode::BAD_REQUEST,
        render_layout("Create Project Error", ctx, Some(err), &content),
    )
}

pub fn render_proj_update_error(
    ctx: &AuthContext,
    id: i64,
    err: &str,
) -> (StatusCode, Html<String>) {
    let content = format!(
        r#"<p>Failed to update project: {}</p>
        <p class="mt-3"><a href="/manage_proj_edit_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back}</a></p>"#,
        html_escape(err),
        id,
        i18n_back = crate::views::locale::tr("Back"),
    );
    (
        StatusCode::BAD_REQUEST,
        render_layout("Update Project Error", ctx, Some(err), &content),
    )
}

pub fn render_proj_delete_error(ctx: &AuthContext, err: &str) -> (StatusCode, Html<String>) {
    let content = format!(
        r#"<p>Failed to delete project: {}</p>
        <p class="mt-3"><a href="/manage_proj_page" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back}</a></p>"#,
        html_escape(err),
        i18n_back = crate::views::locale::tr("Back"),
    );
    (
        StatusCode::BAD_REQUEST,
        render_layout("Delete Project Error", ctx, Some(err), &content),
    )
}

pub fn render_subproj_error(ctx: &AuthContext, id: i64, err: &str) -> (StatusCode, Html<String>) {
    let content = format!(
        r#"<p>Failed to modify subproject: {}</p>
        <p class="mt-3"><a href="/manage_proj_edit_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back}</a></p>"#,
        html_escape(err),
        id,
        i18n_back = crate::views::locale::tr("Back"),
    );
    (
        StatusCode::BAD_REQUEST,
        render_layout("Subproject Error", ctx, Some(err), &content),
    )
}

pub fn render_category_error(
    ctx: &AuthContext,
    target_url: &str,
    err: &str,
) -> (StatusCode, Html<String>) {
    let content = format!(
        r#"<p>Failed to process category: {}</p>
        <p class="mt-3"><a href="{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back}</a></p>"#,
        html_escape(err),
        target_url,
        i18n_back = crate::views::locale::tr("Back"),
    );
    (
        StatusCode::BAD_REQUEST,
        render_layout("Category Error", ctx, Some(err), &content),
    )
}

pub fn render_version_error(
    ctx: &AuthContext,
    project_id: i64,
    err: &str,
) -> (StatusCode, Html<String>) {
    let content = format!(
        r#"<p>Failed to process version: {}</p>
        <p class="mt-3"><a href="/manage_proj_edit_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back}</a></p>"#,
        html_escape(err),
        project_id,
        i18n_back = crate::views::locale::tr("Back"),
    );
    (
        StatusCode::BAD_REQUEST,
        render_layout("Version Error", ctx, Some(err), &content),
    )
}

pub fn render_proj_user_error(ctx: &AuthContext, id: i64, err: &str) -> (StatusCode, Html<String>) {
    let content = format!(
        r#"<p>Failed to process project user: {}</p>
        <p class="mt-3"><a href="/manage_proj_edit_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back}</a></p>"#,
        html_escape(err),
        id,
        i18n_back = crate::views::locale::tr("Back"),
    );
    (
        StatusCode::BAD_REQUEST,
        render_layout("Project User Error", ctx, Some(err), &content),
    )
}

pub fn render_proj_copy_section(
    project_id: i64,
    other_projects: &[crate::models::Project],
) -> String {
    if other_projects.is_empty() {
        return String::new();
    }
    let mut opts = String::new();
    for p in other_projects {
        opts.push_str(&format!(
            r#"<option value="{}">{}</option>"#,
            p.id,
            html_escape(&p.name)
        ));
    }

    let copy_row = |action: &str, label: &str| -> String {
        format!(
            r#"<tr>
                <td class="label-col">{label}</td>
                <td class="input-col">
                    <form method="POST" action="{action}/{project_id}" class="flex flex-wrap gap-2 items-center m-0">
                        <select name="direction" class="!w-auto">
                            <option value="from">{i18n_copy_from}</option>
                            <option value="to">{i18n_copy_to}</option>
                        </select>
                        <select name="other_project_id" class="!w-auto">{opts}</select>
                        <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-copy" aria-hidden="true"></i> {i18n_copy}</button>
                    </form>
                </td>
            </tr>"#,
            label = label,
            action = action,
            project_id = project_id,
            opts = opts,
            i18n_copy_from = crate::views::locale::tr("Copy From"),
            i18n_copy_to = crate::views::locale::tr("Copy To"),
            i18n_copy = crate::views::locale::tr("Copy"),
        )
    };

    format!(
        r#"<div class="widget-box widget-color-blue2 mt-4">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-copy" aria-hidden="true"></i> {i18n_cross_project_copy_utilities}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="form-table">
                        {cats}
                        {vers}
                        {users}
                        {cfs}
                    </table>
                </div>
            </div>
        </div>"#,
        cats = copy_row("/manage_proj_copy_categories", "Categories"),
        vers = copy_row("/manage_proj_copy_versions", "Versions"),
        users = copy_row("/manage_proj_copy_users", "Project Users"),
        cfs = copy_row("/manage_proj_copy_custom_fields", "Custom Fields"),
        i18n_cross_project_copy_utilities =
            crate::views::locale::tr("Cross-Project Copy Utilities"),
    )
}

#[cfg(test)]
#[path = "projects_test.rs"]
mod tests;
