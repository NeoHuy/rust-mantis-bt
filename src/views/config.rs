use crate::auth::AuthContext;
use crate::models::{
    is_sensitive_config_key, Config, EmailNotificationMatrix, Project, User, WorkflowThresholds,
    WorkflowTransitions, ALL_ACCESS_LEVELS, ALL_STATUSES, CONFIG_TYPE_COMPLEX, CONFIG_TYPE_INT,
    CONFIG_TYPE_STRING, EMAIL_NOTIFICATION_EVENTS,
};
use crate::views::{html_escape, layout};
use axum::response::Html;

fn render_config_subnav(ctx: &AuthContext, active_sub: &str) -> String {
    let mut items = vec![
        (
            "permissions",
            "/adm_permissions_report",
            "Permissions Report",
        ),
        (
            "thresholds",
            "/manage_config_work_threshold",
            "Workflow Thresholds",
        ),
        (
            "workflow",
            "/manage_config_workflow",
            "Workflow Transitions",
        ),
        ("email", "/manage_config_email", "Email Notifications"),
    ];
    if ctx.user.access_level >= 90 {
        items.push(("report", "/adm_config_report", "Configuration Report"));
    }

    let mut html =
        String::from(r#"<nav aria-label="Configuration sections"><ul class="sub-nav-tabs">"#);
    for (key, href, label) in items {
        let cls = if key == active_sub {
            r#" class="active""#
        } else {
            ""
        };
        html.push_str(&format!(
            r#"<li><a href="{}"{}>{}</a></li>"#,
            href, cls, label
        ));
    }
    html.push_str("</ul></nav>");
    html
}

fn render_flash(msg: Option<&str>, err: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(m) = msg {
        if !m.trim().is_empty() {
            out.push_str(&format!(
                r#"<div class="flash-message">{}</div>"#,
                html_escape(crate::views::locale::tr(m))
            ));
        }
    }
    if let Some(e) = err {
        if !e.trim().is_empty() {
            out.push_str(&format!(
                r#"<div class="flash-error">{}</div>"#,
                html_escape(crate::views::locale::tr(e))
            ));
        }
    }
    out
}

fn scope_badge(project_id: i64, project_name: &str) -> String {
    if project_id == 0 {
        if crate::views::locale::language() == "vi" {
            r#"<span class="badge">Tất cả dự án (toàn hệ thống)</span>"#
        } else {
            r#"<span class="badge">All Projects (Global)</span>"#
        }
        .to_string()
    } else {
        format!(
            r#"<span class="badge badge-info">Project: {}</span>"#,
            html_escape(project_name)
        )
    }
}

fn access_level_label(level: i32) -> &'static str {
    for &(code, name) in ALL_ACCESS_LEVELS {
        if code == level {
            return name;
        }
    }
    "custom"
}

fn status_label(status: i32) -> &'static str {
    for &(code, name) in ALL_STATUSES {
        if code == status {
            return name;
        }
    }
    "unknown"
}

pub fn render_permissions_report_page(
    ctx: &AuthContext,
    project_id: i64,
    project_name: &str,
    thresholds: &WorkflowThresholds,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let subnav = render_config_subnav(ctx, "permissions");
    let flash = render_flash(msg, err);

    let mut header_cols = String::new();
    for &(_lvl, name) in ALL_ACCESS_LEVELS {
        header_cols.push_str(&format!(
            r#"<th class="text-center">{}</th>"#,
            html_escape(name)
        ));
    }

    let mut rows = String::new();
    for (idx, desc) in WorkflowThresholds::descriptors().iter().enumerate() {
        let req = (desc.getter)(thresholds);
        let row_cls = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let mut cells = String::new();
        for &(lvl, _) in ALL_ACCESS_LEVELS {
            let mark = if lvl >= req {
                r#"<i class="fa fa-check text-green-600" aria-label="Allowed"></i>"#
            } else {
                r#"<span class="text-gray-300">-</span>"#
            };
            cells.push_str(&format!(r#"<td class="text-center">{}</td>"#, mark));
        }
        rows.push_str(&format!(
            r#"<tr class="{}"><td>{}</td>{}</tr>"#,
            row_cls,
            html_escape(desc.label),
            cells
        ));
    }

    let content = format!(
        r#"{}{}
        <div class="section-title"><i class="fa fa-shield" aria-hidden="true"></i> Permissions Report {}</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-table" aria-hidden="true"></i> {i18n_effective_capability_matrix}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr><th>{i18n_capability}</th>{}</tr>
                        </thead>
                        <tbody>{}</tbody>
                    </table>
                </div>
            </div>
        </div>"#,
        subnav,
        flash,
        scope_badge(project_id, project_name),
        header_cols,
        rows,
        i18n_effective_capability_matrix = crate::views::locale::tr("Effective Capability Matrix"),
        i18n_capability = crate::views::locale::tr("Capability"),
    );

    layout::render_layout("Configuration - Permissions Report", ctx, None, &content)
}

pub fn render_work_threshold_page(
    ctx: &AuthContext,
    project_id: i64,
    project_name: &str,
    thresholds: &WorkflowThresholds,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let subnav = render_config_subnav(ctx, "thresholds");
    let flash = render_flash(msg, err);

    let mut rows = String::new();
    for (idx, desc) in WorkflowThresholds::descriptors().iter().enumerate() {
        let current = (desc.getter)(thresholds);
        let row_cls = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let mut opts = String::new();
        for &(lvl, name) in ALL_ACCESS_LEVELS {
            let sel = if lvl == current { " selected" } else { "" };
            opts.push_str(&format!(
                r#"<option value="{}"{}>{} ({})</option>"#,
                lvl,
                sel,
                html_escape(name),
                lvl
            ));
        }
        rows.push_str(&format!(
            r#"<tr class="{}">
                <td class="label-col"><label for="threshold_{}">{}</label></td>
                <td class="input-col">
                    <select id="threshold_{}" name="threshold_{}" class="!w-auto">{}</select>
                </td>
            </tr>"#,
            row_cls,
            desc.key,
            html_escape(desc.label),
            desc.key,
            desc.key,
            opts
        ));
    }

    let content = format!(
        r#"{}{}
        <div class="section-title"><i class="fa fa-sliders" aria-hidden="true"></i> Workflow Thresholds {}</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-key" aria-hidden="true"></i> {i18n_minimum_access_level_per_action}</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/manage_config_work_threshold_set">
                    <input type="hidden" name="project_id" value="{}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <thead>
                                <tr><th>{i18n_capability}</th><th>{i18n_minimum_access_level}</th></tr>
                            </thead>
                            <tbody>{}</tbody>
                        </table>
                    </div>
                    <div class="widget-toolbox flex gap-2 items-center mt-4">
                        <button type="submit" name="action" value="save" class="btn btn-primary btn-white btn-round btn-sm">
                            <i class="fa fa-save" aria-hidden="true"></i> {i18n_update_configuration}
                        </button>
                        <button type="submit" name="action" value="reset" class="btn btn-danger btn-white btn-round btn-sm">
                            <i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_to_parent_default}
                        </button>
                    </div>
                </form>
            </div>
        </div>"#,
        subnav,
        flash,
        scope_badge(project_id, project_name),
        project_id,
        rows,
        i18n_minimum_access_level_per_action =
            crate::views::locale::tr("Minimum Access Level Per Action"),
        i18n_capability = crate::views::locale::tr("Capability"),
        i18n_minimum_access_level = crate::views::locale::tr("Minimum Access Level"),
        i18n_update_configuration = crate::views::locale::tr("Update Configuration"),
        i18n_reset_to_parent_default = crate::views::locale::tr("Reset to Parent/Default"),
    );

    layout::render_layout("Configuration - Workflow Thresholds", ctx, None, &content)
}

pub fn render_workflow_transitions_page(
    ctx: &AuthContext,
    project_id: i64,
    project_name: &str,
    transitions: &WorkflowTransitions,
    thresholds: &WorkflowThresholds,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let subnav = render_config_subnav(ctx, "workflow");
    let flash = render_flash(msg, err);

    let mut header_cols = String::new();
    for &(_code, name) in ALL_STATUSES {
        header_cols.push_str(&format!(
            r#"<th class="text-center">To: {}</th>"#,
            html_escape(name)
        ));
    }

    let mut matrix_rows = String::new();
    for (idx, &(from_code, from_name)) in ALL_STATUSES.iter().enumerate() {
        let row_cls = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let mut cells = String::new();
        for &(to_code, to_name) in ALL_STATUSES {
            if from_code == to_code {
                cells.push_str(r#"<td class="text-center text-gray-400">-</td>"#);
            } else {
                let checked = if transitions.is_transition_allowed(from_code, to_code) {
                    " checked"
                } else {
                    ""
                };
                cells.push_str(&format!(
                    r#"<td class="text-center"><input type="checkbox" name="trans_{}_{}" value="1"{} aria-label="From {} to {}"></td>"#,
                    from_code,
                    to_code,
                    checked,
                    html_escape(from_name),
                    html_escape(to_name)
                ));
            }
        }
        matrix_rows.push_str(&format!(
            r#"<tr class="{}"><td class="font-bold">From: {} ({})</td>{}</tr>"#,
            row_cls,
            html_escape(from_name),
            from_code,
            cells
        ));
    }

    let mut min_access_rows = String::new();
    for (idx, &(code, name)) in ALL_STATUSES.iter().enumerate() {
        let row_cls = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let current_lvl = transitions.min_access_for_status(10, code, thresholds);
        let mut opts = String::new();
        for &(lvl, lvl_name) in ALL_ACCESS_LEVELS {
            let sel = if lvl == current_lvl { " selected" } else { "" };
            opts.push_str(&format!(
                r#"<option value="{}"{}>{} ({})</option>"#,
                lvl,
                sel,
                html_escape(lvl_name),
                lvl
            ));
        }
        min_access_rows.push_str(&format!(
            r#"<tr class="{}">
                <td class="label-col"><label for="min_access_{}">{} ({})</label></td>
                <td class="input-col"><select id="min_access_{}" name="min_access_{}" class="!w-auto">{}</select></td>
            </tr>"#,
            row_cls,
            code,
            html_escape(name),
            code,
            code,
            code,
            opts
        ));
    }

    let allow_checked = if transitions.allow_close_with_open_children {
        " checked"
    } else {
        ""
    };

    let content = format!(
        r#"{}{}
        <div class="section-title"><i class="fa fa-exchange" aria-hidden="true"></i> Workflow Transitions {}</div>
        <form method="POST" action="/manage_config_workflow_set">
            <input type="hidden" name="project_id" value="{}">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-th" aria-hidden="true"></i> {i18n_allowed_status_transitions}</h4>
                </div>
                <div class="widget-body">
                    <div class="table-responsive">
                        <table class="data-table">
                            <thead>
                                <tr><th>{i18n_current_status}</th>{}</tr>
                            </thead>
                            <tbody>{}</tbody>
                        </table>
                    </div>
                </div>
            </div>

            <div class="widget-box widget-color-blue2 mt-4">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-lock" aria-hidden="true"></i> {i18n_minimum_access_level_amp_dependency}</h4>
                </div>
                <div class="widget-body">
                    <div class="table-responsive">
                        <table class="form-table">
                            <thead>
                                <tr><th>{i18n_target_status}</th><th>{i18n_minimum_access_level}</th></tr>
                            </thead>
                            <tbody>
                                {}
                                <tr>
                                    <td class="label-col"><label for="allow_close_with_open_children">{i18n_allow_resolve_close_with_open_block}</label></td>
                                    <td class="input-col">
                                        <input type="checkbox" id="allow_close_with_open_children" name="allow_close_with_open_children" value="1"{}>
                                        <span class="text-xs text-gray-600">{i18n_when_unchecked_resolving_or_closing}</span>
                                    </td>
                                </tr>
                            </tbody>
                        </table>
                    </div>
                    <div class="widget-toolbox flex gap-2 items-center mt-4">
                        <button type="submit" name="action" value="save" class="btn btn-primary btn-white btn-round btn-sm">
                            <i class="fa fa-save" aria-hidden="true"></i> {i18n_update_workflow}
                        </button>
                        <button type="submit" name="action" value="reset" class="btn btn-danger btn-white btn-round btn-sm">
                            <i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_to_parent_default}
                        </button>
                    </div>
                </div>
            </div>
        </form>"#,
        subnav,
        flash,
        scope_badge(project_id, project_name),
        project_id,
        header_cols,
        matrix_rows,
        min_access_rows,
        allow_checked
    ,
        i18n_allowed_status_transitions = crate::views::locale::tr("Allowed Status Transitions"),
        i18n_current_status = crate::views::locale::tr("Current Status"),
        i18n_minimum_access_level_amp_dependency = crate::views::locale::tr("Minimum Access Level &amp; Dependency Rules"),
        i18n_target_status = crate::views::locale::tr("Target Status"),
        i18n_minimum_access_level = crate::views::locale::tr("Minimum Access Level"),
        i18n_allow_resolve_close_with_open_block = crate::views::locale::tr("Allow Resolve/Close with Open Blocking Issues"),
        i18n_when_unchecked_resolving_or_closing = crate::views::locale::tr("When unchecked, resolving or closing is blocked while unresolved blocking/child issues exist."),
        i18n_update_workflow = crate::views::locale::tr("Update Workflow"),
        i18n_reset_to_parent_default = crate::views::locale::tr("Reset to Parent/Default"),
);

    layout::render_layout("Configuration - Workflow Transitions", ctx, None, &content)
}

pub fn render_email_notifications_page(
    ctx: &AuthContext,
    project_id: i64,
    project_name: &str,
    matrix: &EmailNotificationMatrix,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let subnav = render_config_subnav(ctx, "email");
    let flash = render_flash(msg, err);

    let mut rows = String::new();
    for (idx, &(event_key, event_label)) in EMAIL_NOTIFICATION_EVENTS.iter().enumerate() {
        let rule = matrix.rule_for(event_key);
        let row_cls = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };

        let chk = |field: &str, enabled: bool| -> String {
            let checked = if enabled { " checked" } else { "" };
            format!(
                r#"<td class="text-center"><input type="checkbox" name="email_{}_{}" value="1"{} aria-label="{} {}"></td>"#,
                event_key,
                field,
                checked,
                html_escape(event_label),
                field
            )
        };

        let build_threshold_select = |field: &str, current: i32, include_none: bool| -> String {
            let mut opts = String::new();
            if include_none {
                let sel = if current > 90 { " selected" } else { "" };
                opts.push_str(&format!(r#"<option value="100"{}>(none)</option>"#, sel));
            }
            for &(lvl, name) in ALL_ACCESS_LEVELS {
                let sel = if lvl == current { " selected" } else { "" };
                opts.push_str(&format!(
                    r#"<option value="{}"{}>{}</option>"#,
                    lvl,
                    sel,
                    html_escape(name)
                ));
            }
            format!(
                r#"<select name="email_{}_{}" class="!w-auto text-xs">{}</select>"#,
                event_key, field, opts
            )
        };

        rows.push_str(&format!(
            r#"<tr class="{}">
                <td>{}</td>
                {}
                {}
                {}
                {}
                <td>{}</td>
                <td>{}</td>
            </tr>"#,
            row_cls,
            html_escape(event_label),
            chk("reporter", rule.reporter),
            chk("handler", rule.handler),
            chk("monitor", rule.monitor),
            chk("bugnotes", rule.bugnotes),
            build_threshold_select("min", rule.threshold_min, true),
            build_threshold_select("max", rule.threshold_max, false),
        ));
    }

    let content = format!(
        r#"{}{}
        <div class="section-title"><i class="fa fa-envelope" aria-hidden="true"></i> Email Notifications {}</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-bell" aria-hidden="true"></i> {i18n_notification_matrix_by_event_amp_ro}</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/manage_config_email_set">
                    <input type="hidden" name="project_id" value="{}">
                    <div class="table-responsive">
                        <table class="data-table">
                            <thead>
                                <tr>
                                    <th>{i18n_event}</th>
                                    <th class="text-center">{i18n_reporter}</th>
                                    <th class="text-center">{i18n_handler}</th>
                                    <th class="text-center">{i18n_monitor}</th>
                                    <th class="text-center">{i18n_bugnote_authors}</th>
                                    <th>{i18n_min_access}</th>
                                    <th>{i18n_max_access}</th>
                                </tr>
                            </thead>
                            <tbody>{}</tbody>
                        </table>
                    </div>
                    <div class="widget-toolbox flex gap-2 items-center mt-4">
                        <button type="submit" name="action" value="save" class="btn btn-primary btn-white btn-round btn-sm">
                            <i class="fa fa-save" aria-hidden="true"></i> {i18n_update_email_matrix}
                        </button>
                        <button type="submit" name="action" value="reset" class="btn btn-danger btn-white btn-round btn-sm">
                            <i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_to_parent_default}
                        </button>
                    </div>
                </form>
            </div>
        </div>"#,
        subnav,
        flash,
        scope_badge(project_id, project_name),
        project_id,
        rows,
        i18n_notification_matrix_by_event_amp_ro =
            crate::views::locale::tr("Notification Matrix by Event &amp; Role"),
        i18n_event = crate::views::locale::tr("Event"),
        i18n_reporter = crate::views::locale::tr("Reporter"),
        i18n_handler = crate::views::locale::tr("Handler"),
        i18n_monitor = crate::views::locale::tr("Monitor"),
        i18n_bugnote_authors = crate::views::locale::tr("Bugnote Authors"),
        i18n_min_access = crate::views::locale::tr("Min Access"),
        i18n_max_access = crate::views::locale::tr("Max Access"),
        i18n_update_email_matrix = crate::views::locale::tr("Update Email Matrix"),
        i18n_reset_to_parent_default = crate::views::locale::tr("Reset to Parent/Default"),
    );

    layout::render_layout("Configuration - Email Notifications", ctx, None, &content)
}

#[allow(clippy::too_many_arguments)]
pub fn render_config_report_page(
    ctx: &AuthContext,
    configs: &[Config],
    projects: &[Project],
    users: &[User],
    filter_project_id: Option<i64>,
    filter_user_id: Option<i64>,
    filter_config_id: &str,
    allow_signup: bool,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let subnav = render_config_subnav(ctx, "report");
    let flash = render_flash(msg, err);
    let signup_checked = if allow_signup { " checked" } else { "" };
    let signup_status_badge = if allow_signup {
        format!(
            r#"<span class="badge badge-success">{}</span>"#,
            html_escape(crate::views::locale::tr("Enabled"))
        )
    } else {
        format!(
            r#"<span class="badge badge-danger">{}</span>"#,
            html_escape(crate::views::locale::tr("Disabled"))
        )
    };

    let project_name_for = |pid: i64| -> String {
        if pid == 0 {
            "All Projects".to_string()
        } else {
            projects
                .iter()
                .find(|p| p.id == pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("#{}", pid))
        }
    };

    let user_name_for = |uid: i64| -> String {
        if uid == 0 {
            "All Users".to_string()
        } else {
            users
                .iter()
                .find(|u| u.id == uid)
                .map(|u| u.username.clone())
                .unwrap_or_else(|| format!("user#{}", uid))
        }
    };

    let mut project_filter_opts = format!(
        r#"<option value=""{}>{i18n_all}</option><option value="0"{}>{i18n_all_projects_0}</option>"#,
        if filter_project_id.is_none() {
            " selected"
        } else {
            ""
        },
        if filter_project_id == Some(0) {
            " selected"
        } else {
            ""
        },
        i18n_all = crate::views::locale::tr("All"),
        i18n_all_projects_0 = crate::views::locale::tr("All Projects (0)"),
    );
    let mut project_set_opts = String::from(if crate::views::locale::language() == "vi" {
        r#"<option value="0">Tất cả dự án (0)</option>"#
    } else {
        r#"<option value="0">All Projects (0)</option>"#
    });
    for p in projects {
        let sel = if filter_project_id == Some(p.id) {
            " selected"
        } else {
            ""
        };
        project_filter_opts.push_str(&format!(
            r#"<option value="{}"{}>{}</option>"#,
            p.id,
            sel,
            html_escape(&p.name)
        ));
        project_set_opts.push_str(&format!(
            r#"<option value="{}">{}</option>"#,
            p.id,
            html_escape(&p.name)
        ));
    }

    let mut user_filter_opts = format!(
        r#"<option value=""{}>{i18n_all}</option><option value="0"{}>{i18n_all_users_0}</option>"#,
        if filter_user_id.is_none() {
            " selected"
        } else {
            ""
        },
        if filter_user_id == Some(0) {
            " selected"
        } else {
            ""
        },
        i18n_all = crate::views::locale::tr("All"),
        i18n_all_users_0 = crate::views::locale::tr("All Users (0)"),
    );
    let mut user_set_opts = String::from(if crate::views::locale::language() == "vi" {
        r#"<option value="0">Tất cả người dùng (0)</option>"#
    } else {
        r#"<option value="0">All Users (0)</option>"#
    });
    for u in users {
        let sel = if filter_user_id == Some(u.id) {
            " selected"
        } else {
            ""
        };
        user_filter_opts.push_str(&format!(
            r#"<option value="{}"{}>{}</option>"#,
            u.id,
            sel,
            html_escape(&u.username)
        ));
        user_set_opts.push_str(&format!(
            r#"<option value="{}">{}</option>"#,
            u.id,
            html_escape(&u.username)
        ));
    }

    let mut rows = String::new();
    if configs.is_empty() {
        rows.push_str(
            if crate::views::locale::language()=="vi" {r#"<tr><td colspan="7" class="text-center text-gray-500">Không có cấu hình nào khớp bộ lọc.</td></tr>"#} else {r#"<tr><td colspan="7" class="text-center text-gray-500">No configuration entries match the filter.</td></tr>"#},
        );
    } else {
        for (idx, c) in configs.iter().enumerate() {
            let row_cls = if idx % 2 == 0 {
                "zebra-odd"
            } else {
                "zebra-even"
            };
            let type_label = match c.config_type {
                CONFIG_TYPE_INT => "Int",
                CONFIG_TYPE_STRING => "String",
                CONFIG_TYPE_COMPLEX => "Complex (JSON)",
                _ => "Raw",
            };
            let display_val = if is_sensitive_config_key(&c.config_id) {
                r#"<span class="text-gray-500">&#9679;&#9679;&#9679;&#9679;&#9679;&#9679;&#9679;&#9679;</span>"#.to_string()
            } else {
                format!(r#"<code>{}</code>"#, html_escape(&c.value))
            };
            rows.push_str(&format!(
                r#"<tr class="{}">
                    <td><code>{}</code></td>
                    <td>{}</td>
                    <td>{}</td>
                    <td>{}</td>
                    <td>{}</td>
                    <td class="break-all">{}</td>
                    <td>
                        <form method="POST" action="/adm_config_delete" class="inline-form" data-confirm="Delete this configuration override?">
                            <input type="hidden" name="config_id" value="{}">
                            <input type="hidden" name="project_id" value="{}">
                            <input type="hidden" name="user_id" value="{}">
                            <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete}</button>
                        </form>
                    </td>
                </tr>"#,
                row_cls,
                html_escape(&c.config_id),
                html_escape(&project_name_for(c.project_id)),
                html_escape(&user_name_for(c.user_id)),
                html_escape(access_level_label(c.access_reqd)),
                type_label,
                display_val,
                html_escape(&c.config_id),
                c.project_id,
                c.user_id
            ,
        i18n_delete = crate::views::locale::tr("Delete"),
));
        }
    }

    let content = format!(
        r#"{}{}
        <div class="section-title"><i class="fa fa-cogs" aria-hidden="true"></i> {i18n_configuration_report}</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-user-plus" aria-hidden="true"></i> {i18n_account_self_registration} {signup_status_badge}</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/adm_config_signup_toggle" class="flex flex-wrap gap-3 items-center justify-between">
                    <div>
                        <label for="allow_signup_toggle" class="inline-flex items-center gap-2 text-xs font-bold cursor-pointer">
                            <input type="checkbox" id="allow_signup_toggle" name="allow_signup" value="1"{signup_checked}>
                            <span>{i18n_allow_account_self_registration}</span>
                        </label>
                        <p class="text-xs text-gray-600 mt-1">{i18n_signup_toggle_help}</p>
                    </div>
                    <div>
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> {i18n_save}</button>
                    </div>
                </form>
            </div>
        </div>

        <div class="widget-box widget-color-blue2 mt-4">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-filter" aria-hidden="true"></i> {i18n_filter_configuration_entries}</h4>
            </div>
            <div class="widget-body">
                <form method="GET" action="/adm_config_report" class="flex flex-wrap gap-3 items-end">
                    <div>
                        <label for="filter_config_id" class="block text-xs font-bold mb-1">{i18n_config_option}</label>
                        <input type="text" id="filter_config_id" name="config_id" value="{}" placeholder="e.g. workflow_thresholds">
                    </div>
                    <div>
                        <label for="filter_project_id" class="block text-xs font-bold mb-1">{i18n_project}</label>
                        <select id="filter_project_id" name="project_id" class="!w-auto">{}</select>
                    </div>
                    <div>
                        <label for="filter_user_id" class="block text-xs font-bold mb-1">{i18n_user}</label>
                        <select id="filter_user_id" name="user_id" class="!w-auto">{}</select>
                    </div>
                    <div>
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-search" aria-hidden="true"></i> {i18n_apply_filter}</button>
                    </div>
                </form>
            </div>
        </div>

        <div class="widget-box widget-color-blue2 mt-4">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-list" aria-hidden="true"></i> {i18n_database_configuration_overrides}</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>{i18n_config_option}</th>
                                <th>{i18n_project}</th>
                                <th>{i18n_user}</th>
                                <th>{i18n_access_reqd}</th>
                                <th>{i18n_type}</th>
                                <th>{i18n_value}</th>
                                <th>{i18n_actions}</th>
                            </tr>
                        </thead>
                        <tbody>{}</tbody>
                    </table>
                </div>
            </div>
        </div>

        <div class="widget-box widget-color-blue2 mt-4">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-plus-circle" aria-hidden="true"></i> {i18n_set_configuration_option}</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/adm_config_set">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col"><label for="set_config_id">{i18n_config_option}</label></td>
                                <td class="input-col"><input type="text" id="set_config_id" name="config_id" required placeholder="e.g. require_email_verification"></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="set_project_id">{i18n_project}</label></td>
                                <td class="input-col"><select id="set_project_id" name="project_id" class="!w-auto">{}</select></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="set_user_id">{i18n_user}</label></td>
                                <td class="input-col"><select id="set_user_id" name="user_id" class="!w-auto">{}</select></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="set_config_type">{i18n_type}</label></td>
                                <td class="input-col">
                                    <select id="set_config_type" name="config_type" class="!w-auto">
                                        <option value="2">{i18n_string_2}</option>
                                        <option value="1">{i18n_integer_1}</option>
                                        <option value="3">{i18n_complex_json_3}</option>
                                    </select>
                                </td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="set_value">{i18n_value}</label></td>
                                <td class="input-col"><textarea id="set_value" name="value" rows="3" required></textarea></td>
                            </tr>
                        </table>
                    </div>
                    <div class="widget-toolbox mt-4">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> {i18n_set_configuration_option}</button>
                    </div>
                </form>
            </div>
        </div>"#,
        subnav,
        flash,
        html_escape(filter_config_id),
        project_filter_opts,
        user_filter_opts,
        rows,
        project_set_opts,
        user_set_opts,
        i18n_configuration_report = crate::views::locale::tr("Configuration Report"),
        i18n_account_self_registration = crate::views::locale::tr("Account Self-Registration"),
        i18n_allow_account_self_registration =
            crate::views::locale::tr("Allow account self-registration"),
        i18n_signup_toggle_help = crate::views::locale::tr(
            "Controls public user registration on the login page (/signup_page and /signup). Changes take effect immediately without restarting the server. Administrators can still create accounts manually."
        ),
        i18n_save = crate::views::locale::tr("Save"),
        signup_status_badge = signup_status_badge,
        signup_checked = signup_checked,
        i18n_filter_configuration_entries =
            crate::views::locale::tr("Filter Configuration Entries"),
        i18n_config_option = crate::views::locale::tr("Config Option"),
        i18n_project = crate::views::locale::tr("Project"),
        i18n_user = crate::views::locale::tr("User"),
        i18n_apply_filter = crate::views::locale::tr("Apply Filter"),
        i18n_database_configuration_overrides =
            crate::views::locale::tr("Database Configuration Overrides"),
        i18n_access_reqd = crate::views::locale::tr("Access Reqd"),
        i18n_type = crate::views::locale::tr("Type"),
        i18n_value = crate::views::locale::tr("Value"),
        i18n_actions = crate::views::locale::tr("Actions"),
        i18n_set_configuration_option = crate::views::locale::tr("Set Configuration Option"),
        i18n_string_2 = crate::views::locale::tr("String (2)"),
        i18n_integer_1 = crate::views::locale::tr("Integer (1)"),
        i18n_complex_json_3 = crate::views::locale::tr("Complex / JSON (3)"),
    );

    layout::render_layout("Configuration - Configuration Report", ctx, None, &content)
}

#[allow(dead_code)]
fn _keep_status_label_used() -> &'static str {
    status_label(10)
}

#[cfg(test)]
#[path = "config_test.rs"]
mod tests;
