use super::*;
use crate::models::{
    Config, EmailNotificationMatrix, User, WorkflowThresholds, WorkflowTransitions,
};

fn make_ctx(access_level: i32) -> AuthContext {
    AuthContext {
        user: User {
            id: 1,
            username: "admin".to_string(),
            realname: "Admin".to_string(),
            email: "admin@example.com".to_string(),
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
        active_project_id: 0,
        visible_projects: vec![],
        impersonator: None,
        maintenance_mode: false,
    }
}

#[test]
fn test_render_permissions_report_single_nav_tabs_and_no_inline_js() {
    let ctx = make_ctx(90);
    let html = render_permissions_report_page(
        &ctx,
        0,
        "All Projects",
        &WorkflowThresholds::default(),
        None,
        None,
    )
    .0;
    assert_eq!(html.matches(r#"class="nav-tabs""#).count(), 1);
    assert_eq!(html.matches(r#"class="sub-nav-tabs""#).count(), 1);
    assert!(html.contains("Permissions Report"));
    assert!(!html.contains("<script>"));
    assert!(!html.contains("onclick="));
}

#[test]
fn test_render_config_report_masks_sensitive_keys_and_no_nested_forms() {
    let ctx = make_ctx(90);
    let configs = vec![
        Config {
            config_id: "jira_api_token".to_string(),
            project_id: 0,
            user_id: 0,
            access_reqd: 90,
            config_type: CONFIG_TYPE_STRING,
            value: "super-secret-token-value".to_string(),
        },
        Config {
            config_id: "custom_banner".to_string(),
            project_id: 0,
            user_id: 0,
            access_reqd: 90,
            config_type: CONFIG_TYPE_STRING,
            value: "Hello <World>".to_string(),
        },
    ];
    let html = render_config_report_page(&ctx, &configs, &[], &[], None, None, "", None, None).0;
    assert!(!html.contains("super-secret-token-value"));
    assert!(html.contains("Hello &lt;World&gt;"));
    assert_eq!(html.matches(r#"class="nav-tabs""#).count(), 1);
    assert_eq!(html.matches(r#"class="sub-nav-tabs""#).count(), 1);
}

#[test]
fn test_render_workflow_and_email_pages() {
    let ctx = make_ctx(70);
    let wt_html = render_work_threshold_page(
        &ctx,
        1,
        "Alpha",
        &WorkflowThresholds::default(),
        Some("Saved"),
        None,
    )
    .0;
    assert!(wt_html.contains("Workflow Thresholds"));
    assert!(!wt_html.contains("/adm_config_report"));

    let wf_html = render_workflow_transitions_page(
        &ctx,
        1,
        "Alpha",
        &WorkflowTransitions::default(),
        &WorkflowThresholds::default(),
        None,
        None,
    )
    .0;
    assert!(wf_html.contains("trans_10_50"));

    let em_html = render_email_notifications_page(
        &ctx,
        1,
        "Alpha",
        &EmailNotificationMatrix::default(),
        None,
        None,
    )
    .0;
    assert!(em_html.contains("email_new_reporter"));
}
