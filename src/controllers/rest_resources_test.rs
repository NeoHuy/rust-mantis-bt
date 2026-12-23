use super::*;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::json;
use tower::ServiceExt;

fn setup_db_with_users() -> (Db, String, String, String, String) {
    let db = Db::open_in_memory().unwrap();
    let (_, admin_tok) = db.create_api_token(1, "admin-tok").unwrap();

    let mgr_id = db
        .create_user(
            "mgr1",
            "Manager One",
            "mgr1@example.com",
            "secret123",
            70,
            true,
            false,
        )
        .unwrap();
    let (_, mgr_tok) = db.create_api_token(mgr_id, "mgr-tok").unwrap();

    let dev_id = db
        .create_user(
            "dev1",
            "Dev One",
            "dev1@example.com",
            "secret123",
            55,
            true,
            false,
        )
        .unwrap();
    let (_, dev_tok) = db.create_api_token(dev_id, "dev-tok").unwrap();

    let rep_id = db
        .create_user(
            "rep1",
            "Rep One",
            "rep1@example.com",
            "secret123",
            25,
            true,
            false,
        )
        .unwrap();
    let (_, rep_tok) = db.create_api_token(rep_id, "rep-tok").unwrap();

    (db, admin_tok, mgr_tok, dev_tok, rep_tok)
}

async fn send_json(
    app: &Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {}", token));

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

#[test]
fn test_input_resolvers_and_validators() {
    assert_eq!(IdOrNameInput::Id(10).resolve_project_status().unwrap(), 10);
    assert_eq!(
        IdOrNameInput::Name("Release".to_string())
            .resolve_project_status()
            .unwrap(),
        30
    );
    assert!(IdOrNameInput::Id(999).resolve_project_status().is_err());

    assert_eq!(IdOrNameInput::Id(50).resolve_view_state().unwrap(), 50);
    assert_eq!(
        IdOrNameInput::Name("public".to_string())
            .resolve_view_state()
            .unwrap(),
        10
    );
    assert!(IdOrNameInput::Name("hidden".to_string())
        .resolve_view_state()
        .is_err());

    assert_eq!(IdOrNameInput::Id(55).resolve_access_level().unwrap(), 55);
    assert_eq!(
        IdOrNameInput::Name("manager".to_string())
            .resolve_access_level()
            .unwrap(),
        70
    );
    assert!(IdOrNameInput::Id(42).resolve_access_level().is_err());

    assert_eq!(
        TimestampInput::Epoch(1_700_000_000).resolve().unwrap(),
        Some(1_700_000_000)
    );
    assert_eq!(
        TimestampInput::Text("2026-05-01T12:00:00Z".to_string())
            .resolve()
            .unwrap(),
        Some(crate::views::parse_date_to_epoch("2026-05-01"))
    );
    assert_eq!(
        TimestampInput::Text("   ".to_string()).resolve().unwrap(),
        None
    );
    assert!(TimestampInput::Epoch(-5).resolve().is_err());
    assert!(TimestampInput::Text("not-a-date".to_string())
        .resolve()
        .is_err());

    assert_eq!(validate_username("alice_1").unwrap(), "alice_1");
    assert!(validate_username("me").is_err());
    assert!(validate_username("bad user").is_err());
    assert!(validate_optional_email("alice@example.com").is_ok());
    assert!(validate_optional_email("notanemail").is_err());

    assert_eq!(
        resolve_config_type_and_value(None, &json!(42)).unwrap(),
        (CONFIG_TYPE_INT, "42".to_string())
    );
    assert_eq!(
        resolve_config_type_and_value(None, &json!("hello")).unwrap(),
        (CONFIG_TYPE_STRING, "hello".to_string())
    );
    assert!(resolve_config_type_and_value(
        Some(&ConfigTypeInput::Code(CONFIG_TYPE_INT)),
        &json!("abc")
    )
    .is_err());
    assert!(resolve_config_type_and_value(
        Some(&ConfigTypeInput::Name("complex".to_string())),
        &json!("{broken")
    )
    .is_err());

    let redacted = serialize_config_entry(&Config {
        config_id: "jira_api_token".to_string(),
        project_id: 0,
        user_id: 0,
        access_reqd: 90,
        config_type: CONFIG_TYPE_STRING,
        value: "super-secret".to_string(),
    });
    assert!(redacted["redacted"].as_bool().unwrap_or(false));
    assert!(redacted["value"].is_null());
    assert_eq!(redacted["raw_value"], "********");
}

#[tokio::test]
async fn test_projects_versions_subprojects_users_handlers_crud() {
    let (db, admin_tok, mgr_tok, dev_tok, rep_tok) = setup_db_with_users();
    let app = router().with_state(db.clone());

    // Reporter cannot create project (403)
    let (st, _) = send_json(
        &app,
        "POST",
        "/api/rest/projects",
        &rep_tok,
        Some(json!({ "name": "DeniedProj" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Manager creates project
    let (st, created) = send_json(
        &app,
        "POST",
        "/api/rest/projects",
        &mgr_tok,
        Some(json!({
            "name": "Alpha",
            "status": { "name": "release" },
            "view_state": { "id": 10 },
            "description": "Core project",
            "access_min": { "id": 25 }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let proj_id = created["project"]["id"].as_i64().unwrap();
    assert_eq!(created["project"]["status"]["id"], 30);
    assert_eq!(created["project"]["access_min"]["id"], 25);

    // Duplicate project name returns 409 Conflict
    let (st, _) = send_json(
        &app,
        "POST",
        "/api/rest/projects",
        &mgr_tok,
        Some(json!({ "name": "Alpha" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Developer cannot update project (403)
    let (st, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/projects/{}", proj_id),
        &dev_tok,
        Some(json!({ "description": "hacked" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Manager updates project
    let (st, updated) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/projects/{}", proj_id),
        &mgr_tok,
        Some(json!({ "description": "Updated core", "status": 50 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(updated["project"]["description"], "Updated core");
    assert_eq!(updated["project"]["status"]["id"], 50);

    // Versions CRUD + cross-project guard
    let (st, ver_created) = send_json(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/versions", proj_id),
        &mgr_tok,
        Some(json!({
            "name": "1.0.0",
            "description": "Initial",
            "released": false,
            "timestamp": "2026-06-01"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ver_id = ver_created["version"]["id"].as_i64().unwrap();

    let (st, ver_list) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/versions?released=false", proj_id),
        &rep_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ver_list["versions"].as_array().unwrap().len(), 1);

    let (st, ver_upd) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/projects/{}/versions/{}", proj_id, ver_id),
        &mgr_tok,
        Some(json!({ "released": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(ver_upd["version"]["released"].as_bool().unwrap());

    // Create second project Beta for subprojects & cross-project checks
    let (st, beta) = send_json(
        &app,
        "POST",
        "/api/rest/projects",
        &admin_tok,
        Some(json!({ "name": "Beta" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let beta_id = beta["project"]["id"].as_i64().unwrap();

    // Cross-project version access returns 404
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/versions/{}", beta_id, ver_id),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Subprojects CRUD & cycle guard
    let (st, sub_res) = send_json(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/subprojects", proj_id),
        &mgr_tok,
        Some(json!({ "project": { "id": beta_id }, "inherit_parent": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert!(sub_res["subproject"]["inherit_parent"].as_bool().unwrap());

    // Adding Alpha under Beta creates cycle -> 400
    let (st, _) = send_json(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/subprojects", beta_id),
        &mgr_tok,
        Some(json!({ "project_id": proj_id })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, sub_upd) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/projects/{}/subprojects/{}", proj_id, beta_id),
        &mgr_tok,
        Some(json!({ "inherit_parent": false })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(!sub_upd["subproject"]["inherit_parent"].as_bool().unwrap());

    // Project Users & Privilege Escalation Guard
    let rep_id = db.get_user_by_username("rep1").unwrap().unwrap().id;
    // Manager (70) cannot assign Administrator (90)
    let (st, _) = send_json(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/users", proj_id),
        &mgr_tok,
        Some(json!({ "user_id": rep_id, "access_level": { "id": 90 } })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Manager promotes rep1 to Developer (55) on Alpha
    let (st, _) = send_json(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/users", proj_id),
        &mgr_tok,
        Some(json!({ "user_id": rep_id, "access_level": { "name": "developer" } })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // Handlers now include rep1 (promoted to 55), dev1, mgr1, administrator
    let (st, handlers_res) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/handlers", proj_id),
        &rep_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let handler_names: Vec<&str> = handlers_res["handlers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|h| h["name"].as_str())
        .collect();
    assert!(handler_names.contains(&"rep1"));
    assert!(handler_names.contains(&"dev1"));

    // Cleanup deletes
    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/projects/{}/users/{}", proj_id, rep_id),
        &mgr_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/projects/{}/subprojects/{}", proj_id, beta_id),
        &mgr_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/projects/{}/versions/{}", proj_id, ver_id),
        &mgr_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/projects/{}", proj_id),
        &mgr_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn test_users_resets_tokens_filters_and_config_crud() {
    let (db, admin_tok, mgr_tok, _dev_tok, rep_tok) = setup_db_with_users();
    let app = router().with_state(db.clone());

    // Non-admin cannot list or create users
    let (st, _) = send_json(&app, "GET", "/api/rest/users", &mgr_tok, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        "POST",
        "/api/rest/users",
        &mgr_tok,
        Some(json!({ "username": "nope", "password": "password123" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Admin creates user
    let (st, u_res) = send_json(
        &app,
        "POST",
        "/api/rest/users",
        &admin_tok,
        Some(json!({
            "username": "alice",
            "real_name": "Alice Tester",
            "email": "alice@example.com",
            "password": "alicePassword1",
            "access_level": { "name": "developer" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let alice_id = u_res["user"]["id"].as_i64().unwrap();
    assert!(u_res["user"].get("password").is_none());
    assert!(u_res["user"].get("cookie_string").is_none());

    // Admin resets Alice's password via empty PUT (queues email + token)
    let (st, reset_res) = send_json(
        &app,
        "PUT",
        &format!("/api/rest/users/{}/reset", alice_id),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(reset_res["reset"].as_bool().unwrap());
    assert!(reset_res["email_queued"].as_bool().unwrap());
    assert!(reset_res.get("token").is_none());

    // Admin sets direct password via reset
    let (st, reset_pw) = send_json(
        &app,
        "POST",
        &format!("/api/rest/users/{}/reset", alice_id),
        &admin_tok,
        Some(json!({ "password": "newAlicePassword2" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(reset_pw["password_updated"].as_bool().unwrap());
    assert!(db
        .authenticate("alice", "newAlicePassword2")
        .unwrap()
        .is_some());

    // Tokens CRUD for Alice (by Admin)
    let (st, tok_created) = send_json(
        &app,
        "POST",
        &format!("/api/rest/users/{}/tokens", alice_id),
        &admin_tok,
        Some(json!({ "name": "alice-ci", "scope": "api" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let alice_raw_tok = tok_created["token"].as_str().unwrap().to_string();
    let alice_tok_id = tok_created["id"].as_i64().unwrap();

    // Alice cannot escalate her own access_level
    let (st, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/users/{}", alice_id),
        &alice_raw_tok,
        Some(json!({ "access_level": 90 })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Alice can list her own tokens via /api/rest/users/me/tokens (hash is never returned)
    let (st, my_toks) = send_json(
        &app,
        "GET",
        "/api/rest/users/me/tokens",
        &alice_raw_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(my_toks["tokens"].as_array().unwrap().len(), 1);
    assert!(my_toks["tokens"][0].get("hash").is_none());
    assert!(my_toks["tokens"][0].get("token").is_none());

    // Revoke Alice's token
    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/users/me/tokens/{}", alice_tok_id),
        &alice_raw_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // Revoked token is rejected with 401
    let (st, _) = send_json(
        &app,
        "GET",
        "/api/rest/users/me/tokens",
        &alice_raw_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Saved Filters CRUD & RBAC
    let pid = db.create_project("FilterProj", 10, 10, "", true).unwrap();
    // Reporter cannot create public filter
    let (st, _) = send_json(
        &app,
        "POST",
        "/api/rest/filters",
        &rep_tok,
        Some(json!({ "name": "PublicAttempt", "project_id": pid, "is_public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Reporter creates private filter
    let (st, f_res) = send_json(
        &app,
        "POST",
        "/api/rest/filters",
        &rep_tok,
        Some(json!({
            "name": "MyPrivateBugs",
            "project_id": pid,
            "is_public": false,
            "filter": { "status": 10, "search": "crash" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let fid = f_res["filter"]["id"].as_i64().unwrap();

    // Manager cannot view or delete another user's private filter
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/filters/{}", fid),
        &mgr_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/filters/{}", fid),
        &mgr_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Reporter updates & deletes own filter
    let (st, f_upd) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/filters/{}", fid),
        &rep_tok,
        Some(json!({ "name": "RenamedFilter" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(f_upd["filter"]["name"], "RenamedFilter");

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/filters/{}", fid),
        &rep_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // Config CRUD & RBAC
    // Reporter forbidden on config
    let (st, _) = send_json(&app, "GET", "/api/rest/config", &rep_tok, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Manager forbidden on global arbitrary config
    let (st, _) = send_json(
        &app,
        "POST",
        "/api/rest/config",
        &mgr_tok,
        Some(json!({ "config_id": "site_banner", "value": "Hello" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Manager CAN configure workflow_thresholds on project scope
    let (st, _) = send_json(
        &app,
        "PUT",
        &format!("/api/rest/config/{}", CONFIG_WORKFLOW_THRESHOLDS),
        &mgr_tok,
        Some(json!({
            "project_id": pid,
            "user_id": 0,
            "config_type": 3,
            "value": { "report_bug": 25, "close_bug": 70 }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Admin sets sensitive and regular configs, sensitive is redacted on GET
    let (st, _) = send_json(
        &app,
        "POST",
        "/api/rest/config",
        &admin_tok,
        Some(json!({ "config_id": "custom_api_key", "value": "top-secret-123" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, cfg_get) = send_json(
        &app,
        "GET",
        "/api/rest/config/custom_api_key",
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(cfg_get["config"]["redacted"].as_bool().unwrap());
    assert!(cfg_get["config"]["value"].is_null());

    let (st, _) = send_json(
        &app,
        "DELETE",
        "/api/rest/config/custom_api_key",
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // Admin deletes Alice
    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/users/{}", alice_id),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn test_controllers_router_builds_without_route_conflicts() {
    let (db, admin_tok, _, _, _) = setup_db_with_users();
    // Directly construct the merged master router so any matchit/axum path or method overlap panics here.
    let _master: Router = crate::controllers::router().with_state(db.clone());
    let app = crate::controllers::build_router(db.clone());

    // Existing routes from api::router()
    let (st, me) = send_json(&app, "GET", "/api/rest/users/me", &admin_tok, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(me["name"], "administrator");
    let (st, _) = send_json(&app, "GET", "/api/rest/projects", &admin_tok, None).await;
    assert_eq!(st, StatusCode::OK);

    // Every new route in rest_resources::router() dispatched through build_router
    let (st, p1) = send_json(
        &app,
        "POST",
        "/api/rest/projects",
        &admin_tok,
        Some(json!({ "name": "MasterP1" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pid1 = p1["project"]["id"].as_i64().unwrap();

    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}", pid1),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/projects/{}", pid1),
        &admin_tok,
        Some(json!({ "description": "patched" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, p2) = send_json(
        &app,
        "POST",
        "/api/rest/projects",
        &admin_tok,
        Some(json!({ "name": "MasterP2" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pid2 = p2["project"]["id"].as_i64().unwrap();

    let (st, ver) = send_json(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/versions", pid1),
        &admin_tok,
        Some(json!({ "name": "1.0" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let vid = ver["version"]["id"].as_i64().unwrap();
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/versions", pid1),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/versions/{}", pid1, vid),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = send_json(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/subprojects", pid1),
        &admin_tok,
        Some(json!({ "project_id": pid2 })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/subprojects", pid1),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/projects/{}/subprojects/{}", pid1, pid2),
        &admin_tok,
        Some(json!({ "inherit_parent": false })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let dev_id = db.get_user_by_username("dev1").unwrap().unwrap().id;
    let (st, _) = send_json(
        &app,
        "POST",
        &format!("/api/rest/projects/{}/users", pid1),
        &admin_tok,
        Some(json!({ "user_id": dev_id, "access_level": 55 })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/users", pid1),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "PUT",
        &format!("/api/rest/projects/{}/users/{}", pid1, dev_id),
        &admin_tok,
        Some(json!({ "access_level": 70 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/projects/{}/handlers", pid1),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = send_json(&app, "GET", "/api/rest/users", &admin_tok, None).await;
    assert_eq!(st, StatusCode::OK);
    let (st, u_cr) = send_json(
        &app,
        "POST",
        "/api/rest/users",
        &admin_tok,
        Some(json!({ "username": "master_u", "password": "password123" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let uid = u_cr["user"]["id"].as_i64().unwrap();
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/users/{}", uid),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "PUT",
        &format!("/api/rest/users/{}/reset", uid),
        &admin_tok,
        Some(json!({ "password": "password456" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "POST",
        "/api/rest/users/reset",
        &admin_tok,
        Some(json!({ "username": "master_u", "password": "password789" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = send_json(&app, "GET", "/api/rest/users/tokens", &admin_tok, None).await;
    assert_eq!(st, StatusCode::OK);
    let (st, t_me) = send_json(
        &app,
        "POST",
        "/api/rest/users/me/token",
        &admin_tok,
        Some(json!({ "name": "master-me-tok" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let tid_me = t_me["id"].as_i64().unwrap();
    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/users/me/tokens/{}", tid_me),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, t_u) = send_json(
        &app,
        "POST",
        &format!("/api/rest/users/{}/tokens", uid),
        &admin_tok,
        Some(json!({ "name": "master-u-tok" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let tid_u = t_u["id"].as_i64().unwrap();
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/users/{}/tokens", uid),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/users/{}/tokens/{}", uid, tid_u),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, flt) = send_json(
        &app,
        "POST",
        "/api/rest/filters",
        &admin_tok,
        Some(json!({ "name": "MasterFilter", "project_id": pid1 })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let fid = flt["filter"]["id"].as_i64().unwrap();
    let (st, _) = send_json(&app, "GET", "/api/rest/filters", &admin_tok, None).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/filters/{}", fid),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/filters/{}", fid),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _) = send_json(
        &app,
        "POST",
        "/api/rest/config",
        &admin_tok,
        Some(json!({ "config_id": "master_opt", "value": "ok" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(&app, "GET", "/api/rest/config", &admin_tok, None).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(&app, "GET", "/api/rest/config/master_opt", &admin_tok, None).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        "DELETE",
        "/api/rest/config/master_opt",
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/users/{}", uid),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/projects/{}", pid2),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/projects/{}", pid1),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn test_conditional_rest_get_etag_checks_permissions_before_304() {
    let (db, admin_tok, _, _, rep_tok) = setup_db_with_users();
    db.set_config_entry("etag_test_opt", 0, 0, 90, CONFIG_TYPE_STRING, "secret-cfg")
        .unwrap();
    let priv_pid = db
        .create_project("EtagPrivateProj", 10, 50, "Private", true)
        .unwrap();
    let priv_fid = db
        .save_filter(1, 0, false, "AdminPrivateFilter", &BugFilter::default())
        .unwrap();

    let app = crate::controllers::build_router(db);

    let flt_uri = format!("/api/rest/filters/{}", priv_fid);
    let proj_uri = format!("/api/rest/projects/{}/versions", priv_pid);
    for (uri, unauth_status) in [
        ("/api/rest/config", StatusCode::FORBIDDEN),
        ("/api/rest/users", StatusCode::FORBIDDEN),
        (flt_uri.as_str(), StatusCode::FORBIDDEN),
        (proj_uri.as_str(), StatusCode::NOT_FOUND),
    ] {
        // Admin gets 200 + ETag
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(uri)
                    .header("authorization", format!("Bearer {}", admin_tok))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let etag = res
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        // Admin with matching If-None-Match gets 304 Not Modified
        let res_304 = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(uri)
                    .header("authorization", format!("Bearer {}", admin_tok))
                    .header(header::IF_NONE_MATCH, &etag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_304.status(), StatusCode::NOT_MODIFIED);

        // Lower-privileged Reporter with matching If-None-Match (or *) gets 403/404, never 304
        for validator in [etag.as_str(), "*"] {
            let res_denied = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri(uri)
                        .header("authorization", format!("Bearer {}", rep_tok))
                        .header(header::IF_NONE_MATCH, validator)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res_denied.status(), unauth_status);
        }
    }
}

#[tokio::test]
async fn test_403_and_404_and_cross_user_token_reset_guards() {
    let (db, admin_tok, mgr_tok, _, rep_tok) = setup_db_with_users();
    let app = router().with_state(db.clone());
    let rep_id = db.get_user_by_username("rep1").unwrap().unwrap().id;
    let mgr_id = db.get_user_by_username("mgr1").unwrap().unwrap().id;

    // 404 paths for missing resources
    let (st, _) = send_json(
        &app,
        "PATCH",
        "/api/rest/projects/99999",
        &admin_tok,
        Some(json!({ "name": "Missing" })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _) = send_json(
        &app,
        "GET",
        "/api/rest/projects/99999/versions",
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _) = send_json(&app, "GET", "/api/rest/users/99999", &admin_tok, None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _) = send_json(&app, "GET", "/api/rest/filters/99999", &admin_tok, None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _) = send_json(
        &app,
        "GET",
        "/api/rest/config/nonexistent_cfg_key",
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _) = send_json(
        &app,
        "DELETE",
        "/api/rest/users/me/tokens/99999",
        &rep_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 403 paths: non-admin cannot list/create/revoke tokens or reset password for another user
    let (st, _) = send_json(
        &app,
        "GET",
        &format!("/api/rest/users/{}/tokens", mgr_id),
        &rep_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        "POST",
        &format!("/api/rest/users/{}/tokens", mgr_id),
        &rep_tok,
        Some(json!({ "name": "stolen" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/users/{}/tokens/1", mgr_id),
        &rep_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        "PUT",
        &format!("/api/rest/users/{}/reset", rep_id),
        &mgr_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Protected user cannot be reset or deleted (403)
    let prot_id = db
        .create_user(
            "prot_u",
            "Protected",
            "prot@example.com",
            "secret123",
            55,
            true,
            true,
        )
        .unwrap();
    let (st, _) = send_json(
        &app,
        "PUT",
        &format!("/api/rest/users/{}/reset", prot_id),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/users/{}", prot_id),
        &admin_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/users/{}", prot_id),
        &admin_tok,
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Second admin cannot self-demote, self-disable, or self-delete even when another admin exists
    let admin2_id = db
        .create_user(
            "admin2",
            "Admin Two",
            "a2@example.com",
            "secret123",
            90,
            true,
            false,
        )
        .unwrap();
    let (_, admin2_tok) = db.create_api_token(admin2_id, "admin2-tok").unwrap();

    let (st, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/users/{}", admin2_id),
        &admin2_tok,
        Some(json!({ "access_level": 70 })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _) = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/users/{}", admin2_id),
        &admin2_tok,
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _) = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/users/{}", admin2_id),
        &admin2_tok,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Private project invisible to non-member Reporter returns 404 (not 403) on mutations and reads
    let priv_pid = db
        .create_project("HiddenPriv", 10, 50, "Secret", true)
        .unwrap();
    for (method, path, body) in [
        (
            "PATCH",
            format!("/api/rest/projects/{}", priv_pid),
            Some(json!({ "name": "X" })),
        ),
        ("DELETE", format!("/api/rest/projects/{}", priv_pid), None),
        (
            "POST",
            format!("/api/rest/projects/{}/versions", priv_pid),
            Some(json!({ "name": "1.0" })),
        ),
        (
            "POST",
            format!("/api/rest/projects/{}/subprojects", priv_pid),
            Some(json!({ "project_id": 1 })),
        ),
        (
            "POST",
            format!("/api/rest/projects/{}/users", priv_pid),
            Some(json!({ "user_id": rep_id, "access_level": 70 })),
        ),
        (
            "GET",
            format!("/api/rest/projects/{}/handlers", priv_pid),
            None,
        ),
    ] {
        let (st, _) = send_json(&app, method, &path, &rep_tok, body).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }
}
