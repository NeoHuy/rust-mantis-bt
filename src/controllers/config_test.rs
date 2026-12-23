use super::*;
use crate::models::{ACCESS_ADMINISTRATOR, ACCESS_MANAGER, ACCESS_REPORTER};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

fn setup_test_db() -> (Db, String, String, String, i64) {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();

    let admin_id = db
        .create_user(
            "cfg_admin",
            "Admin",
            "admin@example.com",
            "pass1234",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let mgr_id = db
        .create_user(
            "cfg_mgr",
            "Mgr",
            "mgr@example.com",
            "pass1234",
            ACCESS_MANAGER,
            true,
            false,
        )
        .unwrap();
    let rep_id = db
        .create_user(
            "cfg_rep",
            "Rep",
            "rep@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();

    let pid = db
        .create_project("CfgProj", 10, 10, "Config project", true)
        .unwrap();

    let admin_cookie = db.get_user_by_id(admin_id).unwrap().unwrap().cookie_string;
    let mgr_cookie = db.get_user_by_id(mgr_id).unwrap().unwrap().cookie_string;
    let rep_cookie = db.get_user_by_id(rep_id).unwrap().unwrap().cookie_string;

    (db, admin_cookie, mgr_cookie, rep_cookie, pid)
}

#[tokio::test]
async fn test_config_routes_rbac_and_persistence() {
    let (db, admin_cookie, mgr_cookie, rep_cookie, pid) = setup_test_db();
    let app = crate::controllers::build_router(db.clone());

    // Reporter is forbidden on all config routes
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/adm_permissions_report")
                .header("cookie", format!("MANTIS_STRING_COOKIE={}", rep_cookie))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Manager is forbidden on global (project_id=0) config report, allowed on project-scoped thresholds
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/adm_config_report")
                .header("cookie", format!("MANTIS_STRING_COOKIE={}", mgr_cookie))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/manage_config_work_threshold?project_id={}", pid))
                .header("cookie", format!("MANTIS_STRING_COOKIE={}", mgr_cookie))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Admin can set raw config via /adm_config_set
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/adm_config_set")
                .header("cookie", format!("MANTIS_STRING_COOKIE={}", admin_cookie))
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "config_id=custom_opt&project_id=0&user_id=0&config_type=1&value=42",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let cfg = db
        .get_effective_config("custom_opt", pid, 1)
        .unwrap()
        .unwrap();
    assert_eq!(cfg.value, "42");
}
