use super::*;
use crate::models::{ACCESS_DEVELOPER, ACCESS_VIEWER};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn test_proj_doc_rbac_and_download() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let app = crate::controllers::build_router(db.clone());

    let dev_id = db
        .create_user(
            "doc_dev",
            "Dev",
            "dev@example.com",
            "pass1234",
            ACCESS_DEVELOPER,
            true,
            false,
        )
        .unwrap();
    let viewer_id = db
        .create_user(
            "doc_view",
            "View",
            "view@example.com",
            "pass1234",
            ACCESS_VIEWER,
            true,
            false,
        )
        .unwrap();
    let pid = db.create_project("DocProj", 10, 10, "Docs", true).unwrap();
    let doc_id = db
        .create_project_file(
            pid,
            dev_id,
            "Architecture",
            "Overview",
            "arch.txt",
            "text/plain",
            b"hello docs",
        )
        .unwrap();

    let viewer_cookie = format!(
        "MANTIS_STRING_COOKIE={}; MANTIS_PROJECT_COOKIE={}",
        db.get_user_by_id(viewer_id).unwrap().unwrap().cookie_string,
        pid
    );

    // Viewer can view & download, cannot delete
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/proj_doc_download/{}", doc_id))
                .header("cookie", &viewer_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()
            .get(header::CONTENT_DISPOSITION)
            .unwrap()
            .to_str()
            .unwrap(),
        r#"attachment; filename="arch.txt""#
    );

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/proj_doc_delete/{}", doc_id))
                .header("cookie", &viewer_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}
