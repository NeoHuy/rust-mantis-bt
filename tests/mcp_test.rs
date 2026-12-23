use axum::body::Body;
use axum::http::{Request, StatusCode};
use rust_mantis_bt::{build_router, db::Db};
use tower::ServiceExt;

async fn login(app: &axum::Router, username: &str, password: &str) -> String {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/login")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "username={}&password={}",
                    username, password
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    res.headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn test_token_governance_and_admin_oversight() {
    let db = Db::open_in_memory().unwrap();
    // Default admin already created (id=1, administrator/root, level=90)
    // Create Reporter user (level=25)
    let reporter_id = db
        .create_user(
            "reporter_user",
            "Reporter User",
            "reporter@test.com",
            "password123",
            25,
            true,
            false,
        )
        .unwrap();
    // Create Viewer user (level=10)
    let _viewer_id = db
        .create_user(
            "viewer_user",
            "Viewer User",
            "viewer@test.com",
            "password123",
            10,
            true,
            false,
        )
        .unwrap();

    let app = build_router(db.clone());

    let viewer_cookie = login(&app, "viewer_user", "password123").await;
    let reporter_cookie = login(&app, "reporter_user", "password123").await;
    let admin_cookie = login(&app, "administrator", "root").await;

    // 1. Viewer cannot view api_tokens_page (403 Forbidden)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api_tokens_page")
                .header("cookie", &viewer_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 2. Viewer cannot create API token (403 Forbidden)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api_token_create")
                .header("cookie", &viewer_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("name=ViewerToken"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 3. Reporter can view api_tokens_page (200 OK)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api_tokens_page")
                .header("cookie", &reporter_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), 1024 * 64)
        .await
        .unwrap();
    let body_str = String::from_utf8_lossy(&body);
    assert!(!body_str.contains("System-Wide API Tokens"));

    // 4. Reporter creates an API token
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api_token_create")
                .header("cookie", &reporter_cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("name=ReporterToken"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);

    // Verify token exists via db
    let reporter_tokens = db.list_api_tokens(reporter_id).unwrap();
    assert_eq!(reporter_tokens.len(), 1);
    let token_id = reporter_tokens[0].id;

    // 5. Admin lists all system tokens via Db
    let all_tokens = db.list_all_api_tokens().unwrap();
    assert!(all_tokens
        .iter()
        .any(|(t, username, _)| t.id == token_id && username == "reporter_user"));

    // 6. Admin visits api_tokens_page and sees System-Wide API Tokens table
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api_tokens_page")
                .header("cookie", &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), 1024 * 64)
        .await
        .unwrap();
    let body_str = String::from_utf8_lossy(&body);
    assert!(body_str.contains("System-Wide API Tokens (Administrator View)"));
    assert!(body_str.contains("reporter_user"));

    // 7. Admin revokes Reporter's token
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api_token_revoke/{}", token_id))
                .header("cookie", &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);

    // Verify token is gone
    let reporter_tokens = db.list_api_tokens(reporter_id).unwrap();
    assert_eq!(reporter_tokens.len(), 0);
}

#[test]
fn test_cli_token_creation() {
    let db = Db::open_in_memory().unwrap();
    db.create_user(
        "reporter_user",
        "Reporter User",
        "rep@test.com",
        "pass",
        25,
        true,
        false,
    )
    .unwrap();
    db.create_user(
        "viewer_user",
        "Viewer User",
        "view@test.com",
        "pass",
        10,
        true,
        false,
    )
    .unwrap();

    // 1. Normal server start (no create-token arg) returns Ok(None)
    let res = rust_mantis_bt::handle_cli_command(&db, &["mantis".to_string()]);
    assert_eq!(res, Ok(None));

    // 2. Non-existent user returns Err
    let res = rust_mantis_bt::handle_cli_command(
        &db,
        &[
            "mantis".to_string(),
            "create-token".to_string(),
            "--user".to_string(),
            "ghost".to_string(),
        ],
    );
    assert!(res.is_err());
    assert!(res.unwrap_err().contains("not found"));

    // 3. Viewer user (< 25) returns Err
    let res = rust_mantis_bt::handle_cli_command(
        &db,
        &[
            "mantis".to_string(),
            "create-token".to_string(),
            "--user".to_string(),
            "viewer_user".to_string(),
        ],
    );
    assert!(res.is_err());
    assert!(res
        .unwrap_err()
        .contains("Reporter (25) or higher is required"));

    // 4. Reporter user (>= 25) returns Ok(Some(output))
    let res = rust_mantis_bt::handle_cli_command(
        &db,
        &[
            "mantis".to_string(),
            "create-token".to_string(),
            "--user".to_string(),
            "reporter_user".to_string(),
            "--name".to_string(),
            "Terminal Token".to_string(),
        ],
    );
    assert!(res.is_ok());
    let out = res.unwrap().unwrap();
    assert!(out.contains("Terminal Token"));
    assert!(out.contains("reporter_user"));

    // Verify token is authenticatable
    let user = db.get_user_by_username("reporter_user").unwrap().unwrap();
    let tokens = db.list_api_tokens(user.id).unwrap();
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].name, "Terminal Token");
}

#[test]
fn test_mcp_tools_and_rbac_dispatch() {
    use rust_mantis_bt::mcp::tools::{all_tool_definitions, dispatch_tool_call};
    use serde_json::json;

    let db = Db::open_in_memory().unwrap();
    let dev_id = db
        .create_user(
            "dev_user",
            "Developer",
            "dev@test.com",
            "pass",
            55,
            true,
            false,
        )
        .unwrap();
    let dev_user = db.get_user_by_id(dev_id).unwrap().unwrap();

    let mgr_id = db
        .create_user(
            "mgr_user",
            "Manager",
            "mgr@test.com",
            "pass",
            70,
            true,
            false,
        )
        .unwrap();
    let mgr_user = db.get_user_by_id(mgr_id).unwrap().unwrap();

    let updater_id = db
        .create_user(
            "updater_user",
            "Updater",
            "up@test.com",
            "pass",
            40,
            true,
            false,
        )
        .unwrap();
    let updater_user = db.get_user_by_id(updater_id).unwrap().unwrap();

    let rep_id = db
        .create_user(
            "rep_user",
            "Reporter",
            "rep@test.com",
            "pass",
            25,
            true,
            false,
        )
        .unwrap();
    let rep_user = db.get_user_by_id(rep_id).unwrap().unwrap();

    let rep2_id = db
        .create_user(
            "rep2_user",
            "Reporter 2",
            "rep2@test.com",
            "pass",
            25,
            true,
            false,
        )
        .unwrap();
    let rep2_user = db.get_user_by_id(rep2_id).unwrap().unwrap();

    let view_id = db
        .create_user(
            "view_user",
            "Viewer",
            "view@test.com",
            "pass",
            10,
            true,
            false,
        )
        .unwrap();
    let view_user = db.get_user_by_id(view_id).unwrap().unwrap();

    // Projects: 1 public (view_state=10), 1 private (view_state=50)
    let pub_proj_id = db
        .create_project("Public Proj", 10, 10, "Public", true)
        .unwrap();
    let cat_id = db.add_category(pub_proj_id, "General", 0).unwrap();

    let priv_proj_id = db
        .create_project("Private Proj", 10, 50, "Private", true)
        .unwrap();
    // Assign dev_user to private proj with level 55
    db.set_project_user(priv_proj_id, dev_id, 55).unwrap();

    // Verify all 19 tool definitions
    let tools = all_tool_definitions();
    assert_eq!(tools.len(), 19);
    for expected in [
        "whoami",
        "list_projects",
        "get_project_metadata",
        "search_issues",
        "get_issue",
        "create_issue",
        "update_issue",
        "add_issue_note",
        "list_tags",
        "attach_issue_tag",
        "detach_issue_tag",
        "add_issue_relationship",
        "delete_issue_relationship",
        "list_filters",
        "run_filter",
        "save_filter",
        "delete_filter",
        "list_issue_attachments",
        "get_attachment_metadata",
    ] {
        assert!(
            tools.iter().any(|t| t.name == expected),
            "Missing tool definition: {}",
            expected
        );
    }

    // 1. whoami
    let res = dispatch_tool_call(&db, &rep_user, "whoami", json!({}));
    assert!(!res.is_error);
    assert!(res.content[0].text.contains("rep_user"));
    assert!(res.content[0].text.contains("25"));

    // 2. list_projects
    let res = dispatch_tool_call(&db, &rep_user, "list_projects", json!({}));
    assert!(!res.is_error);
    assert!(res.content[0].text.contains("Public Proj"));
    assert!(!res.content[0].text.contains("Private Proj"));

    let res = dispatch_tool_call(&db, &dev_user, "list_projects", json!({}));
    assert!(!res.is_error);
    assert!(res.content[0].text.contains("Public Proj"));
    assert!(res.content[0].text.contains("Private Proj"));

    // 3. get_project_metadata
    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "get_project_metadata",
        json!({ "project_id": pub_proj_id }),
    );
    assert!(!res.is_error);
    assert!(res.content[0].text.contains("General"));

    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "get_project_metadata",
        json!({ "project_id": priv_proj_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // 4. create_issue
    // project_id <= 0 fails
    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "create_issue",
        json!({
            "project_id": 0,
            "category_id": cat_id,
            "summary": "Bug under 0",
            "description": "Desc"
        }),
    );
    assert!(res.is_error);
    assert!(res.content[0]
        .text
        .contains("Project ID must be greater than 0"));

    // invalid category_id fails
    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "create_issue",
        json!({
            "project_id": pub_proj_id,
            "category_id": 9999,
            "summary": "Bug with wrong cat",
            "description": "Desc"
        }),
    );
    assert!(res.is_error);
    assert!(res.content[0]
        .text
        .contains("not found or does not belong to project"));

    // Viewer fails
    let res = dispatch_tool_call(
        &db,
        &view_user,
        "create_issue",
        json!({
            "project_id": pub_proj_id,
            "category_id": cat_id,
            "summary": "Bug by viewer",
            "description": "Desc"
        }),
    );
    assert!(res.is_error);
    assert!(res.content[0]
        .text
        .contains("Reporter (25) or higher access required"));

    // Reporter succeeds
    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "create_issue",
        json!({
            "project_id": pub_proj_id,
            "category_id": cat_id,
            "summary": "Bug by reporter",
            "description": "Desc"
        }),
    );
    assert!(!res.is_error);
    let parsed: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let issue_id = parsed["issue_id"].as_i64().unwrap();

    let created_bug = db.get_bug(issue_id).unwrap().unwrap();
    assert_eq!(created_bug.reporter_id, rep_user.id);

    // 5. add_issue_note
    // Reporter cannot record time tracking
    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "add_issue_note",
        json!({
            "issue_id": issue_id,
            "text": "Note with time",
            "time_tracking": 120
        }),
    );
    assert!(res.is_error);
    assert!(res.content[0]
        .text
        .contains("Developer (55) or higher required to record time tracking"));

    // Developer can record time tracking
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "add_issue_note",
        json!({
            "issue_id": issue_id,
            "text": "Dev note with time",
            "time_tracking": 60
        }),
    );
    assert!(!res.is_error);

    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "add_issue_note",
        json!({
            "issue_id": issue_id,
            "text": "Note from reporter"
        }),
    );
    assert!(!res.is_error);
    let notes = db.list_bugnotes(issue_id, 90).unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].reporter_id, dev_user.id);
    assert_eq!(notes[1].reporter_id, rep_user.id);

    // 6. update_issue
    // Different reporter (rep2_user) tries to update -> Permission Denied
    let res = dispatch_tool_call(
        &db,
        &rep2_user,
        "update_issue",
        json!({
            "issue_id": issue_id,
            "status": 50
        }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // Developer updates issue and assigns handler -> OK
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "update_issue",
        json!({
            "issue_id": issue_id,
            "status": 50,
            "handler_id": dev_id
        }),
    );
    assert!(!res.is_error);
    let updated_bug = db.get_bug(issue_id).unwrap().unwrap();
    assert_eq!(updated_bug.status, 50);
    assert_eq!(updated_bug.handler_id, dev_id);

    // Verify atomic RBAC: attempting to change priority + close issue without Manager level
    // must fail AND must NOT apply the priority change (no partial updates!)
    let prev_priority = updated_bug.priority;
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "update_issue",
        json!({
            "issue_id": issue_id,
            "priority": 60,
            "status": 90
        }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Access level 70 required"));
    let bug_unchanged = db.get_bug(issue_id).unwrap().unwrap();
    assert_eq!(bug_unchanged.priority, prev_priority);
    assert_ne!(bug_unchanged.priority, 60);

    // Developer tries to close issue (status=90) without Manager level (70) -> Denied
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "update_issue",
        json!({
            "issue_id": issue_id,
            "status": 90
        }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Access level 70 required"));

    // Manager can close issue (status=90) -> OK
    let res = dispatch_tool_call(
        &db,
        &mgr_user,
        "update_issue",
        json!({
            "issue_id": issue_id,
            "status": 90
        }),
    );
    assert!(!res.is_error);
    let closed_bug = db.get_bug(issue_id).unwrap().unwrap();
    assert_eq!(closed_bug.status, 90);

    // Reopen to feedback (status=20) by developer -> OK
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "update_issue",
        json!({
            "issue_id": issue_id,
            "status": 20
        }),
    );
    assert!(!res.is_error);

    // 7. Private issue visibility
    let priv_issue_res = dispatch_tool_call(
        &db,
        &dev_user,
        "create_issue",
        json!({
            "project_id": pub_proj_id,
            "category_id": cat_id,
            "summary": "Secret private issue",
            "description": "Secret details",
            "view_state": 50
        }),
    );
    assert!(!priv_issue_res.is_error);
    let parsed_priv: serde_json::Value =
        serde_json::from_str(&priv_issue_res.content[0].text).unwrap();
    let priv_issue_id = parsed_priv["issue_id"].as_i64().unwrap();

    // Viewer gets uniform "not found" on private issue (prevents ID probing)
    let hidden_res = dispatch_tool_call(
        &db,
        &view_user,
        "get_issue",
        json!({ "issue_id": priv_issue_id }),
    );
    assert!(hidden_res.is_error);
    assert!(hidden_res.content[0].text.contains("not found"));

    let missing_res =
        dispatch_tool_call(&db, &view_user, "get_issue", json!({ "issue_id": 999_999 }));
    assert!(missing_res.is_error);
    assert_eq!(
        hidden_res.content[0].text,
        format!("Issue #{priv_issue_id} not found")
    );
    assert_eq!(missing_res.content[0].text, "Issue #999999 not found");

    // Updater (< 55 and not reporter) cannot view or update private issue
    let res = dispatch_tool_call(
        &db,
        &updater_user,
        "update_issue",
        json!({
            "issue_id": priv_issue_id,
            "summary": "Hacked private summary"
        }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("not found"));

    // Viewer search_issues does NOT return priv_issue
    let res = dispatch_tool_call(
        &db,
        &view_user,
        "search_issues",
        json!({ "project_id": pub_proj_id }),
    );
    assert!(!res.is_error);
    assert!(!res.content[0].text.contains("Secret private issue"));

    // Developer can get_issue
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "get_issue",
        json!({ "issue_id": priv_issue_id }),
    );
    assert!(!res.is_error);
    assert!(res.content[0].text.contains("Secret private issue"));

    // Assign private issue to updater (handler)
    db.assign_bug(priv_issue_id, dev_user.id, updater_user.id)
        .unwrap();

    // Now updater is handler of private issue, so get_issue succeeds via can_view_bug
    let res = dispatch_tool_call(
        &db,
        &updater_user,
        "get_issue",
        json!({ "issue_id": priv_issue_id }),
    );
    assert!(!res.is_error);
    assert!(res.content[0].text.contains("Secret private issue"));
}

#[tokio::test]
async fn test_mcp_sse_and_messages_e2e() {
    use serde_json::json;

    let db = Db::open_in_memory().unwrap();
    let rep_id = db
        .create_user(
            "mcp_reporter",
            "MCP Reporter",
            "mcprep@test.com",
            "pass",
            25,
            true,
            false,
        )
        .unwrap();

    let (token_id, raw_token) = db.create_api_token(rep_id, "MCP Test Token").unwrap();
    let app = build_router(db.clone());

    // 1. Unauthenticated GET /mcp/sse returns 401
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/mcp/sse")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // 2. Query parameter token is rejected by default for security (returns 401)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/mcp/sse?token={}", raw_token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // 3. Valid token in Authorization: Bearer connects and returns SSE endpoint event
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/mcp/sse")
                .header("authorization", format!("Bearer {}", raw_token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers().get("content-type").unwrap(),
        "text/event-stream"
    );

    use http_body_util::BodyExt;
    let mut body = res.into_body();
    let frame = body.frame().await.unwrap().unwrap();
    let data = frame.into_data().unwrap();
    let sse_text = String::from_utf8_lossy(&data);
    assert!(sse_text.contains("event: endpoint"));
    assert!(sse_text.contains("/mcp/messages?session_id="));

    // Extract session_id from SSE stream output
    let session_prefix = "/mcp/messages?session_id=";
    let start_idx = sse_text.find(session_prefix).unwrap() + session_prefix.len();
    let end_idx = sse_text[start_idx..]
        .find(|c: char| c.is_whitespace() || c == '\n' || c == '\r')
        .map(|offset| start_idx + offset)
        .unwrap_or(sse_text.len());
    let session_id = &sse_text[start_idx..end_idx];
    assert!(!session_id.is_empty());

    // 4. POST /mcp/messages with bogus session_id returns 404
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp/messages?session_id=invalid-session")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 5. POST initialize -> returns 202 Accepted, and response is delivered via SSE stream
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/mcp/messages?session_id={}", session_id))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": {
                            "protocolVersion": "2024-11-05",
                            "capabilities": {},
                            "clientInfo": { "name": "test-client", "version": "1.0" }
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::ACCEPTED);

    // Verify SSE stream received the message event!
    let frame2 = body.frame().await.unwrap().unwrap();
    let data2 = frame2.into_data().unwrap();
    let sse_msg = String::from_utf8_lossy(&data2);
    assert!(sse_msg.contains("event: message"));
    assert!(sse_msg.contains(r#""protocolVersion":"2024-11-05""#));
    assert!(sse_msg.contains("rust-mantis-bt"));
    assert!(sse_msg.contains(&format!(r#""version":"{}""#, env!("CARGO_PKG_VERSION"))));

    // 6. POST tools/list
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/mcp/messages?session_id={}", session_id))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "tools/list"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::ACCEPTED);

    let frame3 = body.frame().await.unwrap().unwrap();
    let data3 = frame3.into_data().unwrap();
    let sse_tools = String::from_utf8_lossy(&data3);
    assert!(sse_tools.contains("event: message"));
    assert!(sse_tools.contains("whoami"));
    assert!(sse_tools.contains("create_issue"));

    // 7. POST tools/call for whoami
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/mcp/messages?session_id={}", session_id))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 3,
                        "method": "tools/call",
                        "params": {
                            "name": "whoami",
                            "arguments": {}
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::ACCEPTED);

    let frame4 = body.frame().await.unwrap().unwrap();
    let data4 = frame4.into_data().unwrap();
    let sse_call = String::from_utf8_lossy(&data4);
    assert!(sse_call.contains("event: message"));
    assert!(sse_call.contains("mcp_reporter"));

    // 8. Test dynamic token revocation on open session
    // Revoke the token in DB
    assert!(db.revoke_api_token(token_id, rep_id).unwrap());
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/mcp/messages?session_id={}", session_id))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 4,
                        "method": "ping"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 9. Header Authorization: Bearer creates another working session
    let (_tok2_id, raw_tok2) = db.create_api_token(rep_id, "Bearer Token").unwrap();
    let res2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/mcp/sse")
                .header("authorization", format!("Bearer {}", raw_tok2))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res2.status(), StatusCode::OK);

    // 10. Drop guard: dropping the SSE stream cleans up the session
    let mut body2 = res2.into_body();
    let frame_end = body2.frame().await.unwrap().unwrap();
    let end_data = frame_end.into_data().unwrap();
    let sse_end_text = String::from_utf8_lossy(&end_data);
    let s_prefix = "/mcp/messages?session_id=";
    let s_start = sse_end_text.find(s_prefix).unwrap() + s_prefix.len();
    let s_end = sse_end_text[s_start..]
        .find(|c: char| c.is_whitespace() || c == '\n' || c == '\r')
        .map(|offset| s_start + offset)
        .unwrap_or(sse_end_text.len());
    let session2_id = sse_end_text[s_start..s_end].to_string();

    // Drop the body stream
    drop(body2);
    // Allow spawned background task to run cleanup
    tokio::time::sleep(tokio::time::Duration::from_millis(20)).await;

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/mcp/messages?session_id={}", session2_id))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 11. Dev flag MANTIS_ALLOW_QUERY_TOKEN allows ?token= when explicitly enabled
    std::env::set_var("MANTIS_ALLOW_QUERY_TOKEN", "1");
    let res_dev = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/mcp/sse?token={}", raw_tok2))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_dev.status(), StatusCode::OK);
    std::env::remove_var("MANTIS_ALLOW_QUERY_TOKEN");

    // 12. Read-only RSS tokens are rejected on /mcp/sse (header & query) and cannot access /mcp/messages
    let (_rss_id, rss_tok) = db
        .create_api_token_with_scope(rep_id, "mcp_rss_blocked", "rss")
        .unwrap();
    let res_rss_sse = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/mcp/sse")
                .header("authorization", format!("Bearer {}", rss_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_rss_sse.status(), StatusCode::UNAUTHORIZED);

    std::env::set_var("MANTIS_ALLOW_QUERY_TOKEN", "1");
    let res_rss_sse_query = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/mcp/sse?token={}", rss_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    std::env::remove_var("MANTIS_ALLOW_QUERY_TOKEN");
    assert_eq!(res_rss_sse_query.status(), StatusCode::UNAUTHORIZED);

    let res_rss_msg = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp/messages?session_id=nonexistent")
                .header("authorization", format!("Bearer {}", rss_tok))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_rss_msg.status(), StatusCode::NOT_FOUND);
}

#[test]
fn test_mcp_mentions_on_create_issue_and_add_note() {
    use rust_mantis_bt::mcp::tools::dispatch_tool_call;
    use serde_json::json;

    let db = Db::open_in_memory().unwrap();
    let actor_id = db
        .create_user(
            "mcp_actor",
            "Actor",
            "actor@test.com",
            "pw",
            55,
            true,
            false,
        )
        .unwrap();
    let actor = db.get_user_by_id(actor_id).unwrap().unwrap();
    let _dev_id = db
        .create_user("mcp_dev", "Dev", "dev@test.com", "pw", 55, true, false)
        .unwrap();
    let _rep_id = db
        .create_user("mcp_rep", "Rep", "rep@test.com", "pw", 25, true, false)
        .unwrap();

    let proj_id = db
        .create_project("McpMentionProj", 10, 10, "", true)
        .unwrap();
    let cat_id = db.add_category(proj_id, "General", 0).unwrap();
    db.flush_email_queue().unwrap();

    // 1. create_issue with @mcp_dev and @mcp_rep
    let res = dispatch_tool_call(
        &db,
        &actor,
        "create_issue",
        json!({
            "project_id": proj_id,
            "category_id": cat_id,
            "summary": "MCP mention issue",
            "description": "Please inspect @mcp_dev and @mcp_rep"
        }),
    );
    assert!(!res.is_error);
    let parsed: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let issue_id = parsed["issue_id"].as_i64().unwrap();

    let emails = db.list_queued_emails().unwrap();
    assert!(emails
        .iter()
        .any(|e| e.email == "dev@test.com" && e.subject.contains("Mentioned by mcp_actor")));
    assert!(emails
        .iter()
        .any(|e| e.email == "rep@test.com" && e.subject.contains("Mentioned by mcp_actor")));

    // 2. add_issue_note (private) mentions @mcp_dev and @mcp_rep -> only @mcp_dev (55+) notified
    db.flush_email_queue().unwrap();
    let res = dispatch_tool_call(
        &db,
        &actor,
        "add_issue_note",
        json!({
            "issue_id": issue_id,
            "text": "Private check @mcp_dev and @mcp_rep",
            "view_state": 50
        }),
    );
    assert!(!res.is_error);
    let note_emails = db.list_queued_emails().unwrap();
    let dev_note_emails: Vec<_> = note_emails
        .iter()
        .filter(|e| e.email == "dev@test.com")
        .collect();
    assert_eq!(dev_note_emails.len(), 1);
    assert!(dev_note_emails[0]
        .subject
        .contains("Mentioned by mcp_actor"));
    assert!(
        !note_emails.iter().any(|e| e.email == "rep@test.com"),
        "Reporter must not receive private note mention email"
    );

    // 3. add_issue_note clamps u32-overflowing time_tracking to MAX_TIME_TRACKING_MINUTES (100_000)
    let res_overflow = dispatch_tool_call(
        &db,
        &actor,
        "add_issue_note",
        json!({
            "issue_id": issue_id,
            "text": "Overflow time test",
            "time_tracking": 4_294_967_356i64
        }),
    );
    assert!(!res_overflow.is_error);
    let notes = db.list_bugnotes(issue_id, 55).unwrap();
    let overflow_note = notes
        .iter()
        .find(|n| n.note == "Overflow time test")
        .unwrap();
    assert_eq!(
        overflow_note.time_tracking,
        rust_mantis_bt::models::MAX_TIME_TRACKING_MINUTES
    );
}

#[test]
fn test_mcp_get_issue_enrichments_and_permissions() {
    use rust_mantis_bt::mcp::tools::dispatch_tool_call;
    use serde_json::json;

    let db = Db::open_in_memory().unwrap();
    let dev_id = db
        .create_user("dev_enrich", "Dev", "dev@e.com", "pw", 55, true, false)
        .unwrap();
    let dev_user = db.get_user_by_id(dev_id).unwrap().unwrap();
    let view_id = db
        .create_user("view_enrich", "Viewer", "view@e.com", "pw", 10, true, false)
        .unwrap();
    let view_user = db.get_user_by_id(view_id).unwrap().unwrap();

    let proj_id = db
        .create_project("EnrichProj", 10, 10, "Desc", true)
        .unwrap();
    let cat_id = db.add_category(proj_id, "General", 0).unwrap();

    let issue_id = db
        .create_bug(
            proj_id,
            dev_id,
            cat_id,
            "Main issue",
            "Detailed desc",
            "Step 1",
            "Extra info",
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
    let public_target_id = db
        .create_bug(
            proj_id,
            dev_id,
            cat_id,
            "Public target",
            "Target desc",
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
    let private_target_id = db
        .create_bug(
            proj_id,
            dev_id,
            cat_id,
            "Private target",
            "Secret target",
            "",
            "",
            30,
            50,
            10,
            "",
            "",
            "",
            "",
            50,
        )
        .unwrap();

    // Tag
    let tag_id = db.create_tag(dev_id, "backend", "Backend issues").unwrap();
    db.attach_tag_to_bug(issue_id, tag_id, dev_id).unwrap();

    // Relationships (one to public issue, one to private issue)
    db.add_bug_relationship(issue_id, public_target_id, 3)
        .unwrap();
    db.add_bug_relationship(issue_id, private_target_id, 0)
        .unwrap();

    // Custom fields (one readable by Viewer, one restricted to Developer 55+)
    let public_cf_id = db
        .create_custom_field_full(
            "Browser", 0, "", "", "", 10, 25, 0, 0, false, false, true, true, false, false, false,
            false,
        )
        .unwrap();
    let dev_cf_id = db
        .create_custom_field_full(
            "InternalRootCause",
            0,
            "",
            "",
            "",
            55,
            55,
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
    db.link_custom_field_to_project(public_cf_id, proj_id, 1)
        .unwrap();
    db.link_custom_field_to_project(dev_cf_id, proj_id, 2)
        .unwrap();
    db.set_custom_field_value(public_cf_id, issue_id, dev_id, "Firefox")
        .unwrap();
    db.set_custom_field_value(dev_cf_id, issue_id, dev_id, "Race condition")
        .unwrap();

    // Attachment (stored as DB blob when upload_dir is empty)
    let file_id = db
        .add_bug_file(
            issue_id,
            dev_id,
            "trace.log",
            "text/plain",
            b"panic at line 42".to_vec(),
            "",
        )
        .unwrap();

    // Developer sees all backward-compatible fields + all enrichments
    let dev_res = dispatch_tool_call(&db, &dev_user, "get_issue", json!({ "issue_id": issue_id }));
    assert!(!dev_res.is_error);
    let dev_json: serde_json::Value = serde_json::from_str(&dev_res.content[0].text).unwrap();

    assert_eq!(dev_json["id"], issue_id);
    assert_eq!(dev_json["summary"], "Main issue");
    assert_eq!(dev_json["description"], "Detailed desc");
    assert_eq!(dev_json["steps_to_reproduce"], "Step 1");
    assert_eq!(dev_json["additional_information"], "Extra info");
    assert!(dev_json["notes"].is_array());

    assert_eq!(dev_json["tags"].as_array().unwrap().len(), 1);
    assert_eq!(dev_json["tags"][0]["id"], tag_id);
    assert_eq!(dev_json["tags"][0]["name"], "backend");

    assert_eq!(dev_json["relationships"].as_array().unwrap().len(), 2);
    assert_eq!(
        dev_json["relationships"][0]["destination_bug_id"],
        public_target_id
    );
    assert_eq!(dev_json["relationships"][0]["relationship_type"], 3);
    assert_eq!(
        dev_json["relationships"][0]["relationship_type_name"],
        "blocks"
    );

    assert_eq!(dev_json["custom_fields"].as_array().unwrap().len(), 2);
    assert_eq!(dev_json["custom_fields"][0]["field_name"], "Browser");
    assert_eq!(dev_json["custom_fields"][0]["value"], "Firefox");
    assert_eq!(
        dev_json["custom_fields"][1]["field_name"],
        "InternalRootCause"
    );
    assert_eq!(dev_json["custom_fields"][1]["value"], "Race condition");

    assert_eq!(dev_json["attachments"].as_array().unwrap().len(), 1);
    let att = &dev_json["attachments"][0];
    let mut att_keys: Vec<&str> = att
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    att_keys.sort();
    assert_eq!(att_keys, vec!["date_added", "download_url", "filename"]);
    assert_eq!(att["filename"], "trace.log");
    assert_eq!(
        att["download_url"],
        format!(
            "{}/api/rest/issues/{issue_id}/files/{file_id}?format=raw",
            db.base_url().trim_end_matches('/')
        )
    );
    assert!(att["date_added"].is_i64());

    // Viewer sees public tag, public attachment, ONLY public relationship, and ONLY access_level_r<=10 CF
    let view_res = dispatch_tool_call(
        &db,
        &view_user,
        "get_issue",
        json!({ "issue_id": issue_id }),
    );
    assert!(!view_res.is_error);
    let view_json: serde_json::Value = serde_json::from_str(&view_res.content[0].text).unwrap();

    assert_eq!(view_json["tags"].as_array().unwrap().len(), 1);
    assert_eq!(view_json["relationships"].as_array().unwrap().len(), 1);
    assert_eq!(
        view_json["relationships"][0]["destination_bug_id"],
        public_target_id
    );
    assert_eq!(view_json["custom_fields"].as_array().unwrap().len(), 1);
    assert_eq!(view_json["custom_fields"][0]["field_name"], "Browser");
    assert_eq!(view_json["attachments"].as_array().unwrap().len(), 1);

    // get_issue rejects 0 or negative issue_id consistently with other tools
    for bad_id in [0, -5] {
        let res = dispatch_tool_call(&db, &dev_user, "get_issue", json!({ "issue_id": bad_id }));
        assert!(res.is_error);
        assert!(res.content[0].text.contains("must be greater than 0"));
    }
}

#[test]
fn test_mcp_tag_tools_and_permissions() {
    use rust_mantis_bt::mcp::tools::dispatch_tool_call;
    use serde_json::json;

    let db = Db::open_in_memory().unwrap();
    let dev_id = db
        .create_user("tag_dev", "Dev", "d@t.com", "pw", 55, true, false)
        .unwrap();
    let dev_user = db.get_user_by_id(dev_id).unwrap().unwrap();
    let rep1_id = db
        .create_user("tag_rep1", "Rep1", "r1@t.com", "pw", 25, true, false)
        .unwrap();
    let rep1_user = db.get_user_by_id(rep1_id).unwrap().unwrap();
    let rep2_id = db
        .create_user("tag_rep2", "Rep2", "r2@t.com", "pw", 25, true, false)
        .unwrap();
    let rep2_user = db.get_user_by_id(rep2_id).unwrap().unwrap();
    let view_id = db
        .create_user("tag_view", "View", "v@t.com", "pw", 10, true, false)
        .unwrap();
    let view_user = db.get_user_by_id(view_id).unwrap().unwrap();

    let proj_id = db.create_project("TagProj", 10, 10, "", true).unwrap();
    let cat_id = db.add_category(proj_id, "General", 0).unwrap();
    let issue_id = db
        .create_bug(
            proj_id,
            rep1_id,
            cat_id,
            "Tagged bug",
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
    let priv_issue_id = db
        .create_bug(
            proj_id,
            dev_id,
            cat_id,
            "Private bug",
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
            50,
        )
        .unwrap();

    // Validation checks on attach_issue_tag
    let res = dispatch_tool_call(
        &db,
        &rep1_user,
        "attach_issue_tag",
        json!({ "issue_id": issue_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Must provide either"));

    let res = dispatch_tool_call(
        &db,
        &rep1_user,
        "attach_issue_tag",
        json!({ "issue_id": issue_id, "tag_id": 1, "tag_name": "foo" }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("not both"));

    let res = dispatch_tool_call(
        &db,
        &rep1_user,
        "attach_issue_tag",
        json!({ "issue_id": issue_id, "tag_name": "bad,tag" }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("commas"));

    let res = dispatch_tool_call(
        &db,
        &rep1_user,
        "attach_issue_tag",
        json!({ "issue_id": issue_id, "tag_id": 9999 }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("not found"));

    // Viewer cannot attach tag
    let res = dispatch_tool_call(
        &db,
        &view_user,
        "attach_issue_tag",
        json!({ "issue_id": issue_id, "tag_name": "viewer-tag" }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // Reporter cannot attach tag to private issue they did not report (uniform not found)
    let res = dispatch_tool_call(
        &db,
        &rep1_user,
        "attach_issue_tag",
        json!({ "issue_id": priv_issue_id, "tag_name": "secret-tag" }),
    );
    assert!(res.is_error);
    assert_eq!(
        res.content[0].text,
        format!("Issue #{priv_issue_id} not found")
    );

    // Reporter attaches by tag_name (creates tag and attaches)
    let res = dispatch_tool_call(
        &db,
        &rep1_user,
        "attach_issue_tag",
        json!({ "issue_id": issue_id, "tag_name": "regression" }),
    );
    assert!(!res.is_error);
    let attach_json: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let tag1_id = attach_json["tag_id"].as_i64().unwrap();
    assert_eq!(attach_json["tag_name"], "regression");
    assert_eq!(attach_json["attached"], true);

    // Developer creates second tag and attaches by tag_id
    let tag2_id = db.create_tag(dev_id, "urgent-fix", "Urgent").unwrap();
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "attach_issue_tag",
        json!({ "issue_id": issue_id, "tag_id": tag2_id }),
    );
    assert!(!res.is_error);

    // list_tags returns both with issue_count = 1
    let list_res = dispatch_tool_call(&db, &view_user, "list_tags", json!({}));
    assert!(!list_res.is_error);
    let list_json: serde_json::Value = serde_json::from_str(&list_res.content[0].text).unwrap();
    let tags_arr = list_json["tags"].as_array().unwrap();
    assert_eq!(tags_arr.len(), 2);
    assert!(tags_arr
        .iter()
        .any(|t| t["name"] == "regression" && t["issue_count"] == 1));
    assert!(tags_arr
        .iter()
        .any(|t| t["name"] == "urgent-fix" && t["issue_count"] == 1));

    // search_issues by tag_id
    let search_res = dispatch_tool_call(
        &db,
        &view_user,
        "search_issues",
        json!({ "project_id": proj_id, "tag_id": tag1_id }),
    );
    assert!(!search_res.is_error);
    let search_json: serde_json::Value = serde_json::from_str(&search_res.content[0].text).unwrap();
    assert_eq!(search_json["total"], 1);
    assert_eq!(search_json["issues"][0]["id"], issue_id);

    // detach_issue_tag permissions:
    // rep2 cannot detach tag attached by rep1
    let res = dispatch_tool_call(
        &db,
        &rep2_user,
        "detach_issue_tag",
        json!({ "issue_id": issue_id, "tag_id": tag1_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Developer (55)"));

    // rep1 CAN detach tag attached by rep1
    let res = dispatch_tool_call(
        &db,
        &rep1_user,
        "detach_issue_tag",
        json!({ "issue_id": issue_id, "tag_id": tag1_id }),
    );
    assert!(!res.is_error);

    // Detaching again returns not attached error
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "detach_issue_tag",
        json!({ "issue_id": issue_id, "tag_id": tag1_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("not attached"));

    // Developer can detach any tag
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "detach_issue_tag",
        json!({ "issue_id": issue_id, "tag_id": tag2_id }),
    );
    assert!(!res.is_error);
    assert!(db.list_bug_tags(issue_id).unwrap().is_empty());
}

#[test]
fn test_mcp_relationship_tools_and_permissions() {
    use rust_mantis_bt::mcp::tools::dispatch_tool_call;
    use serde_json::json;

    let db = Db::open_in_memory().unwrap();
    let dev_id = db
        .create_user("rel_dev", "Dev", "d@r.com", "pw", 55, true, false)
        .unwrap();
    let dev_user = db.get_user_by_id(dev_id).unwrap().unwrap();
    let updater_id = db
        .create_user("rel_upd", "Upd", "u@r.com", "pw", 40, true, false)
        .unwrap();
    let updater_user = db.get_user_by_id(updater_id).unwrap().unwrap();

    let pub_proj = db.create_project("RelPub", 10, 10, "", true).unwrap();
    let pub_cat = db.add_category(pub_proj, "General", 0).unwrap();
    let priv_proj = db.create_project("RelPriv", 10, 50, "", true).unwrap();
    let priv_cat = db.add_category(priv_proj, "Secret", 0).unwrap();
    let admin_id = 1;

    let bug_a = db
        .create_bug(
            pub_proj, dev_id, pub_cat, "Bug A", "Desc", "", "", 30, 50, 10, "", "", "", "", 10,
        )
        .unwrap();
    let bug_b = db
        .create_bug(
            pub_proj, dev_id, pub_cat, "Bug B", "Desc", "", "", 30, 50, 10, "", "", "", "", 10,
        )
        .unwrap();
    let bug_priv = db
        .create_bug(
            priv_proj, admin_id, priv_cat, "Priv Bug", "Desc", "", "", 30, 50, 10, "", "", "", "",
            10,
        )
        .unwrap();

    // Updater (40 < 55) cannot add relationship
    let res = dispatch_tool_call(
        &db,
        &updater_user,
        "add_issue_relationship",
        json!({ "issue_id": bug_a, "target_issue_id": bug_b, "relationship_type": 3 }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // Validation: self-relationship & invalid type
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "add_issue_relationship",
        json!({ "issue_id": bug_a, "target_issue_id": bug_a, "relationship_type": 0 }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("itself"));

    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "add_issue_relationship",
        json!({ "issue_id": bug_a, "target_issue_id": bug_b, "relationship_type": 99 }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("between 0 and 6"));

    // Developer without access to private target project gets uniform not found for bug_priv
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "add_issue_relationship",
        json!({ "issue_id": bug_a, "target_issue_id": bug_priv, "relationship_type": 0 }),
    );
    assert!(res.is_error);
    assert_eq!(
        res.content[0].text,
        format!("Target issue #{bug_priv} not found")
    );

    // Developer adds valid relationship
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "add_issue_relationship",
        json!({ "issue_id": bug_a, "target_issue_id": bug_b, "relationship_type": 3 }),
    );
    assert!(!res.is_error);
    let created: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let rel_id = created["relationship_id"].as_i64().unwrap();
    assert_eq!(created["relationship_type_name"], "blocks");
    assert_eq!(created["created"], true);

    // Duplicate relationship rejected
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "add_issue_relationship",
        json!({ "issue_id": bug_a, "target_issue_id": bug_b, "relationship_type": 3 }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("already exists"));

    // Updater cannot delete relationship
    let res = dispatch_tool_call(
        &db,
        &updater_user,
        "delete_issue_relationship",
        json!({ "relationship_id": rel_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // Developer deletes relationship
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "delete_issue_relationship",
        json!({ "relationship_id": rel_id }),
    );
    assert!(!res.is_error);
    let del_json: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    assert_eq!(del_json["deleted"], true);
    assert!(db.list_bug_relationships(bug_a).unwrap().is_empty());

    // Deleting again returns not found
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "delete_issue_relationship",
        json!({ "relationship_id": rel_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("not found"));
}

#[test]
fn test_mcp_filter_tools_and_permissions() {
    use rust_mantis_bt::mcp::tools::dispatch_tool_call;
    use rust_mantis_bt::models::BugFilter;
    use serde_json::json;

    let db = Db::open_in_memory().unwrap();
    let admin = db.get_user_by_id(1).unwrap().unwrap();
    let mgr_id = db
        .create_user("flt_mgr", "Mgr", "m@f.com", "pw", 70, true, false)
        .unwrap();
    let mgr_user = db.get_user_by_id(mgr_id).unwrap().unwrap();
    let rep_id = db
        .create_user("flt_rep", "Rep", "r@f.com", "pw", 25, true, false)
        .unwrap();
    let rep_user = db.get_user_by_id(rep_id).unwrap().unwrap();
    let rep2_id = db
        .create_user("flt_rep2", "Rep2", "r2@f.com", "pw", 25, true, false)
        .unwrap();
    let rep2_user = db.get_user_by_id(rep2_id).unwrap().unwrap();
    let view_id = db
        .create_user("flt_view", "View", "v@f.com", "pw", 10, true, false)
        .unwrap();
    let view_user = db.get_user_by_id(view_id).unwrap().unwrap();

    let proj_id = db.create_project("FilterProj", 10, 10, "", true).unwrap();
    let cat_id = db.add_category(proj_id, "General", 0).unwrap();
    let priv_proj_id = db
        .create_project("FilterPrivProj", 10, 50, "", true)
        .unwrap();

    let b1 = db
        .create_bug(
            proj_id,
            rep_id,
            cat_id,
            "Alpha crash",
            "Desc",
            "",
            "",
            50,
            70,
            10,
            "",
            "",
            "",
            "",
            10,
        )
        .unwrap();
    let _b2 = db
        .create_bug(
            proj_id,
            rep_id,
            cat_id,
            "Beta minor",
            "Desc",
            "",
            "",
            20,
            50,
            10,
            "",
            "",
            "",
            "",
            10,
        )
        .unwrap();

    // Validation & permission checks on save_filter
    let res = dispatch_tool_call(
        &db,
        &view_user,
        "save_filter",
        json!({ "name": "ViewerFilter", "project_id": proj_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Reporter (25)"));

    let res = dispatch_tool_call(&db, &rep_user, "save_filter", json!({ "name": "   " }));
    assert!(res.is_error);
    assert!(res.content[0].text.contains("cannot be empty"));

    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "save_filter",
        json!({ "name": "PubAttempt", "project_id": proj_id, "is_public": true }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Manager (70)"));

    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "save_filter",
        json!({ "name": "BadSort", "project_id": proj_id, "sort": "invalid_col" }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Invalid sort key"));

    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "save_filter",
        json!({ "name": "BadDir", "project_id": proj_id, "dir": "sideways" }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("'asc' or 'desc'"));

    // Reporter saves private filter
    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "save_filter",
        json!({
            "name": "High Severity",
            "project_id": proj_id,
            "severity": 70,
            "sort": "id",
            "dir": "asc"
        }),
    );
    assert!(!res.is_error);
    let priv_flt: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let priv_flt_id = priv_flt["filter_id"].as_i64().unwrap();

    // Manager saves public filter
    let res = dispatch_tool_call(
        &db,
        &mgr_user,
        "save_filter",
        json!({
            "name": "All Public",
            "project_id": proj_id,
            "is_public": true,
            "statuses": [10, 50]
        }),
    );
    assert!(!res.is_error);
    let pub_flt: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let pub_flt_id = pub_flt["filter_id"].as_i64().unwrap();

    // Seed a public filter on private project (should not be visible/runnable by rep_user)
    let priv_proj_flt_id = db
        .save_filter(
            admin.id,
            priv_proj_id,
            true,
            "Secret Proj Filter",
            &BugFilter {
                project_id: Some(priv_proj_id),
                ..Default::default()
            },
        )
        .unwrap();

    // list_filters: rep2 sees public filter on proj_id, NOT rep1's private filter, NOT priv_proj filter
    let res = dispatch_tool_call(
        &db,
        &rep2_user,
        "list_filters",
        json!({ "project_id": proj_id }),
    );
    assert!(!res.is_error);
    let list_json: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let filters = list_json["filters"].as_array().unwrap();
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0]["id"], pub_flt_id);

    // rep1 sees both their private filter and the public filter
    let res = dispatch_tool_call(&db, &rep_user, "list_filters", json!({}));
    assert!(!res.is_error);
    let rep_list: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    assert_eq!(rep_list["filters"].as_array().unwrap().len(), 2);

    // run_filter: rep2 cannot run rep1's private filter
    let res = dispatch_tool_call(
        &db,
        &rep2_user,
        "run_filter",
        json!({ "filter_id": priv_flt_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // rep1 cannot run filter on inaccessible private project
    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "run_filter",
        json!({ "filter_id": priv_proj_flt_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // rep1 runs own private filter -> returns only Alpha crash (b1)
    let res = dispatch_tool_call(
        &db,
        &rep_user,
        "run_filter",
        json!({ "filter_id": priv_flt_id }),
    );
    assert!(!res.is_error);
    let run_json: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    assert_eq!(run_json["total"], 1);
    assert_eq!(run_json["issues"][0]["id"], b1);

    // Huge page values saturate cleanly instead of overflowing/panicking
    let huge_search = dispatch_tool_call(
        &db,
        &rep_user,
        "search_issues",
        json!({ "project_id": proj_id, "page": u64::MAX, "limit": 25 }),
    );
    assert!(!huge_search.is_error);
    let huge_search_json: serde_json::Value =
        serde_json::from_str(&huge_search.content[0].text).unwrap();
    assert_eq!(huge_search_json["issues"].as_array().unwrap().len(), 0);

    let huge_filter = dispatch_tool_call(
        &db,
        &rep_user,
        "run_filter",
        json!({ "filter_id": priv_flt_id, "page": u64::MAX, "limit": 25 }),
    );
    assert!(!huge_filter.is_error);
    let huge_filter_json: serde_json::Value =
        serde_json::from_str(&huge_filter.content[0].text).unwrap();
    assert_eq!(huge_filter_json["issues"].as_array().unwrap().len(), 0);

    // Invalid pagination values (0, negative, non-integer) are rejected cleanly
    for (bad_args, expected_err) in [
        (
            json!({ "project_id": proj_id, "limit": 0 }),
            "Parameter 'limit' must be a positive integer",
        ),
        (
            json!({ "project_id": proj_id, "limit": -1 }),
            "Parameter 'limit' must be a positive integer",
        ),
        (
            json!({ "project_id": proj_id, "page": 0 }),
            "Parameter 'page' must be a positive integer",
        ),
        (
            json!({ "project_id": proj_id, "page": "abc" }),
            "Parameter 'page' must be a positive integer",
        ),
    ] {
        let res = dispatch_tool_call(&db, &rep_user, "search_issues", bad_args);
        assert!(res.is_error);
        assert_eq!(res.content[0].text, expected_err);
    }
    for (bad_args, expected_err) in [
        (
            json!({ "filter_id": priv_flt_id, "limit": 0 }),
            "Parameter 'limit' must be a positive integer",
        ),
        (
            json!({ "filter_id": priv_flt_id, "limit": -1 }),
            "Parameter 'limit' must be a positive integer",
        ),
        (
            json!({ "filter_id": priv_flt_id, "page": 0 }),
            "Parameter 'page' must be a positive integer",
        ),
        (
            json!({ "filter_id": priv_flt_id, "page": "abc" }),
            "Parameter 'page' must be a positive integer",
        ),
    ] {
        let res = dispatch_tool_call(&db, &rep_user, "run_filter", bad_args);
        assert!(res.is_error);
        assert_eq!(res.content[0].text, expected_err);
    }

    // delete_filter permissions:
    // Manager cannot delete rep1's private filter
    let res = dispatch_tool_call(
        &db,
        &mgr_user,
        "delete_filter",
        json!({ "filter_id": priv_flt_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // rep2 cannot delete manager's public filter
    let res = dispatch_tool_call(
        &db,
        &rep2_user,
        "delete_filter",
        json!({ "filter_id": pub_flt_id }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("Permission Denied"));

    // Admin can delete rep1's private filter; Manager can delete public filter
    let res = dispatch_tool_call(
        &db,
        &admin,
        "delete_filter",
        json!({ "filter_id": priv_flt_id }),
    );
    assert!(!res.is_error);
    assert!(db.get_filter(priv_flt_id).unwrap().is_none());

    let res = dispatch_tool_call(
        &db,
        &mgr_user,
        "delete_filter",
        json!({ "filter_id": pub_flt_id }),
    );
    assert!(!res.is_error);
    assert!(db.get_filter(pub_flt_id).unwrap().is_none());
}

#[test]
fn test_mcp_attachment_metadata_tools_and_permissions() {
    use rust_mantis_bt::mcp::tools::dispatch_tool_call;
    use serde_json::json;

    let db = Db::open_in_memory().unwrap();
    let dev_id = db
        .create_user("att_dev", "Dev", "d@a.com", "pw", 55, true, false)
        .unwrap();
    let dev_user = db.get_user_by_id(dev_id).unwrap().unwrap();
    let view_id = db
        .create_user("att_view", "View", "v@a.com", "pw", 10, true, false)
        .unwrap();
    let view_user = db.get_user_by_id(view_id).unwrap().unwrap();

    let proj_id = db.create_project("AttachProj", 10, 10, "", true).unwrap();
    let cat_id = db.add_category(proj_id, "General", 0).unwrap();

    let pub_bug = db
        .create_bug(
            proj_id, dev_id, cat_id, "Pub bug", "Desc", "", "", 30, 50, 10, "", "", "", "", 10,
        )
        .unwrap();
    let priv_bug = db
        .create_bug(
            proj_id, dev_id, cat_id, "Priv bug", "Desc", "", "", 30, 50, 10, "", "", "", "", 50,
        )
        .unwrap();

    let pub_file_id = db
        .add_bug_file(
            pub_bug,
            dev_id,
            "screenshot.png",
            "image/png",
            vec![1, 2, 3, 4],
            "",
        )
        .unwrap();
    let priv_file_id = db
        .add_bug_file(
            priv_bug,
            dev_id,
            "secret.txt",
            "text/plain",
            b"confidential".to_vec(),
            "",
        )
        .unwrap();

    let base_url = db.base_url().trim_end_matches('/');
    let expected_pub_url =
        format!("{base_url}/api/rest/issues/{pub_bug}/files/{pub_file_id}?format=raw");

    // Viewer can list & inspect attachment metadata on public issue
    let res = dispatch_tool_call(
        &db,
        &view_user,
        "list_issue_attachments",
        json!({ "issue_id": pub_bug }),
    );
    assert!(!res.is_error);
    let list_json: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let atts = list_json["attachments"].as_array().unwrap();
    assert_eq!(atts.len(), 1);
    let full_meta_keys = vec![
        "date_added",
        "description",
        "download_url",
        "file_type",
        "filename",
        "filesize",
        "id",
        "issue_id",
        "title",
        "user_id",
    ];
    let mut list_keys: Vec<&str> = atts[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    list_keys.sort();
    assert_eq!(list_keys, full_meta_keys);
    assert_eq!(atts[0]["id"], pub_file_id);
    assert_eq!(atts[0]["filename"], "screenshot.png");
    assert_eq!(atts[0]["filesize"], 4);
    assert_eq!(atts[0]["file_type"], "image/png");
    assert_eq!(atts[0]["download_url"], expected_pub_url);
    assert!(atts[0].get("content").is_none());
    assert!(atts[0].get("diskfile").is_none());

    let res = dispatch_tool_call(
        &db,
        &view_user,
        "get_attachment_metadata",
        json!({ "attachment_id": pub_file_id }),
    );
    assert!(!res.is_error);
    let meta_json: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let mut meta_keys: Vec<&str> = meta_json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    meta_keys.sort();
    assert_eq!(meta_keys, full_meta_keys);
    assert_eq!(meta_json["id"], pub_file_id);
    assert_eq!(meta_json["issue_id"], pub_bug);
    assert_eq!(meta_json["filename"], "screenshot.png");
    assert_eq!(meta_json["download_url"], expected_pub_url);

    // Viewer gets uniform "not found" on private issue's attachments (prevents ID probing)
    let hidden_list_res = dispatch_tool_call(
        &db,
        &view_user,
        "list_issue_attachments",
        json!({ "issue_id": priv_bug }),
    );
    let missing_list_res = dispatch_tool_call(
        &db,
        &view_user,
        "list_issue_attachments",
        json!({ "issue_id": 999_999 }),
    );
    assert!(hidden_list_res.is_error);
    assert!(missing_list_res.is_error);
    assert_eq!(
        hidden_list_res.content[0].text,
        format!("Issue #{priv_bug} not found")
    );
    assert_eq!(missing_list_res.content[0].text, "Issue #999999 not found");

    let hidden_att_res = dispatch_tool_call(
        &db,
        &view_user,
        "get_attachment_metadata",
        json!({ "attachment_id": priv_file_id }),
    );
    let missing_att_res = dispatch_tool_call(
        &db,
        &view_user,
        "get_attachment_metadata",
        json!({ "attachment_id": 999_999 }),
    );
    assert!(hidden_att_res.is_error);
    assert!(missing_att_res.is_error);
    assert_eq!(
        hidden_att_res.content[0].text,
        format!("Attachment #{priv_file_id} not found")
    );
    assert_eq!(
        missing_att_res.content[0].text,
        "Attachment #999999 not found"
    );

    // Developer can inspect private issue's attachment metadata
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "get_attachment_metadata",
        json!({ "attachment_id": priv_file_id }),
    );
    assert!(!res.is_error);
    let priv_meta: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    assert_eq!(priv_meta["filename"], "secret.txt");
    assert_eq!(priv_meta["filesize"], 12);

    // Validation errors
    let res = dispatch_tool_call(
        &db,
        &dev_user,
        "get_attachment_metadata",
        json!({ "attachment_id": 99999 }),
    );
    assert!(res.is_error);
    assert!(res.content[0].text.contains("not found"));

    let res = dispatch_tool_call(&db, &dev_user, "list_tags", json!(["not", "an", "object"]));
    assert!(res.is_error);
    assert!(res.content[0].text.contains("must be a JSON object"));
}

#[tokio::test]
async fn test_mcp_get_issue_attachment_download_urls() {
    use rust_mantis_bt::mcp::tools::dispatch_tool_call;
    use serde_json::json;

    struct TempDirGuard(std::path::PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let db = Db::open_in_memory().unwrap();
    let dev_id = db
        .create_user("dl_dev", "Dev", "dldev@a.com", "pw", 55, true, false)
        .unwrap();
    let rep_id = db
        .create_user("dl_rep", "Rep", "dlrep@a.com", "pw", 25, true, false)
        .unwrap();
    let dev_user = db.get_user_by_id(dev_id).unwrap().unwrap();
    let rep_user = db.get_user_by_id(rep_id).unwrap().unwrap();

    let (_, dev_token) = db.create_api_token(dev_id, "Dev MCP Token").unwrap();
    let (_, rep_token) = db.create_api_token(rep_id, "Rep MCP Token").unwrap();

    let proj_id = db.create_project("DownloadProj", 10, 10, "", true).unwrap();
    let cat_id = db.add_category(proj_id, "General", 0).unwrap();

    let pub_bug = db
        .create_bug(
            proj_id, dev_id, cat_id, "Pub bug", "Desc", "", "", 30, 50, 10, "", "", "", "", 10,
        )
        .unwrap();
    let priv_bug = db
        .create_bug(
            proj_id, dev_id, cat_id, "Priv bug", "Desc", "", "", 30, 50, 10, "", "", "", "", 50,
        )
        .unwrap();

    let db_bytes = b"\x89PNG\r\n\x1a\n\x00\xffdb-attachment-bytes".to_vec();
    let db_file_id = db
        .add_bug_file(
            pub_bug,
            dev_id,
            "db_image.png",
            "image/png",
            db_bytes.clone(),
            "",
        )
        .unwrap();

    let disk_dir =
        TempDirGuard(std::env::temp_dir().join(format!("mantis_mcp_dl_{}", rand::random::<u64>())));
    let disk_bytes = b"disk-attachment-\x00\xfe\xff-payload\nline2".to_vec();
    let disk_file_id = db
        .add_bug_file(
            pub_bug,
            dev_id,
            "disk_dump.bin",
            "application/octet-stream",
            disk_bytes.clone(),
            disk_dir.0.to_str().unwrap(),
        )
        .unwrap();

    let priv_bytes = b"top-secret-file".to_vec();
    let priv_file_id = db
        .add_bug_file(
            priv_bug,
            dev_id,
            "secret.txt",
            "text/plain",
            priv_bytes.clone(),
            "",
        )
        .unwrap();

    let app = build_router(db.clone());
    let base_url = db.base_url().trim_end_matches('/');

    // 1. Authorized user gets download_url for both DB and disk attachments from get_issue
    let res = dispatch_tool_call(&db, &rep_user, "get_issue", json!({ "issue_id": pub_bug }));
    assert!(!res.is_error);
    let issue_json: serde_json::Value = serde_json::from_str(&res.content[0].text).unwrap();
    let attachments = issue_json["attachments"].as_array().unwrap();
    assert_eq!(attachments.len(), 2);
    for att in attachments {
        let mut keys: Vec<&str> = att
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        assert_eq!(keys, vec!["date_added", "download_url", "filename"]);
        assert!(att["date_added"].is_i64());
    }

    let db_att = attachments
        .iter()
        .find(|a| a["filename"] == "db_image.png")
        .unwrap();
    let disk_att = attachments
        .iter()
        .find(|a| a["filename"] == "disk_dump.bin")
        .unwrap();

    let db_url = db_att["download_url"].as_str().unwrap();
    let disk_url = disk_att["download_url"].as_str().unwrap();
    assert_eq!(
        db_url,
        format!("{base_url}/api/rest/issues/{pub_bug}/files/{db_file_id}?format=raw")
    );
    assert_eq!(
        disk_url,
        format!("{base_url}/api/rest/issues/{pub_bug}/files/{disk_file_id}?format=raw")
    );
    assert!(!db_url.contains(&rep_token));
    assert!(!disk_url.contains(&rep_token));

    // Download DB-stored file through router with Bearer token
    let db_path = db_url.strip_prefix(base_url).unwrap();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(db_path)
                .header("authorization", format!("Bearer {rep_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let fetched_db = axum::body::to_bytes(resp.into_body(), 1024 * 64)
        .await
        .unwrap();
    assert_eq!(fetched_db.as_ref(), db_bytes.as_slice());

    // Download disk-stored file through router with Bearer token
    let disk_path = disk_url.strip_prefix(base_url).unwrap();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(disk_path)
                .header("authorization", format!("Bearer {rep_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let fetched_disk = axum::body::to_bytes(resp.into_body(), 1024 * 64)
        .await
        .unwrap();
    assert_eq!(fetched_disk.as_ref(), disk_bytes.as_slice());

    // 2. Request without Bearer token returns 401 Unauthorized
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(db_path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 3. User without view permission cannot get link from get_issue and cannot download file
    let denied_issue =
        dispatch_tool_call(&db, &rep_user, "get_issue", json!({ "issue_id": priv_bug }));
    assert!(denied_issue.is_error);
    assert_eq!(
        denied_issue.content[0].text,
        format!("Issue #{priv_bug} not found")
    );

    // Developer can get the private issue's download_url and download the file
    let priv_issue_res =
        dispatch_tool_call(&db, &dev_user, "get_issue", json!({ "issue_id": priv_bug }));
    assert!(!priv_issue_res.is_error);
    let priv_issue_json: serde_json::Value =
        serde_json::from_str(&priv_issue_res.content[0].text).unwrap();
    let priv_url = priv_issue_json["attachments"][0]["download_url"]
        .as_str()
        .unwrap();
    assert_eq!(
        priv_url,
        format!("{base_url}/api/rest/issues/{priv_bug}/files/{priv_file_id}?format=raw")
    );
    let priv_path = priv_url.strip_prefix(base_url).unwrap();

    let dev_dl = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(priv_path)
                .header("authorization", format!("Bearer {dev_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dev_dl.status(), StatusCode::OK);
    let fetched_priv = axum::body::to_bytes(dev_dl.into_body(), 1024 * 64)
        .await
        .unwrap();
    assert_eq!(fetched_priv.as_ref(), priv_bytes.as_slice());

    // Unauthorized user attempting to download the private attachment URL directly is rejected
    let rep_dl = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(priv_path)
                .header("authorization", format!("Bearer {rep_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rep_dl.status(), StatusCode::FORBIDDEN);
}
