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
    assert_eq!(meta_disk.folder, tmp_dir.to_str().unwrap());

    // Regression check: rows in mantis_bug_file_table uploaded when MANTIS_UPLOAD_DIR is set
    // have content = NULL. Both db_to_disk (skip) and disk_to_db (migrate) must handle it cleanly.
    let bug_id = db
        .create_bug(
            pid,
            admin_id,
            1,
            "Null content bug",
            "Desc",
            "",
            "",
            30,
            50,
            10,
            "",
            "",
            "",
            "",
            10,
        )
        .unwrap();
    let null_diskfile = "bug_null_test.txt";
    std::fs::write(tmp_dir.join(null_diskfile), b"disk-only-bytes").unwrap();
    let null_bug_file_id = {
        let conn = db.conn();
        conn.execute(
            "INSERT INTO mantis_bug_file_table (bug_id, title, description, diskfile, filename, folder, filesize, file_type, date_added, content, user_id)
             VALUES (?1, '', '', ?2, 'null_test.txt', '', 15, 'text/plain', 0, NULL, ?3)",
            rusqlite::params![bug_id, null_diskfile, admin_id],
        )
        .unwrap();
        let inserted_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO mantis_bug_file_table (bug_id, title, description, diskfile, filename, folder, filesize, file_type, date_added, content, user_id)
             VALUES (?1, '', '', '', 'empty_null_test.txt', '', 0, 'text/plain', 0, NULL, ?2)",
            rusqlite::params![bug_id, admin_id],
        )
        .unwrap();
        inserted_id
    };
    let rep_skip_null = db
        .migrate_attachments("db_to_disk", tmp_dir.to_str())
        .unwrap();
    assert_eq!(rep_skip_null.skipped, 3);
    assert_eq!(rep_skip_null.failed, 0);

    let rep_to_db = db
        .migrate_attachments("disk_to_db", tmp_dir.to_str())
        .unwrap();
    assert_eq!(rep_to_db.migrated, 2);
    assert_eq!(rep_to_db.failed, 0);
    let (meta_db, bytes) = db.get_project_file_content(doc_id).unwrap().unwrap();
    assert!(meta_db.diskfile.is_empty());
    assert_eq!(bytes, b"migration-payload-123");
    let (bug_meta, bug_bytes) = db.get_bug_file(null_bug_file_id, "").unwrap().unwrap();
    assert!(bug_meta.diskfile.is_empty());
    assert_eq!(bug_bytes, b"disk-only-bytes");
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

    // MCP endpoint also gets 503 JSON during maintenance mode
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/mcp/sse")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);

    // Non-admin Bearer PAT gets 503 JSON
    let (_, rep_pat) = db.create_api_token(rep_id, "rep-maint-test").unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/rest/issues")
                .header("authorization", format!("Bearer {}", rep_pat))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);

    // Admin Bearer PAT bypasses maintenance mode on REST API
    let (_, admin_pat) = db.create_api_token(admin_id, "admin-maint-test").unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/rest/issues")
                .header("authorization", format!("Bearer {}", admin_pat))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Admin cookie bypasses maintenance mode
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

#[tokio::test]
async fn test_p4_m3_notification_routing_summary_spoof_resistance() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();

    let proj_id = db
        .create_project("SpoofTest", 10, 10, "desc", true)
        .unwrap();
    let rep_id = db
        .create_user(
            "spoof_rep",
            "Reporter",
            "spoof_rep@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let dev_id = db
        .create_user(
            "spoof_dev",
            "Developer",
            "spoof_dev@example.com",
            "pass1234",
            55,
            true,
            false,
        )
        .unwrap();
    let bug_id = db
        .create_bug(
            proj_id,
            rep_id,
            1,
            "New Issue: has been submitted by attacker",
            "has been submitted",
            "",
            "",
            30,
            50,
            10,
            "",
            "",
            "",
            "",
            10,
        )
        .unwrap();
    {
        let conn = db.conn();
        conn.execute(
            "UPDATE mantis_bug_table SET handler_id = ?1 WHERE id = ?2",
            rusqlite::params![dev_id, bug_id],
        )
        .unwrap();
    }

    // Configure matrix: "new" notifies reporter only; "resolved" notifies handler only
    let mut matrix = EmailNotificationMatrix::default();
    matrix.events.insert(
        "new".to_string(),
        EmailEventRule {
            reporter: true,
            handler: false,
            monitor: false,
            bugnotes: false,
            threshold_min: 100,
            threshold_max: 100,
        },
    );
    matrix.events.insert(
        "resolved".to_string(),
        EmailEventRule {
            reporter: false,
            handler: true,
            monitor: false,
            bugnotes: false,
            threshold_min: 100,
            threshold_max: 100,
        },
    );
    db.set_email_notification_matrix(proj_id, 0, &matrix)
        .unwrap();

    db.flush_email_queue().unwrap();

    // Trigger a "resolved" event whose summary & body contain "new issue" / "has been submitted".
    // Must route as "resolved" (handler only), NOT spoofed as "new" (reporter).
    let conn = db.conn();
    db.notify_bug_event_filtered_with_exclude(
        &conn,
        bug_id,
        10,
        &[],
        &[],
        "[SpoofTest 0000001] Status changed to resolved: New Issue: has been submitted",
        "Issue has been submitted in description.",
    );
    drop(conn);

    let emails = db.list_queued_emails().unwrap();
    assert_eq!(emails.len(), 1);
    assert_eq!(emails[0].email, "spoof_dev@example.com");
}

#[tokio::test]
async fn test_phase4_m3_smtp_dispatch_and_notification_fixes() {
    use rust_mantis_bt::mailer::{MailDispatcher, SmtpConfig, SmtpMailer, SmtpTlsMode};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    // 1. Mock TCP SMTP server exercising real SmtpMailer + MailDispatcher::dispatch_pending_queue
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        writer
            .write_all(b"220 localhost ESMTP Mock\r\n")
            .await
            .unwrap();
        let mut received_data = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            let upper = line.to_ascii_uppercase();
            if upper.starts_with("EHLO") || upper.starts_with("HELO") {
                writer
                    .write_all(b"250-localhost\r\n250 OK\r\n")
                    .await
                    .unwrap();
            } else if upper.starts_with("MAIL FROM:") || upper.starts_with("RCPT TO:") {
                writer.write_all(b"250 OK\r\n").await.unwrap();
            } else if upper == "DATA" {
                writer
                    .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                    .await
                    .unwrap();
                while let Ok(Some(dline)) = lines.next_line().await {
                    if dline == "." {
                        break;
                    }
                    received_data.push_str(&dline);
                    received_data.push('\n');
                }
                writer.write_all(b"250 Queued\r\n").await.unwrap();
            } else if upper == "QUIT" {
                writer.write_all(b"221 Bye\r\n").await.unwrap();
                break;
            } else {
                writer.write_all(b"250 OK\r\n").await.unwrap();
            }
        }
        received_data
    });

    let db = Db::open_in_memory().unwrap();
    db.queue_direct_email("smtp_test@example.com", "SMTP Subject", "Hello via SMTP")
        .unwrap();
    assert_eq!(db.list_queued_emails().unwrap().len(), 1);

    let cfg = SmtpConfig {
        host: "127.0.0.1".to_string(),
        port: addr.port(),
        username: None,
        password: None,
        tls_mode: SmtpTlsMode::None,
        from_email: "noreply@example.com".to_string(),
        from_name: "Mantis".to_string(),
    };
    let dispatcher = MailDispatcher::Smtp(SmtpMailer::new(cfg));
    dispatcher.dispatch_pending_queue(&db).await.unwrap();

    let raw_data = server_task.await.unwrap();
    assert!(raw_data.contains("SMTP Subject"));
    assert!(raw_data.contains("Hello via SMTP"));
    assert!(db.list_queued_emails().unwrap().is_empty());

    // 2. Removed user from private project does not receive bugnote-author notifications
    let priv_pid = db
        .create_project("PrivProj", 10, 50, "Private", false)
        .unwrap();
    let rep_id = db
        .create_user(
            "priv_rep",
            "Rep",
            "priv_rep@example.com",
            "Pass1234!",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let ex_member_id = db
        .create_user(
            "ex_mem",
            "Ex",
            "ex_mem@example.com",
            "Pass1234!",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    db.set_project_user(priv_pid, rep_id, ACCESS_REPORTER)
        .unwrap();
    db.set_project_user(priv_pid, ex_member_id, ACCESS_REPORTER)
        .unwrap();

    let bug_id = db
        .create_bug(
            priv_pid,
            rep_id,
            1,
            "Public Issue In Priv Proj",
            "desc",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            10,
        )
        .unwrap();
    db.add_bugnote(bug_id, ex_member_id, "Comment before removal", 10)
        .unwrap();
    // Remove ex_member from private project
    db.remove_project_user(priv_pid, ex_member_id).unwrap();

    let mut matrix = EmailNotificationMatrix::default();
    matrix.events.insert(
        "resolved".to_string(),
        EmailEventRule {
            reporter: false,
            handler: false,
            monitor: false,
            bugnotes: true,
            threshold_min: 100,
            threshold_max: 100,
        },
    );
    db.set_email_notification_matrix(priv_pid, 0, &matrix)
        .unwrap();
    db.flush_email_queue().unwrap();
    db.change_bug_status(bug_id, rep_id, 80, 20, None).unwrap();
    assert!(db
        .list_queued_emails()
        .unwrap()
        .iter()
        .all(|e| e.email != "ex_mem@example.com"));

    // 3. Mention emails respect email_on_bugnote = 0 (user HAS project access)
    let mention_target = db
        .create_user(
            "no_mention_mail",
            "NoMail",
            "nomention@example.com",
            "Pass1234!",
            55,
            true,
            false,
        )
        .unwrap();
    db.set_project_user(priv_pid, mention_target, 55).unwrap();
    let pref = rust_mantis_bt::models::UserPref {
        user_id: mention_target,
        project_id: 0,
        email_on_bugnote: 0,
        email_on_status: 1,
        ..Default::default()
    };
    db.upsert_user_pref(&pref).unwrap();
    db.flush_email_queue().unwrap();
    // Even on a resolved issue (status=80) with "[Status changed" in text, bugnote mention uses email_on_bugnote
    db.notify_bug_mentions_with_event(
        bug_id,
        rep_id,
        &["no_mention_mail".to_string()],
        false,
        false,
        "[Status changed to closed] Hey @no_mention_mail",
    )
    .unwrap();
    assert!(db.list_queued_emails().unwrap().is_empty());

    // 3b. Priority change emits priority notification & respects email_on_priority
    let mut pri_pref = pref.clone();
    pri_pref.email_on_priority = 1;
    db.upsert_user_pref(&pri_pref).unwrap();
    let mut pri_matrix = EmailNotificationMatrix::default();
    pri_matrix.events.insert(
        "priority".to_string(),
        EmailEventRule {
            reporter: false,
            handler: false,
            monitor: false,
            bugnotes: false,
            threshold_min: 55,
            threshold_max: 55,
        },
    );
    db.set_email_notification_matrix(priv_pid, 0, &pri_matrix)
        .unwrap();
    db.flush_email_queue().unwrap();
    db.update_bug_fields(
        bug_id,
        rep_id,
        rust_mantis_bt::models::BugUpdate {
            priority: Some(50),
            ..Default::default()
        },
    )
    .unwrap();
    let pri_emails = db.list_queued_emails().unwrap();
    assert!(pri_emails
        .iter()
        .any(|e| e.email == "nomention@example.com" && e.subject.contains("Priority changed")));

    // 3b-atomic. Simultaneous priority + status change via update_bug_and_status_atomic queues both notifications
    pri_pref.email_on_closed = 1;
    db.upsert_user_pref(&pri_pref).unwrap();
    pri_matrix.events.insert(
        "closed".to_string(),
        EmailEventRule {
            reporter: false,
            handler: false,
            monitor: false,
            bugnotes: false,
            threshold_min: 55,
            threshold_max: 55,
        },
    );
    db.set_email_notification_matrix(priv_pid, 0, &pri_matrix)
        .unwrap();
    db.flush_email_queue().unwrap();
    db.update_bug_and_status_atomic(
        bug_id,
        rep_id,
        rust_mantis_bt::models::BugUpdate {
            priority: Some(60),
            ..Default::default()
        },
        Some((90, 20)),
        &[],
    )
    .unwrap();
    let both_emails = db.list_queued_emails().unwrap();
    assert!(both_emails
        .iter()
        .any(|e| e.email == "nomention@example.com" && e.subject.contains("Priority changed")));
    assert!(both_emails.iter().any(|e| {
        e.email == "nomention@example.com" && e.subject.contains("Status changed to closed")
    }));

    // 3c. Private-note email respects per-recipient view_private_bugnote override
    let strict_dev_th = rust_mantis_bt::models::WorkflowThresholds {
        view_private_bugnote: ACCESS_ADMINISTRATOR,
        ..Default::default()
    };
    db.set_workflow_thresholds(priv_pid, mention_target, &strict_dev_th)
        .unwrap();
    let mut note_matrix = EmailNotificationMatrix::default();
    note_matrix.events.insert(
        "bugnote".to_string(),
        EmailEventRule {
            reporter: false,
            handler: false,
            monitor: false,
            bugnotes: false,
            threshold_min: 55,
            threshold_max: 55,
        },
    );
    db.set_email_notification_matrix(priv_pid, 0, &note_matrix)
        .unwrap();
    db.flush_email_queue().unwrap();
    db.add_bugnote(bug_id, rep_id, "Private note for admins only", 50)
        .unwrap();
    assert!(db
        .list_queued_emails()
        .unwrap()
        .iter()
        .all(|e| e.email != "nomention@example.com"));

    // 4. Missing disk-backed project document returns None (HTTP 404) instead of empty 200
    let missing_fid = db
        .create_project_file(
            priv_pid,
            rep_id,
            "Missing Doc",
            "desc",
            "doc.txt",
            "text/plain",
            &[],
        )
        .unwrap();
    {
        let conn = db.conn();
        conn.execute(
            "UPDATE mantis_project_file_table SET diskfile = 'nonexistent_diskfile_12345.txt' WHERE id = ?1",
            rusqlite::params![missing_fid],
        )
        .unwrap();
    }
    assert!(db.get_project_file_content(missing_fid).unwrap().is_none());
}
