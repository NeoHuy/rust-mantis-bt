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
    let html =
        render_config_report_page(&ctx, &configs, &[], &[], None, None, "", true, None, None).0;
    assert!(!html.contains("super-secret-token-value"));
    assert!(html.contains("Hello &lt;World&gt;"));
    assert_eq!(html.matches(r#"class="nav-tabs""#).count(), 1);
    assert_eq!(html.matches(r#"class="sub-nav-tabs""#).count(), 1);
}

#[tokio::test]
async fn test_render_config_report_signup_toggle_states_and_i18n() {
    let ctx = make_ctx(90);

    // Enabled state (English)
    let html_on =
        render_config_report_page(&ctx, &[], &[], &[], None, None, "", true, None, None).0;
    assert!(html_on.contains(r#"action="/adm_config_signup_toggle""#));
    assert!(html_on.contains(r#"name="allow_signup""#));
    assert!(html_on.contains(r#"id="allow_signup_toggle" name="allow_signup" value="1" checked"#));
    assert!(html_on.contains("Allow account self-registration"));
    assert!(html_on.contains(r#"<span class="badge badge-success">Enabled</span>"#));
    assert!(!html_on.contains("<script>"));
    assert!(!html_on.contains("onclick="));

    // Disabled state (English)
    let html_off =
        render_config_report_page(&ctx, &[], &[], &[], None, None, "", false, None, None).0;
    assert!(html_off.contains(r#"action="/adm_config_signup_toggle""#));
    assert!(html_off.contains(r#"id="allow_signup_toggle" name="allow_signup" value="1">"#));
    assert!(!html_off.contains(r#"id="allow_signup_toggle" name="allow_signup" value="1" checked"#));
    assert!(html_off.contains(r#"<span class="badge badge-danger">Disabled</span>"#));

    // Vietnamese locale rendering
    let html_vi = crate::views::locale::LANGUAGE
        .scope("vi", async {
            render_config_report_page(&ctx, &[], &[], &[], None, None, "", true, None, None).0
        })
        .await;
    assert!(html_vi.contains("Cho phép tự đăng ký tài khoản"));
    assert!(html_vi.contains(r#"<span class="badge badge-success">Đã bật</span>"#));

    let html_vi_off = crate::views::locale::LANGUAGE
        .scope("vi", async {
            render_config_report_page(&ctx, &[], &[], &[], None, None, "", false, None, None).0
        })
        .await;
    assert!(html_vi_off.contains("Cho phép tự đăng ký tài khoản"));
    assert!(html_vi_off.contains(r#"<span class="badge badge-danger">Đã tắt</span>"#));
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
