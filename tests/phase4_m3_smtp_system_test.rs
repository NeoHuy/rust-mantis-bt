use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use rust_mantis_bt::controllers::build_router;
use rust_mantis_bt::db::Db;
use rust_mantis_bt::mailer::{SmtpConfig, SmtpMailer, SmtpTlsMode};
use rust_mantis_bt::models::{
    EmailEventRule, EmailNotificationMatrix, UserPref, ACCESS_ADMINISTRATOR, ACCESS_REPORTER,
};
use tower::ServiceExt;

async fn response_text(res: axum::response::Response) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

#[test]
fn test_p4_m3_smtp_message_builder() {
    let mailer = SmtpMailer::new(SmtpConfig {
        host: "127.0.0.1".to_string(),
        port: 2525,
        username: Some("user".to_string()),
        password: Some("pass".to_string()),
        tls_mode: SmtpTlsMode::StartTls,
        from_email: "mantis@example.com".to_string(),
        from_name: "MantisBT".to_string(),
    });
    let msg = mailer
        .build_message("dev@example.com", "Issue #1", "Hello world")
        .unwrap();
    let raw = String::from_utf8_lossy(&msg.formatted()).to_string();
    assert!(raw.contains("mantis@example.com"));
    assert!(raw.contains("dev@example.com"));
    assert!(raw.contains("Issue #1"));
}

#[test]
fn test_p4_m3_email_matrix_and_user_pref_filtering() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();

    let rep_id = db
        .create_user(
            "mail_rep",
            "Rep",
            "mail_rep@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let mon_id = db
        .create_user(
            "mail_mon",
            "Mon",
            "mail_mon@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let pid = db.create_project("MailProj", 10, 10, "Mail", true).unwrap();
    let bug_id = db
        .create_bug(
            pid, rep_id, 1, "Mail bug", "Desc", "", "", 30, 50, 10, "", "", "", "", 10,
        )
        .unwrap();
    db.add_bug_monitor(bug_id, mon_id).unwrap();

    // Disable monitor notifications for resolved events via EmailNotificationMatrix,
    // and set reporter's email_on_resolved_min_severity = 70 (crash), while bug severity is 50 (minor).
    let mut matrix = EmailNotificationMatrix::default();
    matrix.events.insert(
        "resolved".to_string(),
        EmailEventRule {
            reporter: true,
            handler: true,
            monitor: false,
            bugnotes: false,
            threshold_min: 100,
            threshold_max: 90,
        },
    );
    db.set_email_notification_matrix(pid, 0, &matrix).unwrap();

    let pref = UserPref {
        user_id: rep_id,
        project_id: 0,
        email_on_resolved: 1,
        email_on_resolved_min_severity: 70,
        ..Default::default()
    };
    db.upsert_user_pref(&pref).unwrap();

    // Clear any emails queued from create_bug/add_monitor
    db.flush_email_queue().unwrap();

    // Trigger a resolved event
    db.change_bug_status(bug_id, rep_id, 80, 20, None).unwrap();
    let queued = db.list_queued_emails().unwrap();
    // Neither reporter (severity 50 < 70) nor monitor (matrix monitor=false) should receive email
    assert!(queued.is_empty());
}

#[tokio::test]
async fn test_p4_m3_system_checks_attachment_migration_and_maintenance_mode() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let app = build_router(db.clone());

    let admin_id = db
        .create_user(
            "sys_admin",
            "Admin",
            "sysadmin@example.com",
            "pass1234",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let rep_id = db
        .create_user(
            "sys_rep",
            "Rep",
            "sysrep@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let pid = db.create_project("SysProj", 10, 10, "Sys", true).unwrap();

    let admin_cookie = format!(
        "MANTIS_STRING_COOKIE={}",
        db.get_user_by_id(admin_id).unwrap().unwrap().cookie_string
    );
    let rep_cookie = format!(
        "MANTIS_STRING_COOKIE={}",
        db.get_user_by_id(rep_id).unwrap().unwrap().cookie_string
    );

    // 1. System Checks rendered on /manage_overview_page
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/manage_overview_page")
                .header("cookie", &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let html = response_text(res).await;
    assert!(html.contains("System Health &amp; Security Checks"));
    assert!(html.contains("Attachment Storage Migration"));
    assert!(html.contains("Offline Maintenance Mode"));

    // 2. Attachment DB <-> Disk round-trip migration
    let tmp_dir = std::env::temp_dir().join(format!("mantis_mig_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let doc_id = db
        .create_project_file(
            pid,
            admin_id,
            "Spec",
            "Desc",
            "spec.txt",
            "text/plain",
            b"migration-payload-123",
        )
        .unwrap();

    let rep_to_disk = db
        .migrate_attachments("db_to_disk", tmp_dir.to_str())
        .unwrap();
    assert_eq!(rep_to_disk.migrated, 1);
    assert_eq!(rep_to_disk.failed, 0);
    let meta_disk = db.get_project_file_meta(doc_id).unwrap().unwrap();
    assert!(!meta_disk.diskfile.is_empty());

    let rep_to_db = db
        .migrate_attachments("disk_to_db", tmp_dir.to_str())
        .unwrap();
    assert_eq!(rep_to_db.migrated, 1);
    assert_eq!(rep_to_db.failed, 0);
    let (meta_db, bytes) = db.get_project_file_content(doc_id).unwrap().unwrap();
    assert!(meta_db.diskfile.is_empty());
    assert_eq!(bytes, b"migration-payload-123");
    let _ = std::fs::remove_dir_all(&tmp_dir);

    // 3. Maintenance Mode: 503 for non-admin & REST API, 200 for Admin & /login
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/manage_maintenance_toggle")
                .header("cookie", &admin_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("enabled=1&message=Upgrading+database"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);

    // Non-admin gets 503
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/my_view_page")
                .header("cookie", &rep_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    let maint_html = response_text(res).await;
    assert!(maint_html.contains("Upgrading database"));

    // REST API gets 503 JSON
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/rest/issues")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);

    // Admin bypasses maintenance mode
    let res = app
        .oneshot(
            Request::builder()
                .uri("/manage_overview_page")
                .header("cookie", &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}
