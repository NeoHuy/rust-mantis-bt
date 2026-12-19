use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use rust_mantis_bt::{build_router, db::Db, models::UserPref, views::format_timestamp};
use tower::ServiceExt;

#[tokio::test]
async fn language_and_timezone_are_request_scoped() {
    let db = Db::open_in_memory().unwrap();
    let app = build_router(db.clone());
    let login = app
        .clone()
        .oneshot(
            Request::post("/login")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("username=administrator&password=root"))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    db.create_api_token(1, "Login <script>").unwrap();
    let ts = db.list_api_tokens(1).unwrap()[0].date_created;
    for (lang, zone, offset, label) in [
        ("vi-VN", "Asia/Ho_Chi_Minh", 25200, "Đăng xuất"),
        ("en-US", "UTC", 0, "Logout"),
    ] {
        db.upsert_user_pref(&UserPref {
            user_id: 1,
            timezone: zone.into(),
            ..Default::default()
        })
        .unwrap();
        let res = app
            .clone()
            .oneshot(
                Request::get("/api_tokens_page")
                    .header("cookie", cookie)
                    .header("accept-language", lang)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let html = String::from_utf8(
            to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(html.contains(label));
        assert!(html.contains(&format_timestamp(ts + offset)));
        assert!(html.contains("Login &lt;script&gt;"));
    }
}

#[tokio::test]
async fn login_translates_labels_without_changing_fields() {
    let app = build_router(Db::open_in_memory().unwrap());
    let response = app
        .oneshot(
            Request::get("/login")
                .header("accept-language", "vi-VN")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let html = String::from_utf8(
        to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("Đăng nhập"));
    assert!(html.contains("name=\"password\""));
    assert!(html.contains("lang=\"vi\""));
}

#[tokio::test]
async fn localized_dashboard_issues_and_standalone_documents() {
    let db = Db::open_in_memory().unwrap();
    let pid = db.create_project("Overview", 10, 10, "", true).unwrap();
    let id = db
        .create_bug(
            pid,
            1,
            1,
            "Filters",
            "Description",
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
    let app = build_router(db);
    let login = app
        .clone()
        .oneshot(
            Request::post("/login")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("username=administrator&password=root"))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    for (url, en, vi) in [
        ("/lost_pwd_page", "Lost Password", "Quên mật khẩu"),
        (
            "/my_view_page",
            "Assigned to Me (Unresolved)",
            "Giao cho tôi (chưa xử lý)",
        ),
        ("/view_all_bug_page", "Viewing Issues", "Danh sách vấn đề"),
        (
            &format!("/view_bug_page/{id}"),
            "View Issue Details",
            "Chi tiết vấn đề",
        ),
        (
            &format!("/update_bug_page/{id}"),
            "Update Issue #",
            "Cập nhật vấn đề #",
        ),
        ("/summary_page", "Status Distribution", "Phân bố trạng thái"),
        ("/print_all_bug_page", "Print Reports", "In báo cáo"),
    ] {
        for (lang, label) in [("vi", vi), ("en", en)] {
            let mut req = Request::get(url).header("accept-language", lang);
            if url != "/lost_pwd_page" {
                req = req.header("cookie", cookie);
            }
            let res = app
                .clone()
                .oneshot(req.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK, "{url}");
            let html = String::from_utf8(
                to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap()
                    .to_vec(),
            )
            .unwrap();
            assert!(
                html.contains(&format!("lang=\"{lang}\"")) && html.contains(label),
                "{url} {lang} {label}"
            );
            if url.starts_with("/update_bug_page/") {
                assert!(html.contains("value=\"Filters\""));
            }
        }
    }
}
