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
            html_escape(crate::views::locale::tr(k)),
            html_escape(crate::views::locale::tr(v))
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
            SystemCheckStatus::Pass => {
                if crate::views::locale::language() == "vi" {
                    r#"<span class="badge badge-success">ĐẠT</span>"#
                } else {
                    r#"<span class="badge badge-success">PASS</span>"#
                }
            }
            SystemCheckStatus::Warn => {
                if crate::views::locale::language() == "vi" {
                    r#"<span class="badge badge-warning">CẢNH BÁO</span>"#
                } else {
                    r#"<span class="badge badge-warning">WARN</span>"#
                }
            }
            SystemCheckStatus::Fail => {
                if crate::views::locale::language() == "vi" {
                    r#"<span class="badge badge-danger">LỖI</span>"#
                } else {
                    r#"<span class="badge badge-danger">FAIL</span>"#
                }
            }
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
        if crate::views::locale::language() == "vi" {
            r#"<span class="badge badge-danger">ĐANG BẬT (503)</span>"#
        } else {
            r#"<span class="badge badge-danger">ENABLED (503 Active)</span>"#
        }
    } else {
        if crate::views::locale::language() == "vi" {
            r#"<span class="badge badge-success">Đã tắt (trực tuyến)</span>"#
        } else {
            r#"<span class="badge badge-success">Disabled (Online)</span>"#
        }
    };

    let content = format!(
        r#"{}{}
        <div class="section-title"><i class="fa fa-info-circle" aria-hidden="true"></i> {i18n_site_information}</div>
        <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-server" aria-hidden="true"></i> {i18n_application_amp_database_summary}</h4>
                </div>
                <div class="widget-body">
                    <div class="table-responsive">
                        <table class="form-table"><colgroup><col style="width: 38%"><col></colgroup>
                            <tr><td class="label-col">{i18n_rust_mantis_bt_version}</td><td class="input-col"><strong>{}</strong></td></tr>
                            <tr><td class="label-col">{i18n_database_engine}</td><td class="input-col">SQLite ({}, {} bytes)</td></tr>
                            <tr><td class="label-col">{i18n_projects}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_users}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_issues}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_bugnotes}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_bug_attachments}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_project_docs}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_revisions}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_auth_tokens}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_registered_plugins}</td><td class="input-col">{}</td></tr>
                            <tr><td class="label-col">{i18n_pending_email_queue}</td><td class="input-col">{}</td></tr>
                        </table>
                    </div>
                </div>
            </div>
            <div class="widget-box widget-color-blue2">
                <div class="widget-header">
                    <h4 class="widget-title"><i class="fa fa-sliders" aria-hidden="true"></i> {i18n_runtime_configuration_status}</h4>
                </div>
                <div class="widget-body">
                    <div class="table-responsive">
                        <table class="form-table"><colgroup><col style="width: 38%"><col></colgroup>
                            {}
                        </table>
                    </div>
                </div>
            </div>
        </div>

        <div class="widget-box widget-color-blue2 mt-4">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-stethoscope" aria-hidden="true"></i> {i18n_system_health_amp_security_checks}</h4>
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
                    <h4 class="widget-title"><i class="fa fa-exchange" aria-hidden="true"></i> {i18n_attachment_storage_migration}</h4>
                </div>
                <div class="widget-body">
                    <p class="text-xs text-gray-600 mb-3">{i18n_migrate_bug_attachments_and_project} <code>MANTIS_UPLOAD_DIR</code>.</p>
                    <form method="POST" action="/manage_attachments_migrate" class="flex flex-wrap gap-2 items-center">
                        <select name="direction" class="!w-auto">
                            <option value="db_to_disk">{i18n_database_rarr_disk}</option>
                            <option value="disk_to_db">{i18n_disk_rarr_database}</option>
                        </select>
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-play" aria-hidden="true"></i> {i18n_run_migration}</button>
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
                                <input type="checkbox" name="enabled" value="1"{}> {i18n_enable_maintenance_mode_503_for_non}
                            </label>
                        </div>
                        <div class="mb-3">
                            <label for="maintenance_message" class="block text-xs font-bold mb-1">{i18n_maintenance_message}</label>
                            <input type="text" id="maintenance_message" name="message" value="{}" class="w-full">
                        </div>
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-save" aria-hidden="true"></i> {i18n_save_maintenance_settings}</button>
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
        i18n_site_information = crate::views::locale::tr("Site Information"),
        i18n_application_amp_database_summary =
            crate::views::locale::tr("Application &amp; Database Summary"),
        i18n_rust_mantis_bt_version = crate::views::locale::tr("rust-mantis-bt Version"),
        i18n_database_engine = crate::views::locale::tr("Database Engine"),
        i18n_projects = crate::views::locale::tr("Projects"),
        i18n_users = crate::views::locale::tr("Users"),
        i18n_issues = crate::views::locale::tr("Issues"),
        i18n_bugnotes = crate::views::locale::tr("Bugnotes"),
        i18n_bug_attachments = crate::views::locale::tr("Bug Attachments"),
        i18n_project_docs = crate::views::locale::tr("Project Docs"),
        i18n_revisions = crate::views::locale::tr("Revisions"),
        i18n_auth_tokens = crate::views::locale::tr("Auth Tokens"),
        i18n_registered_plugins = crate::views::locale::tr("Registered Plugins"),
        i18n_pending_email_queue = crate::views::locale::tr("Pending Email Queue"),
        i18n_runtime_configuration_status =
            crate::views::locale::tr("Runtime Configuration Status"),
        i18n_system_health_amp_security_checks =
            crate::views::locale::tr("System Health &amp; Security Checks"),
        i18n_attachment_storage_migration =
            crate::views::locale::tr("Attachment Storage Migration"),
        i18n_migrate_bug_attachments_and_project = crate::views::locale::tr(
            "Migrate bug attachments and project documentation between SQLite BLOBs and"
        ),
        i18n_database_rarr_disk = crate::views::locale::tr("Database &rarr; Disk"),
        i18n_disk_rarr_database = crate::views::locale::tr("Disk &rarr; Database"),
        i18n_run_migration = crate::views::locale::tr("Run Migration"),
        i18n_enable_maintenance_mode_503_for_non =
            crate::views::locale::tr("Enable Maintenance Mode (503 for non-admins)"),
        i18n_maintenance_message = crate::views::locale::tr("Maintenance Message"),
        i18n_save_maintenance_settings = crate::views::locale::tr("Save Maintenance Settings"),
    );

    layout::render_layout("Manage Overview", ctx, None, &content)
}

#[cfg(test)]
#[path = "manage_test.rs"]
mod tests;
