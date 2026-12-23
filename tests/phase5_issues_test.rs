use axum::body::Body;
use axum::http::{Request, StatusCode};
use rust_mantis_bt::build_router;
use rust_mantis_bt::db::Db;
use rust_mantis_bt::models::{BugFilter, WorkflowThresholds};
use serde_json::{json, Value};
use tower::ServiceExt;

fn encode_base64(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

async fn body_json(res: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), 2 * 1024 * 1024)
        .await
        .expect("read response body");
    serde_json::from_slice(&bytes).expect("parse json response")
}

async fn send_json(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: &str,
    payload: Option<Value>,
) -> axum::response::Response {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {}", token));
    let body = if let Some(val) = payload {
        builder = builder.header("content-type", "application/json");
        Body::from(val.to_string())
    } else {
        Body::empty()
    };
    app.clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap()
}

struct TestUsers {
    admin_tok: String,
    mgr_tok: String,
    dev_id: i64,
    dev_tok: String,
    rep_id: i64,
    rep_tok: String,
    viewer_id: i64,
    viewer_tok: String,
}

fn setup_users(db: &Db) -> TestUsers {
    let (_, admin_tok) = db.create_api_token(1, "admin-tok").unwrap();

    let mgr_id = db
        .create_user(
            "mgr1",
            "Manager",
            "mgr1@test.local",
            "pw1234",
            70,
            true,
            false,
        )
        .unwrap();
    let (_, mgr_tok) = db.create_api_token(mgr_id, "mgr-tok").unwrap();

    let dev_id = db
        .create_user(
            "dev1",
            "Developer",
            "dev1@test.local",
            "pw1234",
            55,
            true,
            false,
        )
        .unwrap();
    let (_, dev_tok) = db.create_api_token(dev_id, "dev-tok").unwrap();

    let rep_id = db
        .create_user(
            "rep1",
            "Reporter",
            "rep1@test.local",
            "pw1234",
            25,
            true,
            false,
        )
        .unwrap();
    let (_, rep_tok) = db.create_api_token(rep_id, "rep-tok").unwrap();

    let viewer_id = db
        .create_user(
            "view1",
            "Viewer",
            "view1@test.local",
            "pw1234",
            10,
            true,
            false,
        )
        .unwrap();
    let (_, viewer_tok) = db.create_api_token(viewer_id, "view-tok").unwrap();

    TestUsers {
        admin_tok,
        mgr_tok,
        dev_id,
        dev_tok,
        rep_id,
        rep_tok,
        viewer_id,
        viewer_tok,
    }
}

#[tokio::test]
async fn test_phase5_create_patch_fields_custom_fields_tags_handler_and_locking() {
    let db = Db::open_in_memory().unwrap();
    let u = setup_users(&db);
    let proj_id = db
        .create_project("Phase5Proj", 10, 10, "REST parity", true)
        .unwrap();
    let cf_req_id = db
        .create_custom_field_full(
            "Environment",
            3, // Enum
            "Dev|Staging|Prod",
            "",
            "",
            10,
            25,
            0,
            0,
            true,  // require_report
            false, // require_update
            true,  // display_report
            true,  // display_update
            false,
            false,
            false,
            false,
        )
        .unwrap();
    db.link_custom_field_to_project(cf_req_id, proj_id, 1)
        .unwrap();

    let cf_dev_only_id = db
        .create_custom_field_full(
            "InternalScore",
            1, // Numeric
            "",
            "",
            "",
            10,
            55, // Developer rw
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
    db.link_custom_field_to_project(cf_dev_only_id, proj_id, 2)
        .unwrap();

    let app = build_router(db.clone());

    // 1. Missing required custom field on create returns 400
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.rep_tok,
        Some(json!({
            "summary": "Missing CF",
            "project": { "id": proj_id }
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 2. Reporter cannot set handler on create (403)
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.rep_tok,
        Some(json!({
            "summary": "Forbidden handler",
            "project": { "id": proj_id },
            "handler": { "id": u.dev_id },
            "custom_fields": [{ "field": { "name": "Environment" }, "value": "Staging" }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 3. Reporter cannot write dev-only custom field on create (403)
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.rep_tok,
        Some(json!({
            "summary": "Forbidden CF",
            "project": { "id": proj_id },
            "custom_fields": [
                { "field": { "id": cf_req_id }, "value": "Staging" },
                { "field": { "id": cf_dev_only_id }, "value": 99 }
            ]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 4. Developer creates issue with handler by name, custom fields, tags, os/platform/build/sticky
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.mgr_tok,
        Some(json!({
            "summary": "Full Phase 5 issue",
            "description": "Initial description",
            "project": { "name": "Phase5Proj" },
            "category": { "name": "General" },
            "handler": { "name": "dev1" },
            "priority": { "name": "urgent" },
            "severity": { "name": "major" },
            "os": "macOS",
            "os_build": "15.2",
            "platform": "arm64",
            "build": "build-42",
            "due_date": 1800000000,
            "sticky": true,
            "custom_fields": [
                { "field": { "name": "Environment" }, "value": "Prod" },
                { "field": { "id": cf_dev_only_id }, "value": 7 }
            ],
            "tags": [{ "name": "api" }, "phase5"]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let created = body_json(res).await;
    let issue = &created["issue"];
    let bug_id = issue["id"].as_i64().unwrap();
    assert_eq!(issue["handler"]["id"], u.dev_id);
    assert_eq!(issue["handler"]["name"], "dev1");
    assert_eq!(issue["status"]["id"], 50); // auto-assigned
    assert_eq!(issue["priority"]["id"], 50);
    assert_eq!(issue["severity"]["id"], 60);
    assert_eq!(issue["os"], "macOS");
    assert_eq!(issue["os_build"], "15.2");
    assert_eq!(issue["platform"], "arm64");
    assert_eq!(issue["build"], "build-42");
    assert_eq!(issue["due_date"], 1800000000);
    assert_eq!(issue["sticky"], true);
    assert_eq!(issue["tags"].as_array().unwrap().len(), 2);
    assert_eq!(issue["custom_fields"][0]["value"], "Prod");
    assert_eq!(issue["custom_fields"][1]["value"], "7");

    // 5. Optimistic locking: stale updated_at returns 409 Conflict
    let updated_at = issue["updated_at"].as_i64().unwrap();
    let res = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/issues/{}", bug_id),
        &u.dev_tok,
        Some(json!({
            "summary": "Stale edit",
            "updated_at": updated_at - 10
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);

    // 6. Invalid custom field enum value on PATCH returns 400
    let res = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/issues/{}", bug_id),
        &u.dev_tok,
        Some(json!({
            "custom_fields": [{ "field": { "id": cf_req_id }, "value": "InvalidEnv" }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 7. PATCH updates custom_fields, tags (replaces), handler unassign, os, and matches updated_at
    let res = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/issues/{}", bug_id),
        &u.dev_tok,
        Some(json!({
            "updated_at": updated_at,
            "handler": { "id": 0 },
            "os": "Linux",
            "custom_fields": [{ "field": { "id": cf_req_id }, "value": "Staging" }],
            "tags": [{ "name": "updated-tag" }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let patched = body_json(res).await;
    let p_issue = &patched["issues"][0];
    assert!(p_issue["handler"].is_null());
    assert_eq!(p_issue["os"], "Linux");
    assert_eq!(p_issue["custom_fields"][0]["value"], "Staging");
    let tags_arr = p_issue["tags"].as_array().unwrap();
    assert_eq!(tags_arr.len(), 1);
    assert_eq!(tags_arr[0]["name"], "updated-tag");
}

#[tokio::test]
async fn test_phase5_filter_id_and_select_queries() {
    let db = Db::open_in_memory().unwrap();
    let u = setup_users(&db);
    let proj_id = db
        .create_project("FilterProj", 10, 10, "Filtering", true)
        .unwrap();

    let b1 = db
        .create_bug(
            proj_id,
            u.rep_id,
            1,
            "Urgent Alpha",
            "desc",
            "",
            "",
            50,
            50,
            70,
            "",
            "",
            "",
            "",
            10,
        )
        .unwrap();
    let _b2 = db
        .create_bug(
            proj_id, u.rep_id, 1, "Low Beta", "desc", "", "", 20, 50, 70, "", "", "", "", 10,
        )
        .unwrap();

    let pub_filter_id = db
        .save_filter(
            u.dev_id,
            proj_id,
            true,
            "Urgent Only",
            &BugFilter {
                project_id: Some(proj_id),
                priority: Some(50),
                ..Default::default()
            },
        )
        .unwrap();
    let priv_filter_id = db
        .save_filter(
            u.dev_id,
            proj_id,
            false,
            "Dev Private Filter",
            &BugFilter {
                project_id: Some(proj_id),
                ..Default::default()
            },
        )
        .unwrap();

    let app = build_router(db);

    // 1. Saved public filter_id + select projection
    let res = send_json(
        &app,
        "GET",
        &format!(
            "/api/rest/issues?filter_id={}&select=id,summary,priority",
            pub_filter_id
        ),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    let issues = body["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0]["id"], b1);
    assert_eq!(issues[0]["summary"], "Urgent Alpha");
    assert_eq!(issues[0]["priority"]["id"], 50);
    let obj = issues[0].as_object().unwrap();
    assert_eq!(obj.len(), 3);
    assert!(!obj.contains_key("description"));

    // 2. Accessing another user's private filter returns 403
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues?filter_id={}", priv_filter_id),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 3. Unknown filter_id returns 404, invalid <= 0 returns 400
    let res = send_json(
        &app,
        "GET",
        "/api/rest/issues?filter_id=99999",
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = send_json(
        &app,
        "GET",
        "/api/rest/issues?filter_id=0",
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 4. select on single issue GET /api/rest/issues/:id
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}?select=id,summary", b1),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let single = body_json(res).await;
    let obj = single["issues"][0].as_object().unwrap();
    assert_eq!(obj.len(), 2);
    assert_eq!(obj["id"], b1);
    assert_eq!(obj["summary"], "Urgent Alpha");
}

#[tokio::test]
async fn test_phase5_issue_files_upload_download_delete_and_guards() {
    let db = Db::open_in_memory().unwrap();
    let u = setup_users(&db);
    let proj_id = db
        .create_project("FilesProj", 10, 10, "Files", true)
        .unwrap();
    let bug_id = db
        .create_bug(
            proj_id,
            u.rep_id,
            1,
            "Bug with files",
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
    let other_bug_id = db
        .create_bug(
            proj_id,
            u.rep_id,
            1,
            "Other bug",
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

    let app = build_router(db);

    for body in [
        json!({"target_version":"next"}),
        json!({"fixed_in_version":"next"}),
        json!({"resolution":{"id":20}}),
    ] {
        let response = send_json(
            &app,
            "PATCH",
            &format!("/api/rest/issues/{bug_id}"),
            &u.rep_tok,
            Some(body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    // 1. Viewer (10) cannot upload files (403)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/files", bug_id),
        &u.viewer_tok,
        Some(json!({
            "files": [{ "name": "notes.txt", "content": encode_base64(b"hello") }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 2. Dangerous extension (.svg) rejected (400)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/files", bug_id),
        &u.rep_tok,
        Some(json!({
            "files": [{ "name": "xss.svg", "content": encode_base64(b"<svg/>") }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 3. Invalid base64 rejected (400)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/files", bug_id),
        &u.rep_tok,
        Some(json!({
            "files": [{ "name": "bad.txt", "content": "not_valid_base64!!!" }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 4. Reporter uploads via JSON base64
    let payload_bytes = b"log line 1\nlog line 2\n";
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/files", bug_id),
        &u.rep_tok,
        Some(json!({
            "files": [{ "name": "app.log", "content": encode_base64(payload_bytes) }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let uploaded = body_json(res).await;
    let file_id = uploaded["files"][0]["id"].as_i64().unwrap();
    assert_eq!(uploaded["files"][0]["filename"], "app.log");

    // 5. Upload via multipart/form-data
    let boundary = "----Phase5Boundary";
    let mp_body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"trace.txt\"\r\nContent-Type: text/plain\r\n\r\nstacktrace\r\n--{b}--\r\n",
        b = boundary
    );
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/rest/issues/{}/files", bug_id))
                .header("authorization", format!("Bearer {}", u.rep_tok))
                .header(
                    "content-type",
                    format!("multipart/form-data; boundary={}", boundary),
                )
                .body(Body::from(mp_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    // 6. List files
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}/files", bug_id),
        &u.viewer_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let list = body_json(res).await;
    assert_eq!(list["files"].as_array().unwrap().len(), 2);

    // 7. Download raw bytes
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}/files/{}?format=raw", bug_id, file_id),
        &u.viewer_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers().get("x-content-type-options").unwrap(),
        "nosniff"
    );
    let raw = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(raw.as_ref(), payload_bytes);

    // 8. Download JSON base64 with ?format=json
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}/files/{}", bug_id, file_id),
        &u.viewer_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let dl_json = body_json(res).await;
    assert_eq!(dl_json["files"][0]["content"], encode_base64(payload_bytes));

    // 9. Cross-issue file_id returns 404
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}/files/{}", other_bug_id, file_id),
        &u.mgr_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 10. Developer (55) cannot delete file (403); Manager (70) can delete (204)
    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/files/{}", bug_id, file_id),
        &u.dev_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/files/{}", bug_id, file_id),
        &u.mgr_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn test_phase5_tags_monitors_relationships_and_notes() {
    let db = Db::open_in_memory().unwrap();
    let u = setup_users(&db);
    let pub_proj = db
        .create_project("PubProj", 10, 10, "Public", true)
        .unwrap();
    let priv_proj = db
        .create_project("PrivProj", 10, 50, "Private", true)
        .unwrap();

    let bug_a = db
        .create_bug(
            pub_proj, u.rep_id, 1, "Issue A", "desc", "", "", 30, 50, 70, "", "", "", "", 10,
        )
        .unwrap();
    let bug_b = db
        .create_bug(
            pub_proj, u.rep_id, 1, "Issue B", "desc", "", "", 30, 50, 70, "", "", "", "", 10,
        )
        .unwrap();
    let priv_bug = db
        .create_bug(
            priv_proj,
            1,
            1,
            "Secret Issue",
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
            50,
        )
        .unwrap();

    let existing_tag_id = db.create_tag(1, "backend", "Backend").unwrap();
    let app = build_router(db.clone());

    // ─── Tags ────────────────────────────────────────────────────────────────
    // Viewer cannot attach tags (403)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/tags", bug_a),
        &u.viewer_tok,
        Some(json!({ "tags": [{ "id": existing_tag_id }] })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Developer attaches tag 1, Reporter attaches tag 2
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/tags", bug_a),
        &u.dev_tok,
        Some(json!({ "tags": [{ "id": existing_tag_id }] })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);

    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/tags", bug_a),
        &u.rep_tok,
        Some(json!({ "tags": [{ "name": "rep-tag" }] })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let tags_body = body_json(res).await;
    let rep_tag_id = tags_body["tags"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "rep-tag")
        .unwrap()["id"]
        .as_i64()
        .unwrap();

    // Reporter cannot detach Developer's tag (403), CAN detach own tag (204)
    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/tags/{}", bug_a, existing_tag_id),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/tags/{}", bug_a, rep_tag_id),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // ─── Monitors ────────────────────────────────────────────────────────────
    // Viewer monitors self (empty body)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/monitors", bug_a),
        &u.viewer_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);

    // Reporter cannot add another user as monitor (403)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/monitors", bug_a),
        &u.rep_tok,
        Some(json!({ "users": [{ "id": u.dev_id }] })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Developer adds rep_id as monitor
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/monitors", bug_a),
        &u.dev_tok,
        Some(json!({ "users": [{ "id": u.rep_id }] })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);

    // Viewer list only sees self (doesn't leak rep_id)
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}/monitors", bug_a),
        &u.viewer_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let mon_v = body_json(res).await;
    assert_eq!(mon_v["monitors"].as_array().unwrap().len(), 1);
    assert_eq!(mon_v["monitors"][0]["id"], u.viewer_id);

    // Developer sees all monitors
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}/monitors", bug_a),
        &u.dev_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let mon_d = body_json(res).await;
    assert_eq!(mon_d["monitors"].as_array().unwrap().len(), 2);

    // Viewer removes self via :user_id, Developer removes rep_id
    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/monitors/{}", bug_a, u.viewer_id),
        &u.viewer_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/monitors/{}", bug_a, u.rep_id),
        &u.dev_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // ─── Relationships ───────────────────────────────────────────────────────
    // Reporter cannot add relationship (403)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/relationships", bug_a),
        &u.rep_tok,
        Some(json!({ "issue": { "id": bug_b }, "type": { "id": 3 } })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Self-relationship rejected (400)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/relationships", bug_a),
        &u.dev_tok,
        Some(json!({ "issue": { "id": bug_a }, "type": { "name": "blocks" } })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // Developer cannot link to inaccessible private issue (403)
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/relationships", bug_a),
        &u.dev_tok,
        Some(json!({ "issue": { "id": priv_bug }, "type": { "id": 0 } })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Admin links bug_a -> priv_bug, verify Reporter does NOT see priv_bug in GET relationships
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/relationships", bug_a),
        &u.admin_tok,
        Some(json!({ "issue": { "id": priv_bug }, "type": { "id": 0 } })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);

    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/relationships", bug_a),
        &u.dev_tok,
        Some(json!({ "issue": { "id": bug_b }, "type": { "name": "duplicate_of" } })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let rel_created = body_json(res).await;
    let rel_id = rel_created["relationship"]["id"].as_i64().unwrap();

    // Reporter sees only bug_b relationship, NOT priv_bug
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}/relationships", bug_a),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let rel_list = body_json(res).await;
    assert_eq!(rel_list["relationships"].as_array().unwrap().len(), 1);
    assert_eq!(rel_list["relationships"][0]["issue"]["id"], bug_b);

    // Delete relationship
    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/relationships/{}", bug_a, rel_id),
        &u.dev_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // ─── Notes (GET / PATCH / DELETE) ────────────────────────────────────────
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/notes", bug_a),
        &u.rep_tok,
        Some(json!({ "text": "Reporter public note" })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let rep_note_id = body_json(res).await["note"]["id"].as_i64().unwrap();

    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/notes", bug_a),
        &u.dev_tok,
        Some(json!({ "text": "Dev private note", "view_state": { "name": "private" }, "time_tracking": 15 })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let dev_note_id = body_json(res).await["note"]["id"].as_i64().unwrap();

    // Reporter only sees public note
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{}/notes", bug_a),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["notes"].as_array().unwrap().len(), 1);

    // Reporter edits own note (200), cannot delete dev's note (403)
    let res = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/issues/{}/notes/{}", bug_a, rep_note_id),
        &u.rep_tok,
        Some(json!({ "text": "Reporter edited note" })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["note"]["text"], "Reporter edited note");

    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/notes/{}", bug_a, dev_note_id),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Reporter deletes own note (204), cross-issue note_id returns 404
    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/notes/{}", bug_b, dev_note_id),
        &u.mgr_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/notes/{}", bug_a, rep_note_id),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // Manager deletes dev's private note (204)
    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/notes/{}", bug_a, dev_note_id),
        &u.mgr_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn test_phase5_validation_enum_bounds_category_summary_handler_and_delete_visibility() {
    let db = Db::open_in_memory().unwrap();
    let u = setup_users(&db);
    let proj_a = db.create_project("ProjA", 10, 10, "A", true).unwrap();
    let proj_b = db.create_project("ProjB", 10, 10, "B", true).unwrap();
    let other_cat_id = db.add_category(proj_a, "OnlyInProjA", 0).unwrap();

    // Lower delete_bug threshold on proj_b to Updater (40) to test private bug visibility guard on DELETE
    let upd_id = db
        .create_user(
            "upd1",
            "Updater",
            "upd1@test.local",
            "pw1234",
            40,
            true,
            false,
        )
        .unwrap();
    let (_, upd_tok) = db.create_api_token(upd_id, "upd-tok").unwrap();
    db.set_workflow_thresholds(
        proj_b,
        0,
        &WorkflowThresholds {
            delete_bug: 40,
            ..Default::default()
        },
    )
    .unwrap();

    let priv_bug_b = db
        .create_bug(
            proj_b,
            1, // owned by admin, private (50) -> updater (40) cannot view it
            1,
            "Private B",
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
            50,
        )
        .unwrap();

    let app = build_router(db);

    // 1. Empty/whitespace summary rejected on create (400)
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.rep_tok,
        Some(json!({
            "summary": "   ",
            "project": { "id": proj_b }
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 2. Category from another project rejected on create (400)
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.rep_tok,
        Some(json!({
            "summary": "Cross project cat",
            "project": { "id": proj_b },
            "category": { "id": other_cat_id }
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 3. Invalid enum IDs (out of range & i64 overflow) rejected on create (400)
    for bad_payload in [
        json!({ "summary": "Bad VS", "project": { "id": proj_b }, "view_state": { "id": 999 } }),
        json!({ "summary": "Overflow Pri", "project": { "id": proj_b }, "priority": { "id": 9_999_999_999_i64 } }),
        json!({ "summary": "Bad Sev", "project": { "id": proj_b }, "severity": { "name": "bogus" } }),
        json!({ "summary": "Bad Repro", "project": { "id": proj_b }, "reproducibility": { "id": 123 } }),
    ] {
        let res = send_json(
            &app,
            "POST",
            "/api/rest/issues",
            &u.rep_tok,
            Some(bad_payload),
        )
        .await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    // 4. Create valid issue using enum names
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.dev_tok,
        Some(json!({
            "summary": "Enum by name",
            "project": { "id": proj_b },
            "priority": { "name": "high" },
            "severity": { "name": "crash" },
            "reproducibility": { "name": "always" },
            "view_state": { "name": "public" }
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let created = body_json(res).await;
    let bug_id = created["issue"]["id"].as_i64().unwrap();
    assert_eq!(created["issue"]["priority"]["id"], 40);
    assert_eq!(created["issue"]["severity"]["id"], 70);
    assert_eq!(created["issue"]["reproducibility"]["id"], 10);
    assert_eq!(created["issue"]["view_state"]["id"], 10);

    // 5. Whitespace summary rejected on PATCH (400) and does not wipe summary
    let res = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/issues/{}", bug_id),
        &u.dev_tok,
        Some(json!({ "summary": "   " })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // 6. Invalid status/resolution/category/handler rejected on PATCH (400)
    for bad_patch in [
        json!({ "status": { "id": 999 } }),
        json!({ "resolution": { "id": 999 } }),
        json!({ "category": { "id": other_cat_id } }),
        json!({ "handler": { "id": 99999 } }),
        json!({ "handler": { "id": u.rep_id } }),
    ] {
        let res = send_json(
            &app,
            "PATCH",
            &format!("/api/rest/issues/{}", bug_id),
            &u.dev_tok,
            Some(bad_patch),
        )
        .await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    // 7. PATCH status and resolution by name
    let res = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/issues/{}", bug_id),
        &u.dev_tok,
        Some(json!({
            "status": { "name": "resolved" },
            "resolution": { "name": "fixed" }
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let patched = body_json(res).await;
    assert_eq!(patched["issues"][0]["summary"], "Enum by name");
    assert_eq!(patched["issues"][0]["status"]["id"], 80);
    assert_eq!(patched["issues"][0]["resolution"]["id"], 20);

    // 8. DELETE private bug denied when user has delete_bug (40) but cannot view private issue
    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}", priv_bug_b),
        &upd_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 9. DELETE nonexistent issue returns 404; authorized DELETE returns 204
    let res = send_json(&app, "DELETE", "/api/rest/issues/999999", &u.mgr_tok, None).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}", bug_id),
        &u.mgr_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn test_phase5_upload_size_limits_and_subresource_403_guards() {
    let db = Db::open_in_memory().unwrap();
    let u = setup_users(&db);
    let proj_id = db.create_project("SecProj", 10, 10, "Sec", true).unwrap();

    let rep2_id = db
        .create_user(
            "rep2",
            "Reporter Two",
            "rep2@test.local",
            "pw1234",
            25,
            true,
            false,
        )
        .unwrap();
    let (_, rep2_tok) = db.create_api_token(rep2_id, "rep2-tok").unwrap();

    let app = build_router(db);

    // Public issues for upload size limit, non-owner note patch, and relationship delete guards
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.rep_tok,
        Some(json!({
            "project": { "id": proj_id },
            "summary": "Public primary issue",
            "description": "Public body"
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let pub_id = body_json(res).await["issue"]["id"].as_i64().unwrap();

    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.rep_tok,
        Some(json!({
            "project": { "id": proj_id },
            "summary": "Public target issue",
            "description": "Target body"
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let pub_b_id = body_json(res).await["issue"]["id"].as_i64().unwrap();

    // 1. Upload at exact default MANTIS_MAX_FILE_SIZE (5 MiB raw -> ~6.67 MiB JSON base64)
    //    succeeds, verifying both max_file_size() and DefaultBodyLimit headroom (> 2 MiB default).
    let exact_max_bytes = vec![b'x'; 5_242_880];
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/files", pub_id),
        &u.rep_tok,
        Some(json!({
            "files": [{
                "name": "exact_5mb.txt",
                "content": encode_base64(&exact_max_bytes)
            }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);

    // 2. Upload exceeding MANTIS_MAX_FILE_SIZE by 1 byte returns 413 Payload Too Large.
    let over_max_bytes = vec![b'y'; 5_242_881];
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/files", pub_id),
        &u.rep_tok,
        Some(json!({
            "files": [{
                "name": "too_large.txt",
                "content": encode_base64(&over_max_bytes)
            }]
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // 3. Non-owner Reporter (rep2) cannot PATCH rep1's note -> 403 Forbidden
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/notes", pub_id),
        &u.rep_tok,
        Some(json!({ "text": "Reporter 1 note" })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let rep1_note_id = body_json(res).await["note"]["id"].as_i64().unwrap();

    let res = send_json(
        &app,
        "PATCH",
        &format!("/api/rest/issues/{}/notes/{}", pub_id, rep1_note_id),
        &rep2_tok,
        Some(json!({ "text": "Tampered by rep2" })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 4. Non-Developer (rep1) cannot DELETE a relationship -> 403 Forbidden
    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/relationships", pub_id),
        &u.dev_tok,
        Some(json!({
            "issue": { "id": pub_b_id },
            "type": { "name": "related to" }
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let rel_id = body_json(res).await["relationship"]["id"].as_i64().unwrap();

    let res = send_json(
        &app,
        "DELETE",
        &format!("/api/rest/issues/{}/relationships/{}", pub_id, rel_id),
        &u.rep_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 5. Viewer on a private issue receives 403 Forbidden across all subroutes
    let res = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &u.mgr_tok,
        Some(json!({
            "project": { "id": proj_id },
            "summary": "Private manager issue",
            "description": "Secret body",
            "view_state": { "id": 50 }
        })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let priv_id = body_json(res).await["issue"]["id"].as_i64().unwrap();

    let res = send_json(
        &app,
        "POST",
        &format!("/api/rest/issues/{}/notes", priv_id),
        &u.mgr_tok,
        Some(json!({ "text": "Private issue note" })),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let priv_note_id = body_json(res).await["note"]["id"].as_i64().unwrap();

    for (method, path, payload) in [
        ("GET", format!("/api/rest/issues/{}/notes", priv_id), None),
        (
            "POST",
            format!("/api/rest/issues/{}/notes", priv_id),
            Some(json!({ "text": "Blocked" })),
        ),
        (
            "PATCH",
            format!("/api/rest/issues/{}/notes/{}", priv_id, priv_note_id),
            Some(json!({ "text": "Blocked" })),
        ),
        (
            "DELETE",
            format!("/api/rest/issues/{}/notes/{}", priv_id, priv_note_id),
            None,
        ),
        ("GET", format!("/api/rest/issues/{}/files", priv_id), None),
        ("GET", format!("/api/rest/issues/{}/tags", priv_id), None),
        (
            "GET",
            format!("/api/rest/issues/{}/monitors", priv_id),
            None,
        ),
        (
            "GET",
            format!("/api/rest/issues/{}/relationships", priv_id),
            None,
        ),
    ] {
        let res = send_json(&app, method, &path, &u.viewer_tok, payload).await;
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "expected 403 for Viewer on {} {}",
            method,
            path
        );
    }
}

// Exercise the payload and response envelopes observed with MantisBT 2.28.4.
#[tokio::test]
async fn php_client_creates_issue_with_inline_file_and_reads_base64() {
    let db = Db::open_in_memory().unwrap();
    let pid = db
        .create_project("Sample", 10, 10, "Interop", true)
        .unwrap();
    db.add_category(pid, "UI", 0).unwrap();
    let token = db.create_api_token(1, "interop").unwrap().1;
    let app = build_router(db.clone());
    let body = |content: &str| json!({"summary":"Sample & check","description":"Đăng nhập","project":{"id":pid},"category":{"name":"UI"},"files":[{"name":"sample.txt","content":content}]});
    let fail = send_json(&app, "POST", "/api/rest/issues", &token, Some(body("!bad"))).await;
    assert_eq!(fail.status(), StatusCode::BAD_REQUEST);
    assert!(db.list_bugs(pid, 0, 10).unwrap().is_empty());
    let response = send_json(
        &app,
        "POST",
        "/api/rest/issues",
        &token,
        Some(body("SGVsbG8=")),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = body_json(response).await;
    let id = created["issue"]["id"].as_i64().unwrap();
    let file = created["issue"]["attachments"][0]["id"].as_i64().unwrap();
    for uri in [
        format!("/api/rest/issues/{id}/files"),
        format!("/api/rest/issues/{id}/files/{file}"),
    ] {
        let data = body_json(send_json(&app, "GET", &uri, &token, None).await).await;
        let first = &data["files"][0];
        assert_eq!(first["content"], "SGVsbG8=");
        assert_eq!(first["filename"], "sample.txt");
        assert_eq!(first["reporter"]["id"], 1);
        assert!(first["created_at"].as_str().unwrap().ends_with("+00:00"));
    }
    let me = body_json(send_json(&app, "GET", "/api/rest/users/me", &token, None).await).await;
    assert_eq!(me["projects"][0]["id"], pid);
    assert_eq!(me["timezone"], "UTC");
    for path in ["projects".to_owned(), format!("projects/{pid}")] {
        let result =
            body_json(send_json(&app, "GET", &format!("/api/rest/{path}"), &token, None).await)
                .await;
        let project = &result["projects"][0];
        assert_eq!(project["status"]["id"], 10);
        assert_eq!(project["access_level"]["id"], 90);
        assert!(project["custom_fields"].is_array());
    }
}

#[tokio::test]
async fn test_rest_get_issue_file_missing_disk_file_and_empty_file() {
    struct TempDirGuard(std::path::PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let db = Db::open_in_memory().unwrap();
    let u = setup_users(&db);
    let proj_id = db
        .create_project("DiskErrProj", 10, 10, "Disk attachment test", true)
        .unwrap();
    let cat_id = db.add_category(proj_id, "General", 0).unwrap();
    let bug_id = db
        .create_bug(
            proj_id, u.dev_id, cat_id, "Disk bug", "Desc", "", "", 30, 50, 10, "", "", "", "", 10,
        )
        .unwrap();

    let dir_guard = TempDirGuard(
        std::env::temp_dir().join(format!("mantis_rest_missing_{}", rand::random::<u64>())),
    );
    let dir_str = dir_guard.0.to_str().unwrap().to_string();

    // 1. Intact disk file
    let original_bytes = b"\x89PNG\r\n\x1a\nintact-disk-payload".to_vec();
    let disk_file_id = db
        .add_bug_file(
            bug_id,
            u.dev_id,
            "intact.png",
            "image/png",
            original_bytes.clone(),
            &dir_str,
        )
        .unwrap();
    let disk_meta = db.get_bug_file_meta(disk_file_id).unwrap().unwrap();

    // 2. Truly empty files (filesize == 0): both DB-stored and disk-stored
    let empty_db_file_id = db
        .add_bug_file(bug_id, u.dev_id, "empty_db.txt", "text/plain", vec![], "")
        .unwrap();
    let empty_disk_file_id = db
        .add_bug_file(
            bug_id,
            u.dev_id,
            "empty_disk.txt",
            "text/plain",
            vec![],
            &dir_str,
        )
        .unwrap();

    let app = build_router(db.clone());

    // Intact file returns exact original bytes in raw mode and JSON/base64 mode
    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{bug_id}/files/{disk_file_id}?format=raw"),
        &u.viewer_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let raw = axum::body::to_bytes(res.into_body(), 1024 * 64)
        .await
        .unwrap();
    assert_eq!(raw.as_ref(), original_bytes.as_slice());

    let res = send_json(
        &app,
        "GET",
        &format!("/api/rest/issues/{bug_id}/files/{disk_file_id}"),
        &u.viewer_tok,
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let dl_json = body_json(res).await;
    assert_eq!(
        dl_json["files"][0]["content"],
        encode_base64(&original_bytes)
    );

    // Truly empty files (filesize == 0) still return 200 in both raw and JSON/base64 modes
    for file_id in [empty_db_file_id, empty_disk_file_id] {
        let res = send_json(
            &app,
            "GET",
            &format!("/api/rest/issues/{bug_id}/files/{file_id}?format=raw"),
            &u.viewer_tok,
            None,
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
        let raw = axum::body::to_bytes(res.into_body(), 1024 * 64)
            .await
            .unwrap();
        assert!(raw.is_empty());

        let res = send_json(
            &app,
            "GET",
            &format!("/api/rest/issues/{bug_id}/files/{file_id}"),
            &u.viewer_tok,
            None,
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
        let dl_json = body_json(res).await;
        assert_eq!(dl_json["files"][0]["content"], "");
        assert_eq!(dl_json["files"][0]["size"], 0);
    }

    // 3. Remove the disk file backing disk_file_id (metadata still has filesize > 0)
    std::fs::remove_file(dir_guard.0.join(&disk_meta.diskfile)).unwrap();

    // Missing disk file must return 500 JSON without leaking server filesystem paths
    for uri in [
        format!("/api/rest/issues/{bug_id}/files/{disk_file_id}?format=raw"),
        format!("/api/rest/issues/{bug_id}/files/{disk_file_id}"),
    ] {
        let res = send_json(&app, "GET", &uri, &u.viewer_tok, None).await;
        assert_eq!(
            res.status(),
            StatusCode::INTERNAL_SERVER_ERROR,
            "expected 500 for missing disk file on {uri}"
        );
        let body_bytes = axum::body::to_bytes(res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let body_text = String::from_utf8_lossy(&body_bytes);
        assert!(
            !body_text.contains(&dir_str),
            "response must not leak upload dir path: {body_text}"
        );
        assert!(
            !body_text.contains(&disk_meta.diskfile),
            "response must not leak diskfile name: {body_text}"
        );
        let err_json: Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(err_json["message"], "Attachment unavailable");
    }
}
