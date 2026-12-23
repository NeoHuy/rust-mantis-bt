use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use rust_mantis_bt::db::{BugCreateExtras, Db};
use rust_mantis_bt::models::{BugUpdate, VIEW_STATE_PRIVATE, VIEW_STATE_PUBLIC};
use rust_mantis_bt::{build_router, controllers::issue_xml::parse_mantis_xml};
use serde_json::Value;
use tower::ServiceExt;

#[tokio::test]
async fn test_phase5_xml_auth_and_admin_only_import() {
    let db = Db::open_in_memory().unwrap();
    let proj_id = db
        .create_project("Phase5Auth", 10, VIEW_STATE_PUBLIC, "Auth test", true)
        .unwrap();

    let viewer_id = db
        .create_user(
            "xml_viewer",
            "Viewer",
            "viewer@xml.test",
            "pass123",
            10,
            true,
            false,
        )
        .unwrap();
    let reporter_id = db
        .create_user(
            "xml_reporter",
            "Reporter",
            "reporter@xml.test",
            "pass123",
            25,
            true,
            false,
        )
        .unwrap();
    let updater_id = db
        .create_user(
            "xml_updater",
            "Updater",
            "updater@xml.test",
            "pass123",
            40,
            true,
            false,
        )
        .unwrap();
    let dev_id = db
        .create_user(
            "xml_dev",
            "Developer",
            "dev@xml.test",
            "pass123",
            55,
            true,
            false,
        )
        .unwrap();
    let mgr_id = db
        .create_user(
            "xml_mgr",
            "Manager",
            "mgr@xml.test",
            "pass123",
            70,
            true,
            false,
        )
        .unwrap();

    let (_, admin_tok) = db.create_api_token(1, "admin").unwrap();
    let (_, rss_tok) = db
        .create_api_token_with_scope(1, "admin-rss", "rss")
        .unwrap();
    let (_, viewer_tok) = db.create_api_token(viewer_id, "viewer").unwrap();
    let (_, reporter_tok) = db.create_api_token(reporter_id, "reporter").unwrap();
    let (_, updater_tok) = db.create_api_token(updater_id, "updater").unwrap();
    let (_, dev_tok) = db.create_api_token(dev_id, "dev").unwrap();
    let (_, mgr_tok) = db.create_api_token(mgr_id, "mgr").unwrap();

    let app = build_router(db.clone());

    let xml_payload = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<mantis version="2.28.4" urlbase="http://localhost:3000/" issuelink="#" notelink="~" format="1">
  <issue>
    <id>101</id>
    <description>Initial bug description</description>
    <project_id>{}</project_id>
    <reporter id="1">administrator</reporter>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
    <summary>Admin imported issue</summary>
  </issue>
</mantis>"##,
        proj_id
    );

    // Unauthenticated export and import -> 401
    for (method, uri) in [
        ("GET", "/api/rest/issues/xml"),
        ("GET", "/api/rest/issues/export/xml"),
        ("POST", "/api/rest/issues/xml"),
        ("POST", "/api/rest/issues/import/xml"),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{} {}", method, uri);
    }

    // Invalid token and RSS-scoped token -> 401
    for bad_tok in ["invalid-token-xyz", rss_tok.as_str()] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/rest/issues/xml")
                    .header("authorization", format!("Bearer {}", bad_tok))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    // Non-admin users (10..=70) cannot import -> 403 Forbidden
    for non_admin_tok in [&viewer_tok, &reporter_tok, &updater_tok, &dev_tok, &mgr_tok] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/rest/issues/import/xml")
                    .header("authorization", format!("Bearer {}", non_admin_tok))
                    .header("content-type", "application/xml")
                    .body(Body::from(xml_payload.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
    }
    assert!(db.list_bugs(proj_id, 0, 50).unwrap().is_empty());

    // Administrator (90) imports -> 201 Created
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/issues/import/xml")
                .header("authorization", format!("Bearer {}", admin_tok))
                .header("content-type", "application/xml")
                .body(Body::from(xml_payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    assert_eq!(db.list_bugs(proj_id, 0, 50).unwrap().len(), 1);
}

#[tokio::test]
async fn test_phase5_xml_project_access_and_private_issue_isolation() {
    let db = Db::open_in_memory().unwrap();
    let pub_proj = db
        .create_project("XmlPub", 10, VIEW_STATE_PUBLIC, "Public", true)
        .unwrap();
    let priv_proj = db
        .create_project("XmlPriv", 10, VIEW_STATE_PRIVATE, "Private", true)
        .unwrap();
    let disabled_proj = db
        .create_project("XmlDisabled", 10, VIEW_STATE_PUBLIC, "Disabled", true)
        .unwrap();
    db.update_project(
        disabled_proj,
        "XmlDisabled",
        10,
        false,
        VIEW_STATE_PUBLIC,
        "Disabled",
        true,
    )
    .unwrap();

    // Private subproject under pub_proj
    let priv_sub = db
        .create_project("XmlPrivSub", 10, VIEW_STATE_PRIVATE, "Private Sub", true)
        .unwrap();
    db.add_subproject(pub_proj, priv_sub, true).unwrap();

    let reporter_id = db
        .create_user(
            "rep_access",
            "Reporter",
            "rep@xml.test",
            "pass123",
            25,
            true,
            false,
        )
        .unwrap();
    let other_rep_id = db
        .create_user(
            "rep_other",
            "Other Reporter",
            "other@xml.test",
            "pass123",
            25,
            true,
            false,
        )
        .unwrap();

    let (_, admin_tok) = db.create_api_token(1, "admin").unwrap();
    let (_, rep_tok) = db.create_api_token(reporter_id, "rep").unwrap();

    let pub_bug = db
        .create_bug(
            pub_proj,
            other_rep_id,
            1,
            "Public Visible Issue",
            "Visible",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();
    let own_priv_bug = db
        .create_bug(
            pub_proj,
            reporter_id,
            1,
            "Own Private Issue",
            "Reporter own private",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PRIVATE,
        )
        .unwrap();
    let other_priv_bug = db
        .create_bug(
            pub_proj,
            other_rep_id,
            1,
            "Other Private Issue",
            "Secret",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PRIVATE,
        )
        .unwrap();
    let sub_priv_bug = db
        .create_bug(
            priv_sub,
            1,
            1,
            "Private Subproject Issue",
            "Sub secret",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();
    let priv_proj_bug = db
        .create_bug(
            priv_proj,
            1,
            1,
            "Private Project Issue",
            "Project secret",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();

    let app = build_router(db.clone());

    // Reporter exporting pub_proj sees pub_bug + own_priv_bug, NOT other_priv_bug or sub_priv_bug
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/rest/issues/export/xml?project_id={}",
                    pub_proj
                ))
                .header("authorization", format!("Bearer {}", rep_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let xml = String::from_utf8(body.to_vec()).unwrap();
    let parsed = parse_mantis_xml(&xml).unwrap();
    let exported_ids: Vec<i64> = parsed.issues.iter().map(|i| i.source_id).collect();
    assert!(exported_ids.contains(&pub_bug));
    assert!(exported_ids.contains(&own_priv_bug));
    assert!(!exported_ids.contains(&other_priv_bug));
    assert!(!exported_ids.contains(&sub_priv_bug));
    assert!(!exported_ids.contains(&priv_proj_bug));

    // Reporter cannot export other_priv_bug directly -> 403
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/rest/issues/{}/xml", other_priv_bug))
                .header("authorization", format!("Bearer {}", rep_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Reporter CAN export own_priv_bug directly -> 200
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/rest/issues/{}/xml", own_priv_bug))
                .header("authorization", format!("Bearer {}", rep_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    db.conn()
        .execute(
            "UPDATE mantis_project_table SET enabled=0 WHERE id=?1",
            [pub_proj],
        )
        .unwrap();
    for path in [
        format!("/api/rest/issues/{pub_bug}/xml"),
        format!("/api/rest/issues/xml?id={pub_bug}"),
        "/api/rest/issues/xml".into(),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::get(&path)
                    .header("authorization", format!("Bearer {admin_tok}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        if path == "/api/rest/issues/xml" {
            assert_eq!(res.status(), StatusCode::OK);
            let data = axum::body::to_bytes(res.into_body(), 100000).await.unwrap();
            assert!(!std::str::from_utf8(&data)
                .unwrap()
                .contains("Public Visible Issue"));
        } else {
            assert_eq!(res.status(), StatusCode::FORBIDDEN);
        }
    }
    db.conn()
        .execute(
            "UPDATE mantis_project_table SET enabled=1 WHERE id=?1",
            [pub_proj],
        )
        .unwrap();
    // Reporter cannot export private project or disabled project -> 403
    for pid in [priv_proj, disabled_proj] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/rest/issues/xml?project_id={}", pid))
                    .header("authorization", format!("Bearer {}", rep_tok))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
    }

    // Grant reporter membership on priv_proj -> now export succeeds!
    db.set_project_user(priv_proj, reporter_id, 25).unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/rest/issues/xml?project_id={}", priv_proj))
                .header("authorization", format!("Bearer {}", rep_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Non-existent project / issue -> 404
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/rest/issues/xml?project_id=999999")
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/rest/issues/999999/xml")
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Admin cannot import into disabled or non-existent project -> 400
    let bad_import_xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<mantis version="2.28.4" urlbase="http://localhost/" issuelink="#" notelink="~" format="1">
  <issue>
    <id>1</id>
    <description>desc</description>
    <project_id>{}</project_id>
    <reporter id="1">administrator</reporter>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
    <summary>Should fail</summary>
  </issue>
</mantis>"##,
        disabled_proj
    );
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/issues/import/xml")
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::from(bad_import_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert!(db.list_bugs(disabled_proj, 0, 50).unwrap().is_empty());
}

#[tokio::test]
async fn test_phase5_xml_dtd_roundtrip_and_atomic_validation() {
    let db = Db::open_in_memory().unwrap();
    let src_proj = db
        .create_project("SourceProj", 10, VIEW_STATE_PUBLIC, "Source", true)
        .unwrap();
    let dst_proj = db
        .create_project("TargetProj", 10, VIEW_STATE_PUBLIC, "Target", true)
        .unwrap();

    let cat_backend = db.add_category(src_proj, "Backend", 0).unwrap();
    db.add_category(dst_proj, "Backend", 0).unwrap();

    let dev_id = db
        .create_user(
            "dev_roundtrip",
            "Dev",
            "devrt@xml.test",
            "pass123",
            55,
            true,
            false,
        )
        .unwrap();
    let (_, admin_tok) = db.create_api_token(1, "admin").unwrap();

    let bug_a = db
        .create_bug_full_with_mentions(
            src_proj,
            1,
            cat_backend,
            "Root bug <\"A & B\">",
            "First line\nSecond line & <xml>",
            "1. Step one",
            "Extra context",
            50,
            70,
            10,
            "1.0",
            "Linux",
            "6.6",
            "x86_64",
            VIEW_STATE_PUBLIC,
            &[],
            BugCreateExtras {
                build: "b-100",
                target_version: "1.2",
                due_date: 0,
                handler_id: Some(dev_id),
            },
        )
        .unwrap();
    db.update_bug_fields(
        bug_a,
        1,
        BugUpdate {
            fixed_in_version: Some("1.1".to_string()),
            sticky: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    db.change_bug_status(bug_a, 1, 80, 20, None).unwrap();

    let bug_b = db
        .create_bug(
            src_proj,
            1,
            cat_backend,
            "Duplicate of A",
            "See root bug",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PRIVATE,
        )
        .unwrap();
    db.add_bug_relationship(bug_b, bug_a, 1).unwrap();

    let app = build_router(db.clone());

    for (after, expected, more) in [(0, bug_a, true), (bug_a, bug_b, false)] {
        let response = app
            .clone()
            .oneshot(
                Request::get(format!(
                    "/api/rest/issues/xml?project_id={src_proj}&limit=1&after_id={after}"
                ))
                .header("authorization", format!("Bearer {admin_tok}"))
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.headers().get("x-next-after-id").map(|v| v
                .to_str()
                .unwrap()
                .parse::<i64>()
                .unwrap()),
            more.then_some(expected)
        );
        let bytes = axum::body::to_bytes(response.into_body(), 100000)
            .await
            .unwrap();
        let doc = parse_mantis_xml(std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert_eq!(doc.issues.len(), 1);
        assert_eq!(doc.issues[0].source_id, expected);
    }

    // 1. Export all issues from src_proj
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/rest/issues/xml?project_id={}", src_proj))
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/xml; charset=utf-8"
    );
    assert!(res
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("issues.xml"));

    let export_bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let export_xml = String::from_utf8(export_bytes.to_vec()).unwrap();
    assert!(export_xml.contains(r#"<view_state id="50">private</view_state>"#));

    // 2. Import exported XML into dst_proj
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/rest/issues/import/xml?project_id={}",
                    dst_proj
                ))
                .header("authorization", format!("Bearer {}", admin_tok))
                .header("content-type", "application/xml")
                .body(Body::from(export_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let import_json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(import_json["imported_count"], 2);
    assert_eq!(import_json["source_version"], "2.28.4");
    assert_eq!(import_json["source_format"], "1");

    let new_a = import_json["issues"][0]["id"].as_i64().unwrap();
    let new_b = import_json["issues"][1]["id"].as_i64().unwrap();

    let imported_a = db.get_bug_full(new_a).unwrap().unwrap();
    assert_eq!(imported_a.bug.project_id, dst_proj);
    assert_eq!(imported_a.bug.summary, "Root bug <\"A & B\">");
    assert_eq!(imported_a.description, "First line\nSecond line & <xml>");
    assert_eq!(imported_a.steps_to_reproduce, "1. Step one");
    assert_eq!(imported_a.additional_information, "Extra context");
    assert_eq!(imported_a.bug.handler_id, dev_id);
    assert_eq!(imported_a.bug.priority, 50);
    assert_eq!(imported_a.bug.severity, 70);
    assert_eq!(imported_a.bug.reproducibility, 10);
    assert_eq!(imported_a.bug.status, 80);
    assert_eq!(imported_a.bug.resolution, 20);
    assert_eq!(imported_a.bug.os, "Linux");
    assert_eq!(imported_a.bug.os_build, "6.6");
    assert_eq!(imported_a.bug.platform, "x86_64");
    assert_eq!(imported_a.bug.version, "1.0");
    assert_eq!(imported_a.bug.fixed_in_version, "1.1");
    assert_eq!(imported_a.bug.target_version, "1.2");
    assert_eq!(imported_a.bug.build, "b-100");
    assert_eq!(imported_a.bug.sticky, 1);

    let imported_b = db.get_bug(new_b).unwrap().unwrap();
    assert_eq!(imported_b.project_id, dst_proj);
    assert_eq!(imported_b.view_state, VIEW_STATE_PRIVATE);
    assert_eq!(imported_b.duplicate_id, new_a);
    let rels = db.list_bug_relationships(new_b).unwrap();
    assert_eq!(rels.len(), 1);
    assert_eq!(rels[0].destination_bug_id, new_a);
    assert_eq!(rels[0].relationship_type, 1);
    let reverse_rels = db.list_bug_relationships(new_a).unwrap();
    assert_eq!(reverse_rels.len(), 1);
    assert_eq!(reverse_rels[0].destination_bug_id, new_b);
    assert_eq!(reverse_rels[0].relationship_type, 2);

    // 3. Atomic pre-validation: if 2nd issue fails validation, 1st issue is NOT created
    let before_count = db.list_bugs(dst_proj, 0, 500).unwrap().len();
    let partial_bad_xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<mantis version="2.28.4" urlbase="http://localhost/" issuelink="#" notelink="~" format="1">
  <issue>
    <id>501</id>
    <description>Valid first issue</description>
    <project_id>{}</project_id>
    <reporter id="1">administrator</reporter>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
    <summary>Valid first</summary>
  </issue>
  <issue>
    <id>502</id>
    <description>Invalid second issue missing summary</description>
    <project_id>{}</project_id>
    <reporter id="1">administrator</reporter>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
  </issue>
</mantis>"##,
        dst_proj, dst_proj
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/issues/import/xml")
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::from(partial_bad_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let after_count = db.list_bugs(dst_proj, 0, 500).unwrap().len();
    assert_eq!(after_count, before_count);

    // 4. Upstream mantis.dtd optional tags (projection, eta, profile_id, sponsorship_total)
    //    and unknown reporter fallback with warnings
    let upstream_dtd_xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE mantis SYSTEM "mantis.dtd">
<mantis version="2.28.4" urlbase="https://mantis.example.com/" issuelink="#" notelink="~" format="1">
  <issue>
    <id>777</id>
    <description>Imported from PHP MantisBT</description>
    <project_id>{}</project_id>
    <reporter id="999">legacy_external_user</reporter>
    <projection id="10">none</projection>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000500</last_updated>
    <eta id="10">none</eta>
    <profile_id>0</profile_id>
    <view_state>10</view_state>
    <summary>Upstream DTD compatible</summary>
    <category id="999">NonExistentCategory</category>
    <sponsorship_total>0</sponsorship_total>
  </issue>
</mantis>"##,
        dst_proj
    );

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/issues/import/xml")
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::from(upstream_dtd_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json_resp: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json_resp["imported_count"], 1);
    let warnings = json_resp["warnings"].as_array().unwrap();
    assert!(warnings.len() >= 2);
}

#[tokio::test]
async fn test_phase5_xml_duplicate_id_validation_and_external_skip() {
    let db = Db::open_in_memory().unwrap();
    let proj_id = db
        .create_project("XmlDupValidation", 10, VIEW_STATE_PUBLIC, "Dup", true)
        .unwrap();
    let existing_bug = db
        .create_bug(
            proj_id,
            1,
            1,
            "Existing DB Bug",
            "Existing",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();
    let (_, admin_tok) = db.create_api_token(1, "admin").unwrap();
    let app = build_router(db.clone());

    // 1. Repeated <id> across issues must fail with 400 and insert 0 new bugs
    let repeated_id_xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<mantis version="2.28.4" urlbase="http://localhost/" issuelink="#" notelink="~" format="1">
  <issue>
    <id>601</id>
    <description>First</description>
    <project_id>{}</project_id>
    <reporter id="1">administrator</reporter>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
    <summary>First</summary>
  </issue>
  <issue>
    <id>601</id>
    <description>Repeated id</description>
    <project_id>{}</project_id>
    <reporter id="1">administrator</reporter>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
    <summary>Second</summary>
  </issue>
</mantis>"##,
        proj_id, proj_id
    );
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/issues/import/xml")
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::from(repeated_id_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let err_bytes = axum::body::to_bytes(res.into_body(), 1024 * 64)
        .await
        .unwrap();
    let err_json: Value = serde_json::from_slice(&err_bytes).unwrap();
    assert!(err_json["message"].as_str().unwrap().contains("601"));
    assert_eq!(db.list_bugs(proj_id, 0, 50).unwrap().len(), 1);

    // 2. Self-referencing <duplicate_id> must fail with 400 and insert 0 new bugs
    let self_dup_xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<mantis version="2.28.4" urlbase="http://localhost/" issuelink="#" notelink="~" format="1">
  <issue>
    <id>602</id>
    <description>Self ref</description>
    <project_id>{}</project_id>
    <reporter id="1">administrator</reporter>
    <duplicate_id>602</duplicate_id>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
    <summary>Self ref</summary>
  </issue>
</mantis>"##,
        proj_id
    );
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/issues/import/xml")
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::from(self_dup_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let err_bytes = axum::body::to_bytes(res.into_body(), 1024 * 64)
        .await
        .unwrap();
    let err_json: Value = serde_json::from_slice(&err_bytes).unwrap();
    assert!(err_json["message"].as_str().unwrap().contains("602"));
    assert_eq!(db.list_bugs(proj_id, 0, 50).unwrap().len(), 1);

    // 3. External duplicate_id matching a destination DB bug ID (not in XML doc) must be skipped
    let external_ref_xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<mantis version="2.28.4" urlbase="http://localhost/" issuelink="#" notelink="~" format="1">
  <issue>
    <id>603</id>
    <description>External dup ref</description>
    <project_id>{}</project_id>
    <reporter id="1">administrator</reporter>
    <duplicate_id>{}</duplicate_id>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
    <summary>External ref skipped</summary>
  </issue>
</mantis>"##,
        proj_id, existing_bug
    );
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/rest/issues/import/xml")
                .header("authorization", format!("Bearer {}", admin_tok))
                .body(Body::from(external_ref_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json_resp: Value = serde_json::from_slice(&body).unwrap();
    let imported_id = json_resp["issues"][0]["id"].as_i64().unwrap();
    assert_eq!(db.get_bug(imported_id).unwrap().unwrap().duplicate_id, 0);
    assert!(db.list_bug_relationships(imported_id).unwrap().is_empty());
    let warnings = json_resp["warnings"].as_array().unwrap();
    assert!(!warnings.is_empty());
}

#[tokio::test]
async fn php_export_preserves_nested_records_and_visibility() {
    let db = Db::open_in_memory().unwrap();
    let pid = db.create_project("Target", 10, 10, "", true).unwrap();
    db.add_category(pid, "UI", 0).unwrap();
    let cf = db
        .create_custom_field("Customer", 0, "", "", "", 0, 0, false, false, true, true)
        .unwrap();
    db.link_custom_field_to_project(cf, pid, 0).unwrap();
    let viewer = db
        .create_user(
            "reader",
            "Reader",
            "reader@example.org",
            "password",
            10,
            true,
            false,
        )
        .unwrap();
    let token = db.create_api_token(1, "admin").unwrap().1;
    let read = db.create_api_token(viewer, "read").unwrap().1;
    let app = build_router(db.clone());
    let res = app
        .clone()
        .oneshot(
            Request::post(format!("/api/rest/issues/xml?project_id={pid}"))
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/xml")
                .body(Body::from(include_str!("fixtures/mantis-2.28.4.xml")))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 100000).await.unwrap();
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let id = db.list_bugs(pid, 0, 5).unwrap()[0].id;
    let private_xml = include_str!("fixtures/mantis-2.28.4.xml")
        .replace("<due_date>1</due_date>", "<due_date>1893456000</due_date>")
        .replace(
            "<view_state id=\"10\">public",
            "<view_state id=\"50\">private",
        )
        .replace("sample.txt", "restricted.txt")
        .replace("SGVsbG8=", "YWJjZGU=");
    let response = app
        .clone()
        .oneshot(
            Request::post(format!("/api/rest/issues/xml?project_id={pid}"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(private_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    for (key, visible) in [(&token, true), (&read, false)] {
        let response = app
            .clone()
            .oneshot(
                Request::get(format!("/api/rest/issues/xml?project_id={pid}"))
                    .header("authorization", format!("Bearer {key}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 100000)
            .await
            .unwrap();
        let xml = std::str::from_utf8(&bytes).unwrap();
        for marker in ["restricted.txt", "YWJjZGU=", "1893456000"] {
            assert_eq!(xml.contains(marker), visible, "{marker}");
        }
    }
    for (key, count) in [(token, 1), (read, 0)] {
        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/rest/issues/{id}/xml"))
                    .header("authorization", format!("Bearer {key}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let data = axum::body::to_bytes(res.into_body(), 100000).await.unwrap();
        let doc = parse_mantis_xml(std::str::from_utf8(&data).unwrap()).unwrap();
        let issue = &doc.issues[0];
        assert_eq!(issue.project_raw, "Target");
        assert_eq!(issue.children.notes.len(), count);
        assert_eq!(issue.children.attachments[0].data, b"Hello");
        if count == 1 {
            assert!(std::str::from_utf8(&data)
                .unwrap()
                .contains(r#"<view_state id="50">50</view_state>"#));
            assert_eq!(issue.children.fields[0].value, "QA & Test");
        }
    }
}

#[tokio::test]
async fn test_phase5_xml_export_hides_inaccessible_duplicate_targets() {
    let db = Db::open_in_memory().unwrap();
    let pub_proj = db
        .create_project("XmlHiddenDupPub", 10, VIEW_STATE_PUBLIC, "Public", true)
        .unwrap();
    let priv_proj = db
        .create_project("XmlHiddenDupPriv", 10, VIEW_STATE_PRIVATE, "Private", true)
        .unwrap();

    let viewer_id = db
        .create_user(
            "dup_viewer",
            "Dup Viewer",
            "dupviewer@xml.test",
            "pass123",
            10,
            true,
            false,
        )
        .unwrap();
    let reporter_id = db
        .create_user(
            "dup_reporter",
            "Dup Reporter",
            "duprep@xml.test",
            "pass123",
            25,
            true,
            false,
        )
        .unwrap();
    let other_rep_id = db
        .create_user(
            "dup_other",
            "Other Reporter",
            "dupother@xml.test",
            "pass123",
            25,
            true,
            false,
        )
        .unwrap();

    let (_, admin_tok) = db.create_api_token(1, "admin").unwrap();
    let (_, viewer_tok) = db.create_api_token(viewer_id, "viewer").unwrap();
    let (_, rep_tok) = db.create_api_token(reporter_id, "rep").unwrap();

    let hidden_priv_bug = db
        .create_bug(
            pub_proj,
            other_rep_id,
            1,
            "Hidden private duplicate target",
            "Secret target",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PRIVATE,
        )
        .unwrap();
    let hidden_proj_bug = db
        .create_bug(
            priv_proj,
            1,
            1,
            "Hidden project duplicate target",
            "Private project target",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();
    let visible_target_bug = db
        .create_bug(
            pub_proj,
            other_rep_id,
            1,
            "Visible duplicate target",
            "Public target",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();

    let pub_dup_of_priv = db
        .create_bug(
            pub_proj,
            reporter_id,
            1,
            "Public bug duplicating private issue",
            "Desc 1",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();
    db.add_bug_relationship(pub_dup_of_priv, hidden_priv_bug, 1)
        .unwrap();

    let pub_dup_of_priv_proj = db
        .create_bug(
            pub_proj,
            reporter_id,
            1,
            "Public bug duplicating private project issue",
            "Desc 2",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();
    db.add_bug_relationship(pub_dup_of_priv_proj, hidden_proj_bug, 1)
        .unwrap();

    let pub_dup_of_visible = db
        .create_bug(
            pub_proj,
            reporter_id,
            1,
            "Public bug duplicating visible issue",
            "Desc 3",
            "",
            "",
            30,
            50,
            70,
            "",
            "",
            "",
            "",
            VIEW_STATE_PUBLIC,
        )
        .unwrap();
    db.add_bug_relationship(pub_dup_of_visible, visible_target_bug, 1)
        .unwrap();

    let app = build_router(db);

    for tok in [&viewer_tok, &rep_tok] {
        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/rest/issues/xml?project_id={pub_proj}"))
                    .header("authorization", format!("Bearer {tok}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let xml = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(!xml.contains(&format!("<duplicate_id>{hidden_priv_bug}</duplicate_id>")));
        assert!(!xml.contains(&format!("<duplicate_id>{hidden_proj_bug}</duplicate_id>")));

        let parsed = parse_mantis_xml(&xml).unwrap();
        let by_id: std::collections::HashMap<i64, i64> = parsed
            .issues
            .iter()
            .map(|i| (i.source_id, i.duplicate_id))
            .collect();
        assert_eq!(by_id.get(&pub_dup_of_priv), Some(&0));
        assert_eq!(by_id.get(&pub_dup_of_priv_proj), Some(&0));
        assert_eq!(by_id.get(&pub_dup_of_visible), Some(&visible_target_bug));

        for hidden_parent in [pub_dup_of_priv, pub_dup_of_priv_proj] {
            let single = app
                .clone()
                .oneshot(
                    Request::get(format!("/api/rest/issues/{hidden_parent}/xml"))
                        .header("authorization", format!("Bearer {tok}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(single.status(), StatusCode::OK);
            let single_bytes = axum::body::to_bytes(single.into_body(), 1024 * 1024)
                .await
                .unwrap();
            let single_xml = String::from_utf8(single_bytes.to_vec()).unwrap();
            assert!(!single_xml.contains("<duplicate_id>"));
        }
    }

    let admin_res = app
        .oneshot(
            Request::get(format!("/api/rest/issues/xml?project_id={pub_proj}"))
                .header("authorization", format!("Bearer {admin_tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(admin_res.status(), StatusCode::OK);
    let admin_bytes = axum::body::to_bytes(admin_res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let admin_parsed = parse_mantis_xml(std::str::from_utf8(&admin_bytes).unwrap()).unwrap();
    let admin_dups: std::collections::HashMap<i64, i64> = admin_parsed
        .issues
        .iter()
        .map(|i| (i.source_id, i.duplicate_id))
        .collect();
    assert_eq!(admin_dups.get(&pub_dup_of_priv), Some(&hidden_priv_bug));
    assert_eq!(
        admin_dups.get(&pub_dup_of_priv_proj),
        Some(&hidden_proj_bug)
    );
    assert_eq!(
        admin_dups.get(&pub_dup_of_visible),
        Some(&visible_target_bug)
    );
}

#[tokio::test]
async fn test_phase5_xml_export_hides_private_note_and_author() {
    let db = Db::open_in_memory().unwrap();
    let proj_id = db
        .create_project("XmlNotePrivacy", 10, VIEW_STATE_PUBLIC, "Notes", true)
        .unwrap();

    let viewer_id = db
        .create_user(
            "note_viewer",
            "Note Viewer",
            "noteviewer@xml.test",
            "pass123",
            10,
            true,
            false,
        )
        .unwrap();
    let pub_author_id = db
        .create_user(
            "public_note_author",
            "Public Note Author",
            "pubnote@xml.test",
            "pass123",
            25,
            true,
            false,
        )
        .unwrap();
    let priv_author_id = db
        .create_user(
            "secret_note_author",
            "Secret Note Author",
            "privnote@xml.test",
            "pass123",
            55,
            true,
            false,
        )
        .unwrap();

    let (_, admin_tok) = db.create_api_token(1, "admin").unwrap();
    let (_, viewer_tok) = db.create_api_token(viewer_id, "viewer").unwrap();

    let import_xml = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<mantis version="2.28.4" urlbase="http://localhost/" issuelink="#" notelink="~" format="1">
  <issue>
    <id>901</id>
    <description>Issue with public and private notes</description>
    <project_id>{proj_id}</project_id>
    <reporter id="1">administrator</reporter>
    <date_submitted>1700000000</date_submitted>
    <last_updated>1700000000</last_updated>
    <view_state>10</view_state>
    <summary>Note author privacy test</summary>
    <bugnotes>
      <bugnote>
        <id>1</id>
        <reporter id="{pub_author_id}">public_note_author</reporter>
        <note>Public note body</note>
        <view_state id="10">10</view_state>
        <date_submitted>1700000010</date_submitted>
        <last_modified>1700000010</last_modified>
      </bugnote>
      <bugnote>
        <id>2</id>
        <reporter id="{priv_author_id}">secret_note_author</reporter>
        <note>Confidential private note body</note>
        <view_state id="50">50</view_state>
        <date_submitted>1700000020</date_submitted>
        <last_modified>1700000020</last_modified>
      </bugnote>
    </bugnotes>
  </issue>
</mantis>"##
    );

    let app = build_router(db);
    let import_res = app
        .clone()
        .oneshot(
            Request::post(format!("/api/rest/issues/import/xml?project_id={proj_id}"))
                .header("authorization", format!("Bearer {admin_tok}"))
                .header("content-type", "application/xml")
                .body(Body::from(import_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(import_res.status(), StatusCode::CREATED);
    let import_bytes = axum::body::to_bytes(import_res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let import_json: Value = serde_json::from_slice(&import_bytes).unwrap();
    let issue_id = import_json["issues"][0]["id"].as_i64().unwrap();

    for uri in [
        format!("/api/rest/issues/{issue_id}/xml"),
        format!("/api/rest/issues/xml?project_id={proj_id}"),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::get(uri)
                    .header("authorization", format!("Bearer {viewer_tok}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let xml = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(xml.contains("public_note_author"));
        assert!(xml.contains("Public note body"));
        assert!(!xml.contains("secret_note_author"));
        assert!(!xml.contains("Confidential private note body"));
        assert!(!xml.contains(&format!(r#"<reporter id="{priv_author_id}">"#)));

        let parsed = parse_mantis_xml(&xml).unwrap();
        assert_eq!(parsed.issues.len(), 1);
        assert_eq!(parsed.issues[0].children.notes.len(), 1);
        assert_eq!(parsed.issues[0].children.notes[0].author.id, pub_author_id);
        assert_eq!(
            parsed.issues[0].children.notes[0].author.name,
            "public_note_author"
        );
        assert_eq!(parsed.issues[0].children.notes[0].text, "Public note body");
    }

    let admin_res = app
        .oneshot(
            Request::get(format!("/api/rest/issues/{issue_id}/xml"))
                .header("authorization", format!("Bearer {admin_tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(admin_res.status(), StatusCode::OK);
    let admin_bytes = axum::body::to_bytes(admin_res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let admin_xml = String::from_utf8(admin_bytes.to_vec()).unwrap();
    assert!(admin_xml.contains("secret_note_author"));
    assert!(admin_xml.contains("Confidential private note body"));
    let admin_parsed = parse_mantis_xml(&admin_xml).unwrap();
    assert_eq!(admin_parsed.issues[0].children.notes.len(), 2);
}

#[tokio::test]
async fn disabled_note_author_and_oversized_export() {
    let db = Db::open_in_memory().unwrap();
    let pid = db.create_project("Limits", 10, 10, "", true).unwrap();
    db.create_user(
        "inactive",
        "Inactive",
        "off@example.org",
        "password",
        25,
        false,
        false,
    )
    .unwrap();
    let token = db.create_api_token(1, "admin").unwrap().1;
    let app = build_router(db.clone());
    let fixture = include_str!("fixtures/mantis-2.28.4.xml");
    let xml = format!(
        "{}{}",
        fixture.split("<custom_fields>").next().unwrap(),
        &fixture[fixture.find("<bugnotes>").unwrap()..]
    )
    .replace("administrator", "inactive");
    let res = app
        .clone()
        .oneshot(
            Request::post(format!("/api/rest/issues/xml?project_id={pid}"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = db.list_bugs(pid, 0, 1).unwrap()[0].id;
    assert_eq!(db.list_bugnotes(id, 90).unwrap()[0].reporter_id, 1);
    db.conn()
        .execute(
            "UPDATE mantis_bug_file_table SET filesize=?1 WHERE bug_id=?2",
            rusqlite::params![i64::MAX, id],
        )
        .unwrap();
    let res = app
        .oneshot(
            Request::get(format!("/api/rest/issues/{id}/xml"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body = axum::body::to_bytes(res.into_body(), 4096).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["issue_id"],
        id
    );
}
