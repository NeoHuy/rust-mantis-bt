use crate::auth::AuthContext;
use crate::controllers::{sanitize_error_message, url_encode};
use crate::db::Db;
use crate::models::{
    env_flag_enabled, SiteOverviewStats, SiteRuntimeConfig, SystemCheckItem, SystemCheckStatus,
};
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;

#[derive(Deserialize, Default)]
pub struct ManageOverviewQuery {
    pub msg: Option<String>,
    pub err: Option<String>,
}

pub async fn manage_overview_page(
    State(db): State<Db>,
    ctx: AuthContext,
    Query(q): Query<ManageOverviewQuery>,
) -> Response {
    if ctx.user.access_level < 90 {
        return crate::views::render_access_denied_page(&ctx);
    }

    let (stats, stats_err) = match db.get_site_overview_stats() {
        Ok(s) => (s, None),
        Err(e) => (
            SiteOverviewStats::default(),
            Some(format!("Failed to load database overview counts: {}", e)),
        ),
    };

    let ext = db.get_extended_site_stats();
    let upload_dir = std::env::var("MANTIS_UPLOAD_DIR")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let smtp_enabled = crate::mailer::SmtpMailer::from_env().is_some();
    let sendgrid_enabled = crate::mailer::SendGridMailer::from_env().is_some();
    let mail_driver = crate::mailer::MailDispatcher::from_env()
        .map(|d| d.description())
        .unwrap_or_else(|| "Queue Only".to_string());

    let runtime = SiteRuntimeConfig {
        cookie_secure: env_flag_enabled("MANTIS_COOKIE_SECURE"),
        upload_fs: upload_dir.is_some(),
        sendgrid_enabled,
        smtp_enabled,
        mail_driver: mail_driver.clone(),
        jira_enabled: db.get_jira_config(0).map(|c| c.enabled).unwrap_or(false),
        query_token_enabled: env_flag_enabled("MANTIS_ALLOW_QUERY_TOKEN"),
        maintenance_mode: db.is_maintenance_mode_enabled(),
        maintenance_message: db.get_maintenance_message(),
    };

    let mut checks = vec![
        SystemCheckItem {
            name: "SQLite Integrity (PRAGMA quick_check)".to_string(),
            status: if ext.quick_check_ok {
                SystemCheckStatus::Pass
            } else {
                SystemCheckStatus::Fail
            },
            detail: format!("journal_mode={}", ext.journal_mode),
        },
        SystemCheckItem {
            name: "Default Administrator Password".to_string(),
            status: if ext.default_admin_password_unchanged {
                SystemCheckStatus::Warn
            } else {
                SystemCheckStatus::Pass
            },
            detail: if ext.default_admin_password_unchanged {
                "Default 'administrator' password ('root') is still active — change it!".to_string()
            } else {
                "Default administrator password has been changed.".to_string()
            },
        },
        SystemCheckItem {
            name: "HTTPS Cookie & HSTS (MANTIS_COOKIE_SECURE)".to_string(),
            status: if runtime.cookie_secure {
                SystemCheckStatus::Pass
            } else {
                SystemCheckStatus::Warn
            },
            detail: if runtime.cookie_secure {
                "Secure cookies and HSTS enabled.".to_string()
            } else {
                "Disabled (recommended for production HTTPS).".to_string()
            },
        },
        SystemCheckItem {
            name: "Legacy Plaintext Passwords".to_string(),
            status: if env_flag_enabled("MANTIS_ALLOW_LEGACY_PLAINTEXT_PASSWORD") {
                SystemCheckStatus::Warn
            } else {
                SystemCheckStatus::Pass
            },
            detail: if env_flag_enabled("MANTIS_ALLOW_LEGACY_PLAINTEXT_PASSWORD") {
                "MANTIS_ALLOW_LEGACY_PLAINTEXT_PASSWORD is enabled.".to_string()
            } else {
                "Disabled (PBKDF2-HMAC-SHA256 enforced).".to_string()
            },
        },
        SystemCheckItem {
            name: "Query Token Auth (MANTIS_ALLOW_QUERY_TOKEN)".to_string(),
            status: if runtime.query_token_enabled {
                SystemCheckStatus::Warn
            } else {
                SystemCheckStatus::Pass
            },
            detail: if runtime.query_token_enabled {
                "Enabled (prefer Authorization: Bearer header in production).".to_string()
            } else {
                "Disabled.".to_string()
            },
        },
        SystemCheckItem {
            name: "Mail Transport".to_string(),
            status: if smtp_enabled
                && crate::mailer::SmtpConfig::from_env()
                    .map(|c| {
                        c.tls_mode == crate::mailer::SmtpTlsMode::None
                            && c.username.as_deref().is_some_and(|u| !u.is_empty())
                    })
                    .unwrap_or(false)
            {
                SystemCheckStatus::Warn
            } else if smtp_enabled || sendgrid_enabled {
                SystemCheckStatus::Pass
            } else {
                SystemCheckStatus::Warn
            },
            detail: if smtp_enabled
                && crate::mailer::SmtpConfig::from_env()
                    .map(|c| {
                        c.tls_mode == crate::mailer::SmtpTlsMode::None
                            && c.username.as_deref().is_some_and(|u| !u.is_empty())
                    })
                    .unwrap_or(false)
            {
                format!(
                    "{} (Warning: plaintext SMTP credentials without TLS)",
                    mail_driver
                )
            } else {
                mail_driver
            },
        },
    ];

    if let Some(ref dir) = upload_dir {
        let p = std::path::Path::new(dir);
        let probe_path = p.join(format!(".mantis_probe_{}", std::process::id()));
        let writable = p.is_dir()
            && std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&probe_path)
                .map(|_| {
                    let _ = std::fs::remove_file(&probe_path);
                    true
                })
                .unwrap_or(false);
        checks.push(SystemCheckItem {
            name: "Upload Directory (MANTIS_UPLOAD_DIR)".to_string(),
            status: if writable {
                SystemCheckStatus::Pass
            } else {
                SystemCheckStatus::Fail
            },
            detail: if writable {
                format!("Writable: {}", dir)
            } else {
                format!("Not writable or missing: {}", dir)
            },
        });
    } else {
        checks.push(SystemCheckItem {
            name: "Upload Directory (MANTIS_UPLOAD_DIR)".to_string(),
            status: SystemCheckStatus::Pass,
            detail: "Not set (storing attachments in SQLite database).".to_string(),
        });
    }

    let err_msg = q.err.or(stats_err);
    crate::views::manage::render_manage_overview_page_extended(
        &ctx,
        &stats,
        &runtime,
        &ext,
        &checks,
        q.msg.as_deref(),
        err_msg.as_deref(),
    )
    .into_response()
}

#[derive(Deserialize)]
pub struct MigrateAttachmentsForm {
    pub direction: String,
}

pub async fn manage_attachments_migrate(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<MigrateAttachmentsForm>,
) -> Response {
    if ctx.user.access_level < 90 {
        return crate::views::render_access_denied_page(&ctx);
    }
    let upload_dir = std::env::var("MANTIS_UPLOAD_DIR").ok();
    let direction = form.direction.trim().to_string();
    let db_mig = db.clone();
    let result = tokio::task::spawn_blocking(move || {
        db_mig.migrate_attachments(&direction, upload_dir.as_deref())
    })
    .await
    .map_err(|e| format!("Migration task panicked: {}", e))
    .and_then(|r| r);
    match result {
        Ok(rep) => Redirect::to(&format!(
            "/manage_overview_page?msg={}",
            url_encode(&format!(
                "Attachment migration complete: {} migrated, {} skipped, {} failed.",
                rep.migrated, rep.skipped, rep.failed
            ))
        ))
        .into_response(),
        Err(e) => Redirect::to(&format!(
            "/manage_overview_page?err={}",
            url_encode(&sanitize_error_message(&e))
        ))
        .into_response(),
    }
}

#[derive(Deserialize)]
pub struct MaintenanceToggleForm {
    pub enabled: Option<String>,
    pub message: Option<String>,
}

pub async fn manage_maintenance_toggle(
    State(db): State<Db>,
    ctx: AuthContext,
    axum::Form(form): axum::Form<MaintenanceToggleForm>,
) -> Response {
    if ctx.user.access_level < 90 {
        return crate::views::render_access_denied_page(&ctx);
    }
    let enabled = form.enabled.is_some();
    let msg = form.message.as_deref().unwrap_or("");
    if let Err(e) = db.set_maintenance_mode(enabled, msg) {
        return Redirect::to(&format!(
            "/manage_overview_page?err={}",
            url_encode(&sanitize_error_message(&e.to_string()))
        ))
        .into_response();
    }
    let status_txt = if enabled { "enabled" } else { "disabled" };
    Redirect::to(&format!(
        "/manage_overview_page?msg={}",
        url_encode(&format!("Maintenance mode {}.", status_txt))
    ))
    .into_response()
}

pub fn router() -> Router<Db> {
    Router::new()
        .route("/manage_overview_page", get(manage_overview_page))
        .route(
            "/manage_attachments_migrate",
            post(manage_attachments_migrate),
        )
        .route(
            "/manage_maintenance_toggle",
            post(manage_maintenance_toggle),
        )
}

#[cfg(test)]
#[path = "manage_test.rs"]
mod tests;
