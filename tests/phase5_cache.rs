use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use rust_mantis_bt::{build_router, db::Db};
use tower::ServiceExt;

#[tokio::test]
async fn conditional_get_rechecks_access_and_representation() {
    let db = Db::open_in_memory().unwrap();
    let (id, token) = db.create_api_token(1, "cache").unwrap();
    let app = build_router(db.clone());
    let fetch = |validator: &str| {
        app.clone().oneshot(
            Request::builder()
                .uri("/api/rest/projects")
                .header("authorization", format!("Bearer {token}"))
                .header("if-none-match", validator)
                .body(Body::empty())
                .unwrap(),
        )
    };
    let first = fetch("").await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let tag = first.headers()["etag"].to_str().unwrap();
    let cached = fetch(&format!("W/{tag}")).await.unwrap();
    assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(cached.headers()["etag"], tag);
    assert!(axum::body::to_bytes(cached.into_body(), 0)
        .await
        .unwrap()
        .is_empty());
    db.create_project("Cache", 10, 10, "Changed", true).unwrap();
    assert_eq!(fetch(tag).await.unwrap().status(), StatusCode::OK);
    db.revoke_api_token(id, 1).unwrap();
    assert_eq!(fetch("*").await.unwrap().status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn openapi_describes_issue_endpoints_and_bearer_auth() {
    let app = build_router(Db::open_in_memory().unwrap());
    let res = app
        .oneshot(Request::get("/openapi.json").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let spec: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(res.into_body(), 1_000_000)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        spec["components"]["securitySchemes"]["bearerAuth"]["scheme"],
        "bearer"
    );
    assert!(spec["paths"]["/api/rest/issues/{id}"]["patch"]["requestBody"].is_object());
    assert!(spec["paths"]["/api/rest/issues"]["get"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["name"] == "page_size"));
}

#[tokio::test]
async fn every_documented_operation_is_routed_and_requires_authentication() {
    let app = build_router(Db::open_in_memory().unwrap());
    let spec: serde_json::Value =
        serde_json::from_str(include_str!("../assets/openapi.json")).unwrap();
    let mut ids = std::collections::HashSet::new();
    for (path, ops) in spec["paths"].as_object().unwrap() {
        let uri = path
            .split('/')
            .map(|s| if s.starts_with('{') { "1" } else { s })
            .collect::<Vec<_>>()
            .join("/");
        for (method, op) in ops.as_object().unwrap() {
            assert!(ids.insert(op["operationId"].as_str().unwrap()));
            let request = Request::builder()
                .method(method.to_ascii_uppercase().as_str())
                .uri(&uri)
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {uri}"
            );
        }
    }
}
