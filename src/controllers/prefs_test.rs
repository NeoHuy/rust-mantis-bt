use super::*;
use crate::models::{ACCESS_MANAGER, ACCESS_REPORTER};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn test_prefs_and_profiles_routes() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let app = crate::controllers::build_router(db.clone());

    let rep_id = db
        .create_user(
            "pref_rep",
            "Rep",
            "rep@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let mgr_id = db
        .create_user(
            "pref_mgr",
            "Mgr",
            "mgr@example.com",
            "pass1234",
            ACCESS_MANAGER,
            true,
            false,
        )
        .unwrap();
    let rep_cookie = format!(
        "MANTIS_STRING_COOKIE={}",
        db.get_user_by_id(rep_id).unwrap().unwrap().cookie_string
    );
    let mgr_cookie = format!(
        "MANTIS_STRING_COOKIE={}",
        db.get_user_by_id(mgr_id).unwrap().unwrap().cookie_string
    );

    // Update prefs
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/account_prefs_update")
                .header("cookie", &rep_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(
                    "project_id=0&default_project=0&refresh_delay=30&redirect_delay=2&bugnote_order=DESC&timezone=Asia/Tokyo&email_on_new=1",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let pref = db.get_effective_user_pref(rep_id, 0);
    assert_eq!(pref.bugnote_order, "DESC");
    assert_eq!(pref.refresh_delay, 30);
    assert_eq!(pref.timezone, "Asia/Tokyo");

    // Reporter cannot access global profiles
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/manage_prof_menu_page")
                .header("cookie", &rep_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Manager can add global profile
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/manage_prof_add")
                .header("cookie", &mgr_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("platform=x86_64&os=Linux&os_build=Ubuntu+24.04"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(db.list_user_profiles(0).unwrap().len(), 1);
}
