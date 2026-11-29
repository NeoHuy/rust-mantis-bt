use crate::auth::AuthContext;
use crate::models::{UserPref, UserProfile, CURATED_TIMEZONES};
use crate::views::{html_escape, layout};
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

pub fn render_account_prefs_page(
    ctx: &AuthContext,
    pref: &UserPref,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let flash = render_flash(msg, err);

    let mut proj_opts = format!(
        r#"<option value="0"{}>All Projects</option>"#,
        if pref.default_project == 0 {
            " selected"
        } else {
            ""
        }
    );
    for (p, depth) in &ctx.visible_projects {
        let indent = "&nbsp;&nbsp;".repeat(*depth);
        let sel = if pref.default_project == p.id {
            " selected"
        } else {
            ""
        };
        proj_opts.push_str(&format!(
            r#"<option value="{}"{}>{}{}</option>"#,
            p.id,
            sel,
            indent,
            html_escape(&p.name)
        ));
    }

    let asc_sel = if pref.bugnote_order.eq_ignore_ascii_case("DESC") {
        ""
    } else {
        " selected"
    };
    let desc_sel = if pref.bugnote_order.eq_ignore_ascii_case("DESC") {
        " selected"
    } else {
        ""
    };

    let mut tz_opts = String::new();
    for &tz in CURATED_TIMEZONES {
        let sel = if pref.timezone == tz { " selected" } else { "" };
        tz_opts.push_str(&format!(
            r#"<option value="{}"{}>{}</option>"#,
            html_escape(tz),
            sel,
            html_escape(tz)
        ));
    }

    let sev_options = |selected_val: i32| -> String {
        let mut out = String::new();
        for (code, label) in [
            (10, "feature"),
            (20, "trivial"),
            (30, "text"),
            (40, "tweak"),
            (50, "minor"),
            (60, "major"),
            (70, "crash"),
            (80, "block"),
        ] {
            let sel = if selected_val == code {
                " selected"
            } else {
                ""
            };
            out.push_str(&format!(
                r#"<option value="{}"{}>{}</option>"#,
                code, sel, label
            ));
        }
        out
    };

    let email_rows = [
        (
            "email_on_new",
            "Email on New",
            pref.email_on_new,
            "email_on_new_min_severity",
            pref.email_on_new_min_severity,
        ),
        (
            "email_on_assigned",
            "Email on Assigned",
            pref.email_on_assigned,
            "email_on_assigned_min_severity",
            pref.email_on_assigned_min_severity,
        ),
        (
            "email_on_feedback",
            "Email on Feedback",
            pref.email_on_feedback,
            "email_on_feedback_min_severity",
            pref.email_on_feedback_min_severity,
        ),
        (
            "email_on_resolved",
            "Email on Resolved",
            pref.email_on_resolved,
            "email_on_resolved_min_severity",
            pref.email_on_resolved_min_severity,
        ),
        (
            "email_on_closed",
            "Email on Closed",
            pref.email_on_closed,
            "email_on_closed_min_severity",
            pref.email_on_closed_min_severity,
        ),
        (
            "email_on_reopened",
            "Email on Reopened",
            pref.email_on_reopened,
            "email_on_reopened_min_severity",
            pref.email_on_reopened_min_severity,
        ),
        (
            "email_on_bugnote",
            "Email on Bugnote",
            pref.email_on_bugnote,
            "email_on_bugnote_min_severity",
            pref.email_on_bugnote_min_severity,
        ),
        (
            "email_on_status",
            "Email on Status Change",
            pref.email_on_status,
            "email_on_status_min_severity",
            pref.email_on_status_min_severity,
        ),
        (
            "email_on_priority",
            "Email on Priority Change",
            pref.email_on_priority,
            "email_on_priority_min_severity",
            pref.email_on_priority_min_severity,
        ),
    ];

    let mut email_rows_html = String::new();
    for (chk_name, label, chk_val, sev_name, sev_val) in email_rows {
        let checked = if chk_val != 0 { " checked" } else { "" };
        email_rows_html.push_str(&format!(
            r#"<tr>
                <td class="label-col"><label for="{chk_name}">{label}</label></td>
                <td class="input-col">
                    <div class="flex items-center gap-3 flex-wrap">
                        <input type="checkbox" id="{chk_name}" name="{chk_name}" value="1"{checked}>
                        <span class="text-xs text-gray-600">Min Severity:</span>
                        <select name="{sev_name}" class="!w-auto text-xs">{sev_opts}</select>
                    </div>
                </td>
            </tr>"#,
            chk_name = chk_name,
            label = label,
            checked = checked,
            sev_name = sev_name,
            sev_opts = sev_options(sev_val),
        ));
    }

    let content = format!(
        r#"{flash}
        <div class="section-title"><i class="fa fa-sliders" aria-hidden="true"></i> Account Preferences</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-cog" aria-hidden="true"></i> Personal Preferences</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/account_prefs_update">
                    <input type="hidden" name="project_id" value="{project_id}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col"><label for="default_project">Default Project</label></td>
                                <td class="input-col"><select id="default_project" name="default_project" class="!w-auto">{proj_opts}</select></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="refresh_delay">Refresh Delay (seconds, 0 = disabled)</label></td>
                                <td class="input-col"><input type="number" id="refresh_delay" name="refresh_delay" min="0" max="3600" value="{refresh_delay}"></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="redirect_delay">Redirect Delay (seconds)</label></td>
                                <td class="input-col"><input type="number" id="redirect_delay" name="redirect_delay" min="0" max="60" value="{redirect_delay}"></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="bugnote_order">Bugnote Order</label></td>
                                <td class="input-col">
                                    <select id="bugnote_order" name="bugnote_order" class="!w-auto">
                                        <option value="ASC"{asc_sel}>Ascending (oldest first)</option>
                                        <option value="DESC"{desc_sel}>Descending (newest first)</option>
                                    </select>
                                </td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="email_bugnote_limit">Email Bugnotes Limit (0 = all)</label></td>
                                <td class="input-col"><input type="number" id="email_bugnote_limit" name="email_bugnote_limit" min="0" max="100" value="{email_bugnote_limit}"></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="timezone">Timezone</label></td>
                                <td class="input-col"><select id="timezone" name="timezone" class="!w-auto">{tz_opts}</select></td>
                            </tr>
                            {email_rows_html}
                        </table>
                    </div>
                    <div class="widget-toolbox flex gap-2 items-center mt-4">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> Update Preferences</button>
                    </div>
                </form>
                <form method="POST" action="/account_prefs_reset" class="mt-2">
                    <input type="hidden" name="project_id" value="{project_id}">
                    <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-undo" aria-hidden="true"></i> Reset Preferences</button>
                </form>
            </div>
        </div>"#,
        flash = flash,
        project_id = pref.project_id,
        proj_opts = proj_opts,
        refresh_delay = pref.refresh_delay,
        redirect_delay = pref.redirect_delay,
        asc_sel = asc_sel,
        desc_sel = desc_sel,
        email_bugnote_limit = pref.email_bugnote_limit,
        tz_opts = tz_opts,
        email_rows_html = email_rows_html,
    );

    layout::render_layout("Account Preferences", ctx, None, &content)
}

pub fn render_profiles_page(
    ctx: &AuthContext,
    profiles: &[UserProfile],
    is_global: bool,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let flash = render_flash(msg, err);
    let title = if is_global {
        "Manage Global Profiles"
    } else {
        "My Account - Profiles"
    };
    let add_action = if is_global {
        "/manage_prof_add"
    } else {
        "/account_prof_add"
    };
    let del_prefix = if is_global {
        "/manage_prof_delete"
    } else {
        "/account_prof_delete"
    };

    let mut rows = String::new();
    if profiles.is_empty() {
        rows.push_str(r#"<tr><td colspan="5" class="text-center text-gray-500">No profiles defined yet.</td></tr>"#);
    } else {
        for (idx, p) in profiles.iter().enumerate() {
            let row_cls = if idx % 2 == 0 {
                "zebra-odd"
            } else {
                "zebra-even"
            };
            let edit_link = if is_global {
                String::new()
            } else {
                format!(
                    r#"<a href="/account_prof_edit_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-pencil" aria-hidden="true"></i> Edit</a> "#,
                    p.id
                )
            };
            rows.push_str(&format!(
                r#"<tr class="{row_cls}">
                    <td>{platform}</td>
                    <td>{os}</td>
                    <td>{os_build}</td>
                    <td>{description}</td>
                    <td class="whitespace-nowrap">
                        {edit_link}
                        <form method="POST" action="{del_prefix}/{id}" class="inline-form" data-confirm="Delete this profile?">
                            <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> Delete</button>
                        </form>
                    </td>
                </tr>"#,
                row_cls = row_cls,
                platform = html_escape(&p.platform),
                os = html_escape(&p.os),
                os_build = html_escape(&p.os_build),
                description = html_escape(&p.description),
                edit_link = edit_link,
                del_prefix = del_prefix,
                id = p.id,
            ));
        }
    }

    let content = format!(
        r#"{flash}
        <div class="section-title"><i class="fa fa-desktop" aria-hidden="true"></i> {title}</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-plus" aria-hidden="true"></i> Add Profile</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="{add_action}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col"><label for="platform">Platform</label></td>
                                <td class="input-col"><input type="text" id="platform" name="platform" required placeholder="e.g. x86_64, ARM64"></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="os">Operating System</label></td>
                                <td class="input-col"><input type="text" id="os" name="os" required placeholder="e.g. macOS, Ubuntu, Windows"></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="os_build">OS Version</label></td>
                                <td class="input-col"><input type="text" id="os_build" name="os_build" required placeholder="e.g. 15.1, 24.04"></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="description">Additional Description</label></td>
                                <td class="input-col"><textarea id="description" name="description" rows="2"></textarea></td>
                            </tr>
                        </table>
                    </div>
                    <div class="widget-toolbox mt-3">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-plus" aria-hidden="true"></i> Add Profile</button>
                    </div>
                </form>
            </div>
        </div>

        <div class="widget-box widget-color-blue2 mt-4">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-list" aria-hidden="true"></i> Existing Profiles</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="data-table">
                        <thead>
                            <tr>
                                <th>Platform</th>
                                <th>OS</th>
                                <th>OS Version</th>
                                <th>Description</th>
                                <th>Actions</th>
                            </tr>
                        </thead>
                        <tbody>{rows}</tbody>
                    </table>
                </div>
            </div>
        </div>"#,
        flash = flash,
        title = html_escape(title),
        add_action = add_action,
        rows = rows,
    );

    layout::render_layout(title, ctx, None, &content)
}

pub fn render_profile_edit_page(
    ctx: &AuthContext,
    profile: &UserProfile,
    err: Option<&str>,
) -> Html<String> {
    let flash = render_flash(None, err);
    let content = format!(
        r#"{flash}
        <div class="section-title"><i class="fa fa-pencil" aria-hidden="true"></i> Edit Profile</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-desktop" aria-hidden="true"></i> Profile Details</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/account_prof_update/{id}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col"><label for="platform">Platform</label></td>
                                <td class="input-col"><input type="text" id="platform" name="platform" value="{platform}" required></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="os">Operating System</label></td>
                                <td class="input-col"><input type="text" id="os" name="os" value="{os}" required></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="os_build">OS Version</label></td>
                                <td class="input-col"><input type="text" id="os_build" name="os_build" value="{os_build}" required></td>
                            </tr>
                            <tr>
                                <td class="label-col"><label for="description">Additional Description</label></td>
                                <td class="input-col"><textarea id="description" name="description" rows="2">{description}</textarea></td>
                            </tr>
                        </table>
                    </div>
                    <div class="widget-toolbox flex gap-2 mt-3">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> Update Profile</button>
                        <a href="/account_prof_menu_page" class="btn btn-white btn-round btn-sm">Cancel</a>
                    </div>
                </form>
            </div>
        </div>"#,
        flash = flash,
        id = profile.id,
        platform = html_escape(&profile.platform),
        os = html_escape(&profile.os),
        os_build = html_escape(&profile.os_build),
        description = html_escape(&profile.description),
    );

    layout::render_layout("My Account - Profiles", ctx, None, &content)
}

#[cfg(test)]
#[path = "prefs_test.rs"]
mod tests;
