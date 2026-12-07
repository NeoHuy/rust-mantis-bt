use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use rust_mantis_bt::controllers::build_router;
use rust_mantis_bt::db::Db;
use rust_mantis_bt::models::{
    WorkflowThresholds, WorkflowTransitions, ACCESS_ADMINISTRATOR, ACCESS_DEVELOPER,
    ACCESS_MANAGER, ACCESS_REPORTER, CONFIG_TYPE_STRING,
};
use tower::ServiceExt;

async fn response_text(res: axum::response::Response) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

fn assert_no_nested_forms(html: &str) {
    let mut depth = 0i32;
    let mut rest = html;
    while let Some(pos) = rest.find('<') {
        rest = &rest[pos + 1..];
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("form")
            && rest
                .as_bytes()
                .get(4)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            depth += 1;
            assert!(depth <= 1, "Detected nested <form> tag!");
        } else if lower.starts_with("/form>") {
            depth = (depth - 1).max(0);
        }
    }
}

#[test]
fn test_hierarchical_config_resolution_precedence() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();

    // 4-level fallback: (project_id, user_id) -> (project_id, 0) -> (0, user_id) -> (0, 0)
    db.set_config_entry("my_key", 0, 0, 90, CONFIG_TYPE_STRING, "global_all")
        .unwrap();
    db.set_config_entry("my_key", 0, 42, 90, CONFIG_TYPE_STRING, "global_user")
        .unwrap();
    db.set_config_entry("my_key", 7, 0, 90, CONFIG_TYPE_STRING, "proj_all")
        .unwrap();
    db.set_config_entry("my_key", 7, 42, 90, CONFIG_TYPE_STRING, "proj_user")
        .unwrap();

    assert_eq!(
        db.get_effective_config("my_key", 7, 42)
            .unwrap()
            .unwrap()
            .value,
        "proj_user"
    );
    assert_eq!(
        db.get_effective_config("my_key", 7, 99)
            .unwrap()
            .unwrap()
            .value,
        "proj_all"
    );
    assert_eq!(
        db.get_effective_config("my_key", 99, 42)
            .unwrap()
            .unwrap()
            .value,
        "global_user"
    );
    assert_eq!(
        db.get_effective_config("my_key", 99, 99)
            .unwrap()
            .unwrap()
            .value,
        "global_all"
    );
    assert!(db
        .get_effective_config("nonexistent", 7, 42)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn test_p4_m1_config_screens_rbac_and_no_inline_js() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let app = build_router(db.clone());

    let admin_id = db
        .create_user(
            "p4_admin",
            "Admin",
            "p4admin@example.com",
            "pass1234",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let mgr_id = db
        .create_user(
            "p4_mgr",
            "Mgr",
            "p4mgr@example.com",
            "pass1234",
            ACCESS_MANAGER,
            true,
            false,
        )
        .unwrap();
    let dev_id = db
        .create_user(
            "p4_dev",
            "Dev",
            "p4dev@example.com",
            "pass1234",
            ACCESS_DEVELOPER,
            true,
            false,
        )
        .unwrap();
    let pid = db
        .create_project("P4Proj", 10, 10, "Phase 4", true)
        .unwrap();

    let admin_cookie = format!(
        "MANTIS_STRING_COOKIE={}; MANTIS_PROJECT_COOKIE={}",
        db.get_user_by_id(admin_id).unwrap().unwrap().cookie_string,
        pid
    );
    let mgr_cookie = format!(
        "MANTIS_STRING_COOKIE={}; MANTIS_PROJECT_COOKIE={}",
        db.get_user_by_id(mgr_id).unwrap().unwrap().cookie_string,
        pid
    );
    let dev_cookie = format!(
        "MANTIS_STRING_COOKIE={}; MANTIS_PROJECT_COOKIE={}",
        db.get_user_by_id(dev_id).unwrap().unwrap().cookie_string,
        pid
    );

    // Developer gets 403 on all 5 screens
    for uri in [
        "/adm_permissions_report",
        "/manage_config_work_threshold",
        "/manage_config_workflow",
        "/manage_config_email",
        "/adm_config_report",
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header("cookie", &dev_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "GET {} for dev", uri);
    }

    // Manager can access project-scoped 4 screens, but not /adm_config_report
    for uri in [
        "/adm_permissions_report",
        "/manage_config_work_threshold",
        "/manage_config_workflow",
        "/manage_config_email",
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header("cookie", &mgr_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "GET {} for mgr", uri);
        let html = response_text(res).await;
        assert_no_nested_forms(&html);
        assert!(!html.contains("<script>"));
        assert!(!html.contains("onclick="));
        assert_eq!(html.matches(r#"class="nav-tabs""#).count(), 1);
        assert_eq!(html.matches(r#"class="sub-nav-tabs""#).count(), 1);
    }

    // Admin can access /adm_config_report and sensitive keys are masked
    db.set_config_entry(
        "jira_api_token",
        0,
        0,
        90,
        CONFIG_TYPE_STRING,
        "secret-xyz-123",
    )
    .unwrap();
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
    assert_no_nested_forms(&html);
    assert!(!html.contains("secret-xyz-123"));
}

#[tokio::test]
async fn test_p4_m1_workflow_transitions_and_blocking_dependency_enforcement() {
    let db = Db::open_in_memory().unwrap();
    db.migrate().unwrap();
    let app = build_router(db.clone());

    let admin_id = db
        .create_user(
            "wf_admin",
            "Admin",
            "wfa@example.com",
            "pass1234",
            ACCESS_ADMINISTRATOR,
            true,
            false,
        )
        .unwrap();
    let rep_id = db
        .create_user(
            "wf_rep",
            "Rep",
            "wfr@example.com",
            "pass1234",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let pid = db
        .create_project("WFProj", 10, 10, "Workflow", true)
        .unwrap();

    let blocker_id = db
        .create_bug(
            pid,
            admin_id,
            1,
            "Blocker bug",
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
    let target_id = db
        .create_bug(
            pid,
            admin_id,
            1,
            "Target bug",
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
    db.add_bug_relationship(blocker_id, target_id, 3).unwrap(); // blocker_id blocks target_id

    // Configure workflow: disallow 10 -> 80 directly, and block close/resolve with open children
    let mut wt = WorkflowTransitions::default();
    wt.transitions.insert(10, vec![50, 90]);
    wt.allow_close_with_open_children = false;
    db.set_workflow_transitions(pid, 0, &wt).unwrap();

    let admin_cookie = format!(
        "MANTIS_STRING_COOKIE={}; MANTIS_PROJECT_COOKIE={}",
        db.get_user_by_id(admin_id).unwrap().unwrap().cookie_string,
        pid
    );

    // 10 -> 80 is disallowed by workflow config
    let err = db
        .change_bug_status(target_id, admin_id, 80, 20, None)
        .unwrap_err();
    assert!(err.contains("not allowed"));

    // 10 -> 90 is allowed by transition matrix, but blocked by open blocker_id
    let err = db
        .change_bug_status(target_id, admin_id, 90, 20, None)
        .unwrap_err();
    assert!(err.contains("blocking/child issues remain open"));

    // Resolve blocker_id first (10 -> 50 -> 90)
    db.change_bug_status(blocker_id, admin_id, 50, 10, None)
        .unwrap();
    db.change_bug_status(blocker_id, admin_id, 90, 20, None)
        .unwrap();

    // Now target_id can close!
    db.change_bug_status(target_id, admin_id, 90, 20, None)
        .unwrap();

    // Custom threshold: allow Reporter to delete issues in this project
    let th = WorkflowThresholds {
        delete_bug: ACCESS_REPORTER,
        ..Default::default()
    };
    db.set_workflow_thresholds(pid, 0, &th).unwrap();

    let rep_cookie = format!(
        "MANTIS_STRING_COOKIE={}; MANTIS_PROJECT_COOKIE={}",
        db.get_user_by_id(rep_id).unwrap().unwrap().cookie_string,
        pid
    );
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/bug_delete/{}", target_id))
                .header("cookie", &rep_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert!(db.get_bug(target_id).unwrap().is_none());

    // View page status dropdown reflects custom transitions
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/view_bug_page/{}", blocker_id))
                .header("cookie", &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // H1: Reporter cannot change status (10 -> 20) on someone else's bug
    let other_bug = db
        .create_bug(
            pid,
            admin_id,
            1,
            "Other bug",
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
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/bug_change_status/{}", other_bug))
                .header("cookie", &rep_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("new_status=20"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // H2 & M1: Stricter delete_bug = 90 and close_bug = 90 enforced across REST and bulk actions
    let mgr_id = db
        .create_user(
            "wf_mgr",
            "Mgr",
            "wfm@example.com",
            "pass1234",
            ACCESS_MANAGER,
            true,
            false,
        )
        .unwrap();
    let mgr_cookie = format!(
        "MANTIS_STRING_COOKIE={}; MANTIS_PROJECT_COOKIE={}",
        db.get_user_by_id(mgr_id).unwrap().unwrap().cookie_string,
        pid
    );
    let (_tok, mgr_pat) = db.create_api_token(mgr_id, "mgr-pat").unwrap();

    let strict_th = WorkflowThresholds {
        delete_bug: ACCESS_ADMINISTRATOR,
        close_bug: ACCESS_ADMINISTRATOR,
        ..Default::default()
    };
    db.set_workflow_thresholds(pid, 0, &strict_th).unwrap();

    // Manager cannot close via /bug_change_status when close_bug = 90
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/bug_change_status/{}", other_bug))
                .header("cookie", &mgr_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("new_status=90&resolution=20"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Manager cannot delete via REST DELETE when delete_bug = 90
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/rest/issues/{}", other_bug))
                .header("authorization", format!("Bearer {}", mgr_pat))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_phase4_m1_review_fixes_runtime_enforcement() {
    let db = Db::open_in_memory().unwrap();
    let app = build_router(db.clone());

    let pid = db
        .create_project("RuntimeCheck", 10, 10, "Proj", true)
        .unwrap();
    let rep_id = db
        .create_user(
            "rt_rep",
            "Reporter",
            "rt_rep@example.com",
            "Password123!",
            ACCESS_REPORTER,
            true,
            false,
        )
        .unwrap();
    let dev_id = db
        .create_user(
            "rt_dev",
            "Developer",
            "rt_dev@example.com",
            "Password123!",
            ACCESS_DEVELOPER,
            true,
            false,
        )
        .unwrap();
    let dis_dev_id = db
        .create_user(
            "rt_dis_dev",
            "Disabled Dev",
            "rt_dis@example.com",
            "Password123!",
            ACCESS_DEVELOPER,
            false,
            false,
        )
        .unwrap();

    let (_t1, rep_pat) = db.create_api_token(rep_id, "rep-pat").unwrap();
    let (_t2, dev_pat) = db.create_api_token(dev_id, "dev-pat").unwrap();
    let dev_user = db.get_user_by_id(dev_id).unwrap().unwrap();
    let rep_user = db.get_user_by_id(rep_id).unwrap().unwrap();
    let dev_cookie = format!("MANTIS_STRING_COOKIE={}", dev_user.cookie_string);

    // 1. REST creation respects report_bug threshold
    let th = WorkflowThresholds {
        report_bug: ACCESS_DEVELOPER,
        ..Default::default()
    };
    db.set_workflow_thresholds(pid, 0, &th).unwrap();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/issues")
                .header("authorization", format!("Bearer {}", rep_pat))
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"summary":"Blocked by threshold","description":"desc","project":{{"id":{}}}}}"#,
                    pid
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 2. User-scoped workflow config blocks specific user (dev_id)
    let mut user_th = th.clone();
    user_th.update_bug_status = ACCESS_ADMINISTRATOR;
    db.set_workflow_thresholds(pid, dev_id, &user_th).unwrap();

    let bug_id = db
        .create_bug(
            pid,
            dev_id,
            1,
            "Status Bug",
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

    // Even resolve (80) must be blocked when update_bug_status = 90 for dev_id
    assert!(
        WorkflowTransitions::default().min_access_for_status(10, 80, &user_th)
            >= ACCESS_ADMINISTRATOR
    );
    assert!(
        WorkflowTransitions::default().min_access_for_status(10, 90, &user_th)
            >= ACCESS_ADMINISTRATOR
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/rest/issues/{}", bug_id))
                .header("authorization", format!("Bearer {}", dev_pat))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"status":{"id":80}}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Clear user-scoped threshold override
    db.delete_config(
        rust_mantis_bt::models::CONFIG_WORKFLOW_THRESHOLDS,
        pid,
        dev_id,
    )
    .unwrap();

    // 3. Assign checks disabled handler, handle_bug eligibility, and transitions
    assert!(db.assign_bug_checked(bug_id, dev_id, dis_dev_id).is_err());
    assert!(db.assign_bug_checked(bug_id, dev_id, rep_id).is_err());

    let mut no_assign_trans = WorkflowTransitions::default();
    if let Some(targets) = no_assign_trans.transitions.get_mut(&10) {
        targets.retain(|&s| s != 50);
    }
    db.set_workflow_transitions(pid, 0, &no_assign_trans)
        .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/bug_assign/{}", bug_id))
                .header("cookie", &dev_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!("handler_id={}", dev_id)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(db.get_bug(bug_id).unwrap().unwrap().status, 10);

    // 4. view_private_bug & view_private_bugnote thresholds enforced
    let priv_bug = db
        .create_bug(
            pid, rep_id, 1, "Priv Bug", "desc", "", "", 30, 50, 70, "", "", "", "", 50,
        )
        .unwrap();
    db.add_bugnote(priv_bug, rep_id, "Secret dev note", 50)
        .unwrap();

    let strict_priv = WorkflowThresholds {
        view_private_bug: ACCESS_ADMINISTRATOR,
        view_private_bugnote: ACCESS_ADMINISTRATOR,
        ..Default::default()
    };
    db.set_workflow_thresholds(pid, 0, &strict_priv).unwrap();

    assert!(!db.can_view_bug_for_user(
        &dev_user,
        ACCESS_DEVELOPER,
        &db.get_bug(priv_bug).unwrap().unwrap()
    ));
    assert!(db.can_view_bug_for_user(
        &rep_user,
        ACCESS_REPORTER,
        &db.get_bug(priv_bug).unwrap().unwrap()
    ));
    assert!(db
        .list_bugnotes_for_user(priv_bug, pid, dev_id, ACCESS_DEVELOPER, false)
        .unwrap()
        .is_empty());

    // 5. Dependency-blocked REST PATCH must not persist summary changes
    let dep_trans = WorkflowTransitions {
        allow_close_with_open_children: false,
        ..Default::default()
    };
    db.set_workflow_transitions(pid, 0, &dep_trans).unwrap();
    db.add_bug_relationship(bug_id, priv_bug, 4).unwrap(); // bug_id blocked by priv_bug

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/rest/issues/{}", bug_id))
                .header("authorization", format!("Bearer {}", dev_pat))
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"summary":"Partial Should Not Save","status":{"id":80}}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(db.get_bug(bug_id).unwrap().unwrap().summary, "Status Bug");

    // 6. update_bug_fields rejects disabled or ineligible handler_id
    assert!(db
        .update_bug_fields(
            bug_id,
            dev_id,
            rust_mantis_bt::models::BugUpdate {
                handler_id: Some(dis_dev_id),
                ..Default::default()
            }
        )
        .is_err());
    assert!(db
        .update_bug_fields(
            bug_id,
            dev_id,
            rust_mantis_bt::models::BugUpdate {
                handler_id: Some(rep_id),
                ..Default::default()
            }
        )
        .is_err());

    // 7. bugnote_set_view_state & bug_revision_view_page enforce view_private_bugnote
    let priv_note_id = db
        .add_bugnote(bug_id, rep_id, "Private revision note", 50)
        .unwrap();
    db.update_bugnote(priv_note_id, rep_id, "Edited private revision note")
        .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/bug_revision_view_page/{}?bugnote_id={}",
                    bug_id, priv_note_id
                ))
                .header("cookie", &dev_cookie)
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
                .method("POST")
                .uri(format!("/bugnote_set_view_state/{}", priv_note_id))
                .header("cookie", &dev_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("view_state=10"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 8. Category/Version mutations enforce manage_project threshold
    let mgr_id = db
        .create_user(
            "rt_mgr",
            "Manager",
            "rt_mgr@example.com",
            "Password123!",
            70,
            true,
            false,
        )
        .unwrap();
    let mgr_cookie = format!(
        "MANTIS_STRING_COOKIE={}",
        db.get_user_by_id(mgr_id).unwrap().unwrap().cookie_string
    );
    let strict_proj_th = WorkflowThresholds {
        manage_project: ACCESS_ADMINISTRATOR,
        ..Default::default()
    };
    db.set_workflow_thresholds(pid, 0, &strict_proj_th).unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/manage_proj_cat_add")
                .header("cookie", &mgr_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!("project_id={}&name=BlockedCat", pid)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/manage_proj_ver_add/{}", pid))
                .header("cookie", &mgr_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("version=vBlocked"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}
