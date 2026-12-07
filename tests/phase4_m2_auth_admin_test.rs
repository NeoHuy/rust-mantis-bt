use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use rust_mantis_bt::controllers::build_router;
use rust_mantis_bt::db::Db;
use rust_mantis_bt::models::{
    UserPref, ACCESS_ADMINISTRATOR, ACCESS_DEVELOPER, ACCESS_REPORTER, CONFIG_TYPE_STRING,
};
use tower::ServiceExt;

async fn response_text(res: axum::response::Response) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

#[tokio::test]
async fn test_p4_m2_prefs_bugnote_order_and_default_project() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let app = build_router(db.clone());

    let rep_id = db
        .create_user(
            "p4m2_rep",
            "Rep",
            "rep@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let pid = db.create_project("PrefProj", 10, 10, "Pref", true).unwrap();
    let bug_id = db
        .create_bug(
            pid, rep_id, 1, "Pref bug", "Desc", "", "", 30, 50, 10, "", "", "", "", 10,
        )
        .unwrap();
    db.add_bugnote(bug_id, rep_id, "FIRST_NOTE_UNIQUE", 10)
        .unwrap();
    db.add_bugnote(bug_id, rep_id, "SECOND_NOTE_UNIQUE", 10)
        .unwrap();

    // Set default_project + DESC bugnote_order
    let pref = UserPref {
        user_id: rep_id,
        project_id: 0,
        default_project: pid,
        bugnote_order: "DESC".to_string(),
        refresh_delay: 45,
        ..Default::default()
    };
    db.upsert_user_pref(&pref).unwrap();

    let rep_cookie = format!(
        "MANTIS_STRING_COOKIE={}",
        db.get_user_by_id(rep_id).unwrap().unwrap().cookie_string
    );

    // Without MANTIS_PROJECT_COOKIE, default_project is used on /my_view_page and refresh_delay meta is injected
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
    assert_eq!(res.status(), StatusCode::OK);
    let html = response_text(res).await;
    assert!(html.contains(r#"<meta http-equiv="refresh" content="45">"#));
    assert!(html.contains("PrefProj"));

    // /view_bug_page shows SECOND_NOTE_UNIQUE before FIRST_NOTE_UNIQUE
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/view_bug_page/{}", bug_id))
                .header("cookie", &rep_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let html = response_text(res).await;
    let pos_second = html.find("SECOND_NOTE_UNIQUE").unwrap();
    let pos_first = html.find("FIRST_NOTE_UNIQUE").unwrap();
    assert!(pos_second < pos_first);
}

#[tokio::test]
async fn test_p4_m2_lost_password_anti_enumeration_and_reset() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let app = build_router(db.clone());

    let uid = db
        .create_user(
            "reset_user",
            "Reset User",
            "reset@example.com",
            "OldPass123!",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let old_cookie = db.get_user_by_id(uid).unwrap().unwrap().cookie_string;

    // Anti-enumeration: unknown user gets identical 200 generic message
    let res_unknown = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/lost_pwd")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("identifier=does_not_exist@example.com"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_unknown.status(), StatusCode::OK);
    let body_unknown = response_text(res_unknown).await;

    let res_known = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/lost_pwd")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("identifier=reset@example.com"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_known.status(), StatusCode::OK);
    let body_known = response_text(res_known).await;
    assert_eq!(body_unknown, body_known);

    // Immediate second request is throttled (no duplicate reset email)
    let res_throttled = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/lost_pwd")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("identifier=reset@example.com"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_throttled.status(), StatusCode::OK);

    // Extract token from queued email (still only 1 email due to rate limit)
    let emails = db.list_queued_emails().unwrap();
    assert_eq!(emails.len(), 1);
    let token = emails[0]
        .body
        .split("token=")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();

    // Submit password reset
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/verify_reset")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "token={}&password=NewStrongPass99!&password_confirm=NewStrongPass99!",
                    token
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Cookie rotated
    let updated = db.get_user_by_id(uid).unwrap().unwrap();
    assert_ne!(updated.cookie_string, old_cookie);

    // Token is single-use: reusing returns 400
    let res_reuse = app
        .oneshot(
            Request::builder()
                .uri(format!("/verify_reset_page?token={}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_reuse.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_p4_m2_admin_reauth_and_open_redirect_protection() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    db.set_config_entry("admin_reauth_enabled", 0, 0, 90, CONFIG_TYPE_STRING, "1")
        .unwrap();
    let app = build_router(db.clone());

    let admin_id = db
        .create_user(
            "reauth_admin",
            "Admin",
            "ra@example.com",
            "AdminSecret99!",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let admin_cookie = format!(
        "MANTIS_STRING_COOKIE={}",
        db.get_user_by_id(admin_id).unwrap().unwrap().cookie_string
    );

    // Accessing /manage_overview_page redirects to /login_reauth_page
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
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert!(res
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("/login_reauth_page?return="));

    // Open redirect attempt in return_to falls back to /manage_overview_page
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/login_reauth")
                .header("cookie", &admin_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "return_to=https://evil.example.com&password=AdminSecret99!",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        res.headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
        "/manage_overview_page"
    );

    // Now /manage_overview_page succeeds (within 300s)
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
async fn test_p4_m2_impersonation_prune_user_proj_and_copy() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let app = build_router(db.clone());

    let admin_id = db
        .create_user(
            "imp_admin",
            "Admin",
            "ia@example.com",
            "pass1234",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let dev_id = db
        .create_user(
            "imp_dev",
            "Dev",
            "id@example.com",
            "pass1234",
            ACCESS_DEVELOPER,
            true,
            false,
        )
        .unwrap();
    let unused_id = db
        .create_user(
            "unused_u",
            "Unused",
            "unused@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();

    let admin_raw_cookie = db.get_user_by_id(admin_id).unwrap().unwrap().cookie_string;
    let dev_raw_cookie = db.get_user_by_id(dev_id).unwrap().unwrap().cookie_string;

    // Impersonate dev (extract server-side impersonation token from Set-Cookie)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/manage_user_impersonate/{}", dev_id))
                .header(
                    "cookie",
                    format!("MANTIS_STRING_COOKIE={}", admin_raw_cookie),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let imp_token = res
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|s| {
            s.strip_prefix("MANTIS_IMPERSONATOR_COOKIE=")
                .and_then(|rest| rest.split(';').next())
                .map(|t| t.to_string())
        })
        .expect("MANTIS_IMPERSONATOR_COOKIE must be set");
    assert_ne!(imp_token, admin_raw_cookie);
    let leaked_target_cookie = res
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|s| s.contains(&dev_raw_cookie));
    assert!(
        !leaked_target_cookie,
        "target's real session cookie must never be handed out"
    );

    // With admin session cookie + impersonation token, /my_view_page swaps to dev and shows banner
    let imp_cookies = format!(
        "MANTIS_STRING_COOKIE={}; MANTIS_IMPERSONATOR_COOKIE={}",
        admin_raw_cookie, imp_token
    );
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/my_view_page")
                .header("cookie", &imp_cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let html = response_text(res).await;
    assert!(html.contains("Impersonating imp_dev"));
    assert!(html.contains("Stop Impersonating"));

    // Prune unused accounts (days=0) deletes unused_u
    let pruned = db.prune_unused_users(0).unwrap();
    assert!(pruned >= 1);
    assert!(db.get_user_by_id(unused_id).unwrap().is_none());

    // Cross-project copy categories & versions
    let p1 = db.create_project("CopySrc", 10, 10, "Src", true).unwrap();
    let p2 = db.create_project("CopyDst", 10, 10, "Dst", true).unwrap();
    db.add_category(p1, "Backend", admin_id).unwrap();
    db.add_version(p1, "v1.0", "First", true, false).unwrap();

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/manage_proj_copy_categories/{}", p2))
                .header(
                    "cookie",
                    format!("MANTIS_STRING_COOKIE={}", admin_raw_cookie),
                )
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "direction=from&other_project_id={}",
                    p1
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let dst_cats = db.list_direct_categories(p2).unwrap();
    assert!(dst_cats.iter().any(|c| c.name == "Backend"));
}

#[tokio::test]
async fn test_phase4_m2_review_fixes_auth_copy_prefs() {
    let db = Db::open_in_memory().unwrap();
    let app = build_router(db.clone());

    let admin_id = db
        .create_user(
            "m2_admin",
            "Admin",
            "m2_admin@example.com",
            "AdminPass123!",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let admin_cookie = db.get_user_by_id(admin_id).unwrap().unwrap().cookie_string;

    let mgr_id = db
        .create_user(
            "m2_mgr",
            "Manager",
            "m2_mgr@example.com",
            "MgrPass123!",
            70,
            true,
            false,
        )
        .unwrap();
    let mgr_cookie = db.get_user_by_id(mgr_id).unwrap().unwrap().cookie_string;

    // 1. Signup verification cannot reactivate an administratively disabled account
    db.set_config("require_email_verification", 0, 0, "true")
        .unwrap();
    let pending_id = db
        .create_user(
            "pending_u",
            "Pending",
            "pending_u@example.com",
            "Pass1234!",
            ACCESS_REPORTER,
            false,
            false,
        )
        .unwrap();
    let verify_tok = db
        .create_user_token(pending_id, "email_verify", "pending_u@example.com", 86400)
        .unwrap();
    // Admin explicitly disables pending user -> invalidates pending email_verify tokens
    db.set_user_enabled(pending_id, false).unwrap();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/verify_email?token={}", verify_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(db.get_user_by_id(pending_id).unwrap().unwrap().enabled, 0);

    // 2. Email change verification fails cleanly on duplicate email without consuming token
    let change_tok = db
        .create_user_token(mgr_id, "email_change", "m2_admin@example.com", 86400)
        .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/verify_email?token={}", change_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        db.get_user_by_id(mgr_id).unwrap().unwrap().email,
        "m2_mgr@example.com"
    );

    // 3. Cross-project copy users enforces acting user's global access ceiling
    let p_src = db
        .create_project("CopyUserSrc", 10, 10, "Src", true)
        .unwrap();
    let p_dst = db
        .create_project("CopyUserDst", 10, 10, "Dst", true)
        .unwrap();
    db.set_project_user(p_src, admin_id, ACCESS_ADMINISTRATOR)
        .unwrap();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/manage_proj_copy_users/{}", p_dst))
                .header("cookie", format!("MANTIS_STRING_COOKIE={}", mgr_cookie))
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "direction=from&other_project_id={}",
                    p_src
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 4. Editing inherited project preferences preserves project_id scope
    let global_pref = rust_mantis_bt::models::UserPref {
        user_id: mgr_id,
        project_id: 0,
        refresh_delay: 15,
        ..Default::default()
    };
    db.upsert_user_pref(&global_pref).unwrap();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/account_prefs_page?project_id={}", p_dst))
                .header("cookie", format!("MANTIS_STRING_COOKIE={}", mgr_cookie))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = response_text(res).await;
    assert!(body.contains(&format!(
        r#"<input type="hidden" name="project_id" value="{}">"#,
        p_dst
    )));

    // 5. Impersonation cross-admin binding & logout invalidation
    let admin2_id = db
        .create_user(
            "m2_admin2",
            "Admin2",
            "m2_admin2@example.com",
            "AdminPass123!",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let admin2_cookie = db.get_user_by_id(admin2_id).unwrap().unwrap().cookie_string;
    let imp_tok = db
        .create_user_token(admin_id, "impersonation", &mgr_id.to_string(), 3600)
        .unwrap();
    // Second admin cannot replay first admin's impersonation token (MANTIS_IMPERSONATOR_COOKIE)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/my_view_page")
                .header(
                    "cookie",
                    format!(
                        "MANTIS_STRING_COOKIE={}; MANTIS_IMPERSONATOR_COOKIE={}",
                        admin2_cookie, imp_tok
                    ),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = response_text(res).await;
    assert!(!body.contains("Stop Impersonating"));
    assert!(body.contains("m2_admin2"));

    // Original admin logging out invalidates impersonation session
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/logout")
                .header(
                    "cookie",
                    format!(
                        "MANTIS_STRING_COOKIE={}; MANTIS_IMPERSONATOR_COOKIE={}",
                        admin_cookie, imp_tok
                    ),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    // Replaying imp_tok with rotated cookie fails
    let rotated_admin_cookie = db.get_user_by_id(admin_id).unwrap().unwrap().cookie_string;
    assert_ne!(rotated_admin_cookie, admin_cookie);
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/my_view_page")
                .header(
                    "cookie",
                    format!(
                        "MANTIS_STRING_COOKIE={}; MANTIS_IMPERSONATOR_COOKIE={}",
                        rotated_admin_cookie, imp_tok
                    ),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = response_text(res).await;
    assert!(!body.contains("Stop Impersonating"));
    assert!(body.contains("m2_admin"));

    // 6. Admin reauth fresh -> expired (> 300s) & stale POST rejection
    db.set_config("admin_reauth_enabled", 0, 0, "true").unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/login_reauth")
                .header(
                    "cookie",
                    format!("MANTIS_STRING_COOKIE={}", rotated_admin_cookie),
                )
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "password=AdminPass123%21&return_to=/manage_overview_page",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/manage_overview_page")
                .header(
                    "cookie",
                    format!("MANTIS_STRING_COOKIE={}", rotated_admin_cookie),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Expire last_reauth_at past 300s window
    let stale_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - 400;
    {
        let conn = db.conn();
        conn.execute(
            "UPDATE mantis_user_table SET last_reauth_at = ?1 WHERE id = ?2",
            rusqlite::params![stale_ts, admin_id],
        )
        .unwrap();
    }
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/manage_overview_page")
                .header(
                    "cookie",
                    format!("MANTIS_STRING_COOKIE={}", rotated_admin_cookie),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/manage_user_prune")
                .header(
                    "cookie",
                    format!("MANTIS_STRING_COOKIE={}", rotated_admin_cookie),
                )
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("min_age_days=30"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 7. Successful signup email verification & replay rejection
    let ok_pending = db
        .create_user(
            "ok_pending",
            "OkPending",
            "ok_pending@example.com",
            "Pass1234!",
            ACCESS_REPORTER,
            false,
            false,
        )
        .unwrap();
    let ok_tok = db
        .create_user_token(ok_pending, "email_verify", "ok_pending@example.com", 3600)
        .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/verify_email?token={}", ok_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(db.get_user_by_id(ok_pending).unwrap().unwrap().enabled, 1);
    // Replay fails
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/verify_email?token={}", ok_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}
