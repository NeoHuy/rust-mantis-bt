use super::*;
use crate::models::User;

fn make_ctx(access_level: i32) -> AuthContext {
    AuthContext {
        user: User {
            id: 1,
            username: "tester".to_string(),
            realname: "Tester".to_string(),
            email: "tester@example.com".to_string(),
            password: String::new(),
            enabled: 1,
            protected: 0,
            access_level,
            login_count: 1,
            lost_password_request_count: 0,
            failed_login_count: 0,
            cookie_string: "cookie".to_string(),
            last_visit: 0,
            date_created: 0,
        },
        active_project_id: 1,
        visible_projects: vec![],
        impersonator: None,
        maintenance_mode: false,
    }
}

#[test]
fn test_render_proj_doc_pages_escape_and_no_inline_js() {
    let ctx = make_ctx(55);
    let file = ProjectFile {
        id: 10,
        project_id: 1,
        title: "Spec <v1>".to_string(),
        description: "Desc".to_string(),
        diskfile: String::new(),
        filename: "spec.txt".to_string(),
        folder: String::new(),
        filesize: 123,
        file_type: "text/plain".to_string(),
        date_added: 1700000000,
        user_id: 1,
    };
    let html = render_proj_doc_page(&ctx, 1, "Alpha", &[file], true, None, None).0;
    assert!(html.contains("Spec &lt;v1&gt;"));
    assert!(html.contains("/proj_doc_download/10"));
    assert!(!html.contains("<script>"));
    assert!(!html.contains("onclick="));
}

#[test]
fn test_proj_doc_does_not_trigger_manage_tabs_or_sidebar() {
    let mut ctx = make_ctx(90);
    ctx.visible_projects.push((
        crate::models::Project {
            id: 1,
            name: "Alpha".to_string(),
            status: 10,
            enabled: 1,
            view_state: 10,
            access_min: 10,
            description: String::new(),
            category_id: 1,
            inherit_global: 1,
        },
        0,
    ));
    let html = render_proj_doc_page(&ctx, 1, "Alpha", &[], true, Some("Uploaded"), None).0;
    assert!(!html.contains(r#"class="nav-tabs""#));
    assert!(html.contains(r#"class="flash-message""#));
    assert!(html.contains(r#"<li class="active"><a href="/proj_doc_page" title="Docs">"#));
    assert!(!html.contains(r#"<li class="active"><a href="/manage_overview_page" title="Manage">"#));
}
