use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use rust_mantis_bt::{build_router, db::Db};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn api_request(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(tok) = token {
        builder = builder.header("authorization", format!("Bearer {}", tok));
    }
    let req_body = match body {
        Some(val) => {
            builder = builder.header("content-type", "application/json");
            Body::from(val.to_string())
        }
        None => Body::empty(),
    };
    let res = app
        .clone()
        .oneshot(builder.body(req_body).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json_val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json_val)
}

#[tokio::test]
async fn test_phase5_projects_versions_subprojects_users_handlers_e2e() {
    let db = Db::open_in_memory().unwrap();
    let (_, admin_tok) = db.create_api_token(1, "e2e-admin").unwrap();

    let viewer_id = db
        .create_user(
            "e2e_viewer",
            "Viewer",
            "v@x.com",
            "pw123456",
            10,
            true,
            false,
        )
        .unwrap();
    let (_, viewer_tok) = db.create_api_token(viewer_id, "v-tok").unwrap();

    let dev_id = db
        .create_user(
            "e2e_dev",
            "Developer",
            "d@x.com",
            "pw123456",
            55,
            true,
            false,
        )
        .unwrap();

    let mgr_id = db
        .create_user("e2e_mgr", "Manager", "m@x.com", "pw123456", 70, true, false)
        .unwrap();
    let (_, mgr_tok) = db.create_api_token(mgr_id, "m-tok").unwrap();

    let app = build_router(db.clone());

    // 1. Unauthenticated request returns 401 (even with cross-origin headers, CSRF exempt)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/projects")
                .header("sec-fetch-site", "cross-site")
                .header("origin", "https://external.example.com")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"Unauth"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // 2. Create Parent & Child projects, verify GET from controllers::api works alongside POST/PATCH/DELETE
    let (st, p1) = api_request(
        &app,
        "POST",
        "/api/rest/projects",
        Some(&mgr_tok),
        Some(json!({
            "name": "Phase5Parent",
            "status": { "id": 10 },
            "view_state": { "id": 10 },
            "description": "Parent project"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let parent_id = p1["project"]["id"].as_i64().unwrap();

    // Verify existing GET /api/rest/projects/:id from api.rs still serves the newly created project
    let (st, p1_get) = api_request(
        &app,
        "GET",
        &format!("/api/rest/projects/{}", parent_id),
        Some(&viewer_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(p1_get["projects"][0]["name"], "Phase5Parent");

    // Create a private child project
    let (st, p2) = api_request(
        &app,
        "POST",
        "/api/rest/projects",
        Some(&admin_tok),
        Some(json!({
            "name": "Phase5PrivateChild",
            "view_state": { "name": "private" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let child_id = p2["project"]["id"].as_i64().unwrap();

    // Viewer cannot see private child versions/subprojects/users/handlers
    for path in ["versions", "subprojects", "users", "handlers"] {
        let (st, _) = api_request(
            &app,
            "GET",
            &format!("/api/rest/projects/{}/{}", child_id, path),
            Some(&viewer_tok),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }

    // 3. Versions lifecycle
    let (st, ver) = api_request(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/versions", parent_id),
        Some(&mgr_tok),
        Some(json!({
            "name": "v2.0.0",
            "description": "Major release",
            "released": false,
            "obsolete": false,
            "timestamp": 1_750_000_000
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ver_id = ver["version"]["id"].as_i64().unwrap();

    let (st, ver_get) = api_request(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/versions/{}", parent_id, ver_id),
        Some(&viewer_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ver_get["version"]["name"], "v2.0.0");

    // 4. Link private child as subproject; viewer only sees public parent, NOT private child in subprojects
    let (st, _) = api_request(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/subprojects", parent_id),
        Some(&admin_tok),
        Some(json!({ "project": { "id": child_id }, "inherit_parent": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, subs_viewer) = api_request(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/subprojects", parent_id),
        Some(&viewer_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(subs_viewer["subprojects"].as_array().unwrap().len(), 0);

    let (st, subs_admin) = api_request(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/subprojects", parent_id),
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(subs_admin["subprojects"].as_array().unwrap().len(), 1);

    // 5. Project Users & Handlers
    let (st, _) = api_request(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/users", child_id),
        Some(&admin_tok),
        Some(json!({ "user_id": dev_id, "access_level": { "id": 55 } })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, _) = api_request(
        &app,
        "PUT",
        &format!("/api/rest/projects/{}/users/{}", child_id, viewer_id),
        Some(&admin_tok),
        Some(json!({ "access_level": 25 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, handlers) = api_request(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/handlers", child_id),
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let h_names: Vec<&str> = handlers["handlers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|h| h["name"].as_str())
        .collect();
    assert!(h_names.contains(&"e2e_dev"));
    assert!(!h_names.contains(&"e2e_viewer"));

    // 6. Delete child & parent projects
    let (st, _) = api_request(
        &app,
        "DELETE",
        &format!("/api/rest/projects/{}", child_id),
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _) = api_request(
        &app,
        "DELETE",
        &format!("/api/rest/projects/{}", parent_id),
        Some(&mgr_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn test_phase5_users_resets_tokens_filters_config_e2e() {
    let db = Db::open_in_memory().unwrap();
    let (_, admin_tok) = db.create_api_token(1, "e2e-admin").unwrap();
    let app = build_router(db.clone());

    // 1. Create Viewer (10) and Reporter (25) via REST
    let (st, v_res) = api_request(
        &app,
        "POST",
        "/api/rest/users",
        Some(&admin_tok),
        Some(json!({
            "name": "rest_viewer",
            "real_name": "Rest Viewer",
            "email": "rest_viewer@example.com",
            "password": "viewerPass1",
            "access_level": { "name": "viewer" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let v_id = v_res["user"]["id"].as_i64().unwrap();

    // Viewer (< 25) cannot be issued an API token
    let (st, _) = api_request(
        &app,
        "POST",
        &format!("/api/rest/users/{}/tokens", v_id),
        Some(&admin_tok),
        Some(json!({ "name": "denied" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, r_res) = api_request(
        &app,
        "POST",
        "/api/rest/users",
        Some(&admin_tok),
        Some(json!({
            "username": "rest_reporter",
            "real_name": "Rest Reporter",
            "email": "rest_reporter@example.com",
            "password": "reporterPass1",
            "access_level": 25
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let r_id = r_res["user"]["id"].as_i64().unwrap();

    // Create token for reporter via /api/rest/users/:id/tokens
    let (st, r_tok_res) = api_request(
        &app,
        "POST",
        &format!("/api/rest/users/{}/tokens", r_id),
        Some(&admin_tok),
        Some(json!({ "name": "rep-token" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let rep_tok = r_tok_res["token"].as_str().unwrap().to_string();

    // Newly created token works on GET /api/rest/users/me (in api.rs)
    let (st, me_res) = api_request(&app, "GET", "/api/rest/users/me", Some(&rep_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(me_res["name"], "rest_reporter");

    let (status, _) = api_request(
        &app,
        "POST",
        "/api/rest/users/reset",
        Some(&rep_tok),
        Some(json!({"password":"newPassword123"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Reporter requests self password reset via /api/rest/users/reset
    let (st, reset_req) = api_request(
        &app,
        "POST",
        "/api/rest/users/reset",
        Some(&rep_tok),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(reset_req["email_queued"].as_bool().unwrap());

    // Extract token from queued email and redeem via POST /api/rest/users/reset
    let emails = db.list_queued_emails().unwrap();
    let reset_email = emails
        .iter()
        .find(|e| e.email == "rest_reporter@example.com")
        .unwrap();
    let reset_token = reset_email
        .body
        .split("token=")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .trim()
        .to_string();

    let (st, redeem_res) = api_request(
        &app,
        "POST",
        "/api/rest/users/reset",
        Some(&rep_tok),
        Some(json!({ "token": reset_token, "password": "brandNewPassword99" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(redeem_res["password_updated"].as_bool().unwrap());
    assert!(db
        .authenticate("rest_reporter", "brandNewPassword99")
        .unwrap()
        .is_some());

    // 2. Protected user & last-admin guards
    let (st, _) = api_request(
        &app,
        "PATCH",
        "/api/rest/users/1",
        Some(&admin_tok),
        Some(json!({ "access_level": 25 })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _) = api_request(&app, "DELETE", "/api/rest/users/1", Some(&admin_tok), None).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 3. Filters E2E with custom field stripping
    let proj_id = db.create_project("FilterE2E", 10, 10, "", true).unwrap();
    let cf_secret_id = db
        .create_custom_field_full(
            "InternalCode",
            0,
            "",
            "",
            "",
            70,
            70,
            0,
            0,
            false,
            false,
            true,
            true,
            false,
            false,
            false,
            false,
        )
        .unwrap();
    db.link_custom_field_to_project(cf_secret_id, proj_id, 0)
        .unwrap();

    // Admin saves a public filter containing InternalCode custom field
    let mut cf_map = std::collections::BTreeMap::new();
    cf_map.insert(cf_secret_id, vec!["XYZ".to_string()]);
    let (st, pub_flt) = api_request(
        &app,
        "POST",
        "/api/rest/filters",
        Some(&admin_tok),
        Some(json!({
            "name": "PublicFilter",
            "project_id": proj_id,
            "is_public": true,
            "filter": {
                "status": 10,
                "custom_fields": cf_map
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pub_fid = pub_flt["filter"]["id"].as_i64().unwrap();

    // Reporter can read public filter, but inaccessible custom field (access_level_r=70) is stripped
    let (st, flt_for_rep) = api_request(
        &app,
        "GET",
        &format!("/api/rest/filters/{}", pub_fid),
        Some(&rep_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let cf_obj = flt_for_rep["filters"][0]["filter"]["custom_fields"]
        .as_object()
        .unwrap();
    assert!(cf_obj.is_empty());

    // 4. Config E2E (multi-option query + hierarchical effective lookup + delete)
    let (st, _) = api_request(
        &app,
        "POST",
        "/api/rest/config",
        Some(&admin_tok),
        Some(json!({
            "config_id": "max_batch_size",
            "project_id": 0,
            "user_id": 0,
            "config_type": "int",
            "value": 250
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = api_request(
        &app,
        "PUT",
        "/api/rest/config/welcome_banner",
        Some(&admin_tok),
        Some(json!({
            "project_id": proj_id,
            "config_type": "string",
            "value": "Welcome to FilterE2E"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, cfg_multi) = api_request(
        &app,
        "GET",
        &format!(
            "/api/rest/config?option=max_batch_size&option=welcome_banner&project_id={}&effective=true",
            proj_id
        ),
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let cfg_list = cfg_multi["configs"].as_array().unwrap();
    assert_eq!(cfg_list.len(), 2);
    assert_eq!(cfg_list[0]["value"], 250);
    assert_eq!(cfg_list[1]["value"], "Welcome to FilterE2E");

    let (st, _) = api_request(
        &app,
        "DELETE",
        &format!("/api/rest/config/welcome_banner?project_id={}", proj_id),
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn project_override_does_not_grant_global_management_or_expose_outsiders() {
    let db = Db::open_in_memory().unwrap();
    let pid = db.create_project("Restricted", 10, 50, "", true).unwrap();
    let actor = db
        .create_user(
            "local_mgr",
            "Local",
            "l@example.org",
            "password",
            25,
            true,
            false,
        )
        .unwrap();
    let other = db
        .create_user(
            "outsider",
            "Other",
            "o@example.org",
            "password",
            25,
            true,
            false,
        )
        .unwrap();
    db.set_project_user(pid, actor, 70).unwrap();
    let token = db.create_api_token(actor, "local").unwrap().1;
    let app = build_router(db);
    let path = format!("/api/rest/projects/{pid}");
    for level in [0, -1] {
        let (status, data) = api_request(
            &app,
            "GET",
            &format!("{path}/users?access_level={level}"),
            Some(&token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let users = data["users"].as_array().unwrap();
        assert!(users.iter().any(|u| u["id"] == actor));
        assert!(!users.iter().any(|u| u["id"] == other));
    }
    for (method, url, body) in [
        ("PATCH", path.clone(), Some(json!({"name":"Changed"}))),
        (
            "POST",
            format!("{path}/users"),
            Some(json!({"user_id":other,"access_level":70})),
        ),
        ("DELETE", path, None),
    ] {
        assert_eq!(
            api_request(&app, method, &url, Some(&token), body).await.0,
            StatusCode::FORBIDDEN
        );
    }
}
