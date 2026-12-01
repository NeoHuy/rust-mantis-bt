use crate::auth::AuthContext;
use crate::models::{
    ExtendedSiteStats, SiteOverviewStats, SiteRuntimeConfig, SystemCheckItem, SystemCheckStatus,
};
use crate::views::{html_escape, layout};
use axum::response::Html;

/// Renders the `/manage_overview_page` Site Information dashboard (Admin >= 90 only).
pub fn render_manage_overview_page(
    ctx: &AuthContext,
    stats: &SiteOverviewStats,
    runtime: &SiteRuntimeConfig,
    err: Option<&str>,
) -> Html<String> {
    render_manage_overview_page_extended(
        ctx,
        stats,
        runtime,
        &ExtendedSiteStats::default(),
        &[],
        None,
        err,
    )
}

pub fn render_manage_overview_page_extended(
    ctx: &AuthContext,
    stats: &SiteOverviewStats,
    runtime: &SiteRuntimeConfig,
    ext: &ExtendedSiteStats,
    checks: &[SystemCheckItem],
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let msg_banner = msg
        .map(|m| format!(r#"<div class="flash-message">{}</div>"#, html_escape(m)))
        .unwrap_or_default();
    let err_banner = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let runtime_rows_data = [
        (
            "Cookie Secure / HSTS (MANTIS_COOKIE_SECURE)",
            if runtime.cookie_secure {
                "Enabled"
            } else {
                "Disabled"
            },
        ),
        (
            "Attachment Storage (MANTIS_UPLOAD_DIR)",
            if runtime.upload_fs {
                "Filesystem (MANTIS_UPLOAD_DIR)"
            } else {
                "Database-backed"
            },
        ),
        (
            "Mail Transport (MANTIS_MAIL_DRIVER)",
            if runtime.mail_driver.is_empty() {
                "Queue Only"
            } else {
                &runtime.mail_driver
            },
        ),
        (
            "SendGrid Email Dispatcher",
            if runtime.sendgrid_enabled {
                "Enabled"
            } else {
                "Disabled"
            },
        ),
        (
            "SMTP Email Transport",
            if runtime.smtp_enabled {
                "Enabled"
            } else {
                "Disabled"
            },
        ),
        (
            "Jira Cloud Integration",
            if runtime.jira_enabled {
                "Enabled"
            } else {
                "Disabled"
            },
        ),
        (
            "MCP Query Token Auth (MANTIS_ALLOW_QUERY_TOKEN)",
            if runtime.query_token_enabled {
                "Enabled"
            } else {
                "Disabled"
            },
        ),
    ];

    let mut config_rows = String::new();
    for (idx, (k, v)) in runtime_rows_data.iter().enumerate() {
        let row_cls = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        config_rows.push_str(&format!(
            r#"<tr class="{}"><td class="label-col">{}</td><td class="input-col">{}</td></tr>"#,
            row_cls,
            html_escape(k),
            html_escape(v)
        ));
    }

    let mut check_rows = String::new();
    for (idx, c) in checks.iter().enumerate() {
        let row_cls = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let badge = match c.status {
            SystemCheckStatus::Pass => r#"<span class="badge badge-success">PASS</span>"#,
            SystemCheckStatus::Warn => r#"<span class="badge badge-warning">WARN</span>"#,
            SystemCheckStatus::Fail => r#"<span class="badge badge-danger">FAIL</span>"#,
        };
        check_rows.push_str(&format!(
            r#"<tr class="{}"><td class="label-col">{}</td><td class="input-col">{} <span class="text-xs text-gray-600 ml-1">{}</span></td></tr>"#,
            row_cls,
            html_escape(&c.name),
            badge,
            html_escape(&c.detail)
        ));
    }

    let maint_checked = if runtime.maintenance_mode {
        " checked"
    } else {
        ""
    };
    let maint_badge = if runtime.maintenance_mode {
        r#"<span class="badge badge-danger">ENABLED (503 Active)</span>"#
    } else {
        r#"<span class="badge badge-success">Disabled (Online)</span>"#
    };

    let content = format!(
        r#"{}{}
        <div class="section-title"><i class="fa fa-info-circle" aria-hidden="true"></i> Site Information</div>
        <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-server" aria-hidden="true"></i> Application &amp; Database Summary</h4>
                </div>
                <div class="widget-body">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr><td class="label-col">rust-mantis-bt Version</td><td class="input-col"><strong>{}</strong></td></tr>
                            <tr><td class="label-col">Database Engine</td><td class="input-col">SQLite ({}, {} bytes)</td></tr>
                            <tr><td class="label-col">Projects</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Users</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Issues</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Bugnotes</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Bug Attachments</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Project Docs</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Revisions</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Auth Tokens</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Registered Plugins</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">Pending Email Queue</td><td class="input-col">{}</td></tr>
                        </table>
                    </div>
                </div>
            </div>
            <div class="widget-box widget-color-blue2">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-sliders" aria-hidden="true"></i> Runtime Configuration Status</h4>
                </div>
                <div class="widget-body">
                    <div class="table-responsive">
                        <table class="form-table">
                            {}
                        </table>
                    </div>
                </div>
            </div>
        </div>

        <div class="widget-box widget-color-blue2 mt-4">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-stethoscope" aria-hidden="true"></i> System Health &amp; Security Checks</h4>
            </div>
            <div class="widget-body">
                <div class="table-responsive">
                    <table class="form-table">
                        {}
                    </table>
                </div>
            </div>
        </div>

        <div class="grid grid-cols-1 md:grid-cols-2 gap-4 mt-4">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-exchange" aria-hidden="true"></i> Attachment Storage Migration</h4>
                </div>
                <div class="widget-body">
                    <p class="text-xs text-gray-600 mb-3">Migrate bug attachments and project documentation between SQLite BLOBs and <code>MANTIS_UPLOAD_DIR</code>.</p>
                    <form method="POST" action="/manage_attachments_migrate" class="flex flex-wrap gap-2 items-center">
                        <select name="direction" class="!w-auto">
                            <option value="db_to_disk">Database &rarr; Disk</option>
                            <option value="disk_to_db">Disk &rarr; Database</option>
                        </select>
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-play" aria-hidden="true"></i> Run Migration</button>
                    </form>
                </div>
            </div>

            <div class="widget-box widget-color-blue2">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-wrench" aria-hidden="true"></i> Offline Maintenance Mode {}</h4>
                </div>
                <div class="widget-body">
                    <form method="POST" action="/manage_maintenance_toggle">
                        <div class="mb-2">
                            <label class="inline-flex items-center gap-2 text-xs font-bold">
                                <input type="checkbox" name="enabled" value="1"{}> Enable Maintenance Mode (503 for non-admins)
                            </label>
                        </div>
                        <div class="mb-3">
                            <label for="maintenance_message" class="block text-xs font-bold mb-1">Maintenance Message</label>
                            <input type="text" id="maintenance_message" name="message" value="{}" class="w-full">
                        </div>
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> Save Maintenance Settings</button>
                    </form>
                </div>
            </div>
        </div>"#,
        msg_banner,
        err_banner,
        html_escape(env!("CARGO_PKG_VERSION")),
        html_escape(&ext.journal_mode),
        ext.db_size_bytes,
        stats.projects_count,
        stats.users_count,
        stats.issues_count,
        stats.bugnotes_count,
        stats.attachments_count,
        ext.project_files_count,
        ext.revisions_count,
        ext.tokens_count,
        stats.plugins_count,
        stats.pending_emails_count,
        config_rows,
        check_rows,
        maint_badge,
        maint_checked,
        html_escape(&runtime.maintenance_message),
    );

    layout::render_layout("Manage Overview", ctx, None, &content)
}

#[cfg(test)]
#[path = "manage_test.rs"]
mod tests;
