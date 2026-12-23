use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use rust_mantis_bt::controllers::build_router;
use rust_mantis_bt::db::Db;
use rust_mantis_bt::models::{
    ACCESS_ADMINISTRATOR, ACCESS_DEVELOPER, ACCESS_MANAGER, ACCESS_REPORTER,
};
use tower::ServiceExt;

async fn response_text(res: axum::response::Response) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

fn setup_users(db: &Db) -> (String, String, String, String) {
    let admin_id = db
        .create_user(
            "signup_admin",
            "Signup Admin",
            "signup_admin@example.com",
            "adminpass123",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let mgr_id = db
        .create_user(
            "signup_mgr",
            "Signup Manager",
            "signup_mgr@example.com",
            "mgrpass123",
            ACCESS_MANAGER,
            true,
            false,
        )
        .unwrap();
    let dev_id = db
        .create_user(
            "signup_dev",
            "Signup Dev",
            "signup_dev@example.com",
            "devpass123",
            ACCESS_DEVELOPER,
            true,
            false,
        )
        .unwrap();
    let rep_id = db
        .create_user(
            "signup_rep",
            "Signup Reporter",
            "signup_rep@example.com",
            "reppass123",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();

    let cookie = |id: i64| {
        format!(
            "MANTIS_STRING_COOKIE={}",
            db.get_user_by_id(id).unwrap().unwrap().cookie_string
        )
    };
    (
        cookie(admin_id),
        cookie(mgr_id),
        cookie(dev_id),
        cookie(rep_id),
    )
}

#[tokio::test]
async fn test_admin_signup_toggle_end_to_end_flows() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let (admin_cookie, mgr_cookie, dev_cookie, rep_cookie) = setup_users(&db);
    let app = build_router(db.clone());

    // 1. Default state when `allow_signup` is missing: enabled (true)
    assert!(db.get_config("allow_signup", 0, 0).unwrap().is_none());
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/adm_config_report")
                .header("cookie", &admin_cookie)
                .header("accept-language", "vi-VN,vi;q=0.9")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let admin_html_vi = response_text(res).await;
    assert!(admin_html_vi.contains("Cho phép tự đăng ký tài khoản"));
    assert!(admin_html_vi.contains(r#"action="/adm_config_signup_toggle""#));
    assert!(
        admin_html_vi.contains(r#"id="allow_signup_toggle" name="allow_signup" value="1" checked"#)
    );
    // Viewing the page must not seed or mutate the missing config key
    assert!(db.get_config("allow_signup", 0, 0).unwrap().is_none());

    // /login shows signup link when enabled
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let login_html = response_text(res).await;
    assert!(login_html.contains("/signup_page"));
    assert!(login_html.contains("/lost_pwd_page"));

    // 2. Non-admin users (< 90) cannot view or toggle (and DB stays unchanged)
    for (role, cookie) in [
        ("manager", &mgr_cookie),
        ("developer", &dev_cookie),
        ("reporter", &rep_cookie),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/adm_config_report")
                    .header("cookie", cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "GET /adm_config_report must reject {}",
            role
        );

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/adm_config_signup_toggle")
                    .header("cookie", cookie)
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(""))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "POST /adm_config_signup_toggle must reject {}",
            role
        );
        assert!(db.is_signup_allowed());
        assert!(db.get_config("allow_signup", 0, 0).unwrap().is_none());
    }

    // Unauthenticated POST is redirected to /login and DB stays unchanged
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/adm_config_signup_toggle")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert!(db.is_signup_allowed());

    // 3. Admin toggles signup OFF (takes effect immediately without restart)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/adm_config_signup_toggle")
                .header("cookie", &admin_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert!(!db.is_signup_allowed());

    // Admin page reflects OFF state
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/adm_config_report")
                .header("cookie", &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let off_html = response_text(res).await;
    assert!(!off_html.contains(r#"id="allow_signup_toggle" name="allow_signup" value="1" checked"#));
    assert!(off_html.contains(r#"<span class="badge badge-danger">Disabled</span>"#));

    // /login does NOT render /signup_page, but keeps /lost_pwd_page
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let login_off_html = response_text(res).await;
    assert!(!login_off_html.contains("/signup_page"));
    assert!(login_off_html.contains("/lost_pwd_page"));

    // GET /signup_page is rejected (403)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/signup_page")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // POST /signup is rejected (403) and does NOT create a user
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/signup")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "username=blocked_user&realname=Blocked&email=blocked@example.com&password=secret123&password_confirm=secret123",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(db.get_user_by_username("blocked_user").unwrap().is_none());

    // 4. Admin can STILL create a user account manually while signup is disabled
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/manage_user_create")
                .header("cookie", &admin_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "username=manual_user&realname=Manual+User&email=manual@example.com&password=manualpass123&access_level=25&enabled=1",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let manual_user = db
        .get_user_by_username("manual_user")
        .unwrap()
        .expect("admin should be able to create user manually when signup is disabled");
    assert_eq!(manual_user.email, "manual@example.com");

    // 5. Login flow remains unchanged while signup is disabled
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/login")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("username=manual_user&password=manualpass123"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers().get("location").unwrap(), "/my_view_page");

    // 6. Password reset flow remains unchanged while signup is disabled
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/lost_pwd_page")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/lost_pwd")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("identifier=manual_user"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let reset_token = db
        .create_user_token(manual_user.id, "password_reset", "", 3600)
        .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/verify_reset_page?token={}", reset_token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/verify_reset")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "token={}&password=newpass456&password_confirm=newpass456",
                    reset_token
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(db
        .authenticate("manual_user", "newpass456")
        .unwrap()
        .is_some());

    // 7. Admin toggles signup back ON (takes effect immediately)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/adm_config_signup_toggle")
                .header("cookie", &admin_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("allow_signup=1"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert!(db.is_signup_allowed());

    // /login renders /signup_page again
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let login_on_html = response_text(res).await;
    assert!(login_on_html.contains("/signup_page"));

    // GET /signup_page works again
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/signup_page")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // POST /signup creates user again
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/signup")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "username=reenabled_user&realname=Reenabled&email=reenabled@example.com&password=secret123&password_confirm=secret123",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(db.get_user_by_username("reenabled_user").unwrap().is_some());
}

#[tokio::test]
async fn test_existing_allow_signup_false_config_is_preserved() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    // Simulate an existing DB that already configured allow_signup = "false"
    db.set_config("allow_signup", 0, 0, "false").unwrap();
    let (admin_cookie, _mgr_cookie, _dev_cookie, _rep_cookie) = setup_users(&db);
    let app = build_router(db.clone());

    assert!(!db.is_signup_allowed());

    // Admin view shows disabled state accurately without overwriting the value
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/adm_config_report")
                .header("cookie", &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let html = response_text(res).await;
    assert!(!html.contains(r#"id="allow_signup_toggle" name="allow_signup" value="1" checked"#));
    assert!(html.contains(r#"<span class="badge badge-danger">Disabled</span>"#));
    assert_eq!(
        db.get_config("allow_signup", 0, 0).unwrap().as_deref(),
        Some("false")
    );

    // /login hides signup link and /signup_page + /signup reject
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(!response_text(res).await.contains("/signup_page"));

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/signup_page")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/signup")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "username=blocked_false&realname=Blocked&email=blocked_false@example.com&password=secret123&password_confirm=secret123",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(db.get_user_by_username("blocked_false").unwrap().is_none());
}
