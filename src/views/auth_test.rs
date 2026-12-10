use super::*;
use crate::models::User;

#[test]
fn test_render_login_page_default() {
    let out = render_login_page(None, true);
    let html = out.0;
    assert!(html.contains("<title>Login - MantisBT</title>"));
    assert!(html.contains(r#"class="login-layout light-login""#));
    assert!(html.contains(r#"src="/assets/mantis_logo.png""#));
    assert!(html.contains(r#"action="/login""#));
    assert!(html.contains(r#"name="username""#));
    assert!(html.contains(r#"name="password""#));
    assert!(html.contains(r#"name="perm_login""#));
    assert!(html.contains("fa-user"));
    assert!(html.contains("fa-lock"));
    assert!(html.contains("btn-login-charcoal"));
    assert!(html.contains("Remember my login on this browser"));
    assert!(html.contains("/signup_page"));
}

#[test]
fn test_render_login_page_with_error() {
    let out = render_login_page(Some("Invalid username or password."), false);
    let html = out.0;
    assert!(html.contains("<title>Login Failed - MantisBT</title>"));
    assert!(html.contains(r#"class="flash-error""#));
    assert!(html.contains("Invalid username or password."));
    assert!(!html.contains("/signup_page"));
}

#[test]
fn test_render_signup_page() {
    let out = render_signup_page(None, "user1", "Real Name", "user1@example.com");
    let html = out.0;
    assert!(html.contains("<title>Create New Account - MantisBT</title>"));
    assert!(html.contains(r#"class="login-layout light-login""#));
    assert!(html.contains(r#"action="/signup""#));
    assert!(html.contains("fa-envelope"));
    assert!(html.contains("value=\"user1\""));
    assert!(html.contains("value=\"Real Name\""));
    assert!(html.contains("value=\"user1@example.com\""));
}

#[test]
fn test_render_signup_disabled_page() {
    let out = render_signup_disabled_page();
    let html = out.0;
    assert!(html.contains("<title>Registration Disabled - MantisBT</title>"));
    assert!(html.contains("User registration is currently disabled."));
}

#[test]
fn test_render_signup_success_page() {
    let out = render_signup_success_page("testuser");
    let html = out.0;
    assert!(html.contains("<title>Registration Successful - MantisBT</title>"));
    assert!(html.contains(r#"class="login-layout light-login""#));
    assert!(html.contains(r#"src="/assets/mantis_logo.png""#));
    assert!(html.contains("Account created successfully!"));
    assert!(html.contains("testuser"));
    assert!(html.contains("http-equiv=\"refresh\" content=\"5;url=/my_view_page\""));
    assert!(html.contains("Go to Dashboard Now"));
    assert!(html.contains("href=\"/my_view_page\""));
    assert!(html.contains("id=\"countdown\""));
    assert!(html.contains(r#"data-redirect-url="/my_view_page""#));
    assert!(html.contains(r#"data-redirect-seconds="5""#));
    assert!(html.contains(r#"src="/assets/mantis.js?v="#));
    assert!(!html.contains("<script>"));
}

#[test]
fn test_render_account_page() {
    let user = User {
        id: 1,
        username: "alice".to_string(),
        realname: "Alice Smith".to_string(),
        email: "alice@example.com".to_string(),
        password: "hash".to_string(),
        enabled: 1,
        protected: 0,
        access_level: 55, // Developer
        login_count: 3,
        lost_password_request_count: 0,
        failed_login_count: 0,
        cookie_string: "c1".to_string(),
        last_visit: 0,
        date_created: 0,
    };
    let ctx = AuthContext {
        user,
        active_project_id: 0,
        visible_projects: vec![],
        impersonator: None,
        maintenance_mode: false,
    };

    let out = render_account_page(&ctx, Some("Account updated"));
    let html = out.0;
    assert!(html.contains("Edit Account"));
    assert!(html.contains("Alice Smith"));
    assert!(html.contains("alice@example.com"));
    assert!(html.contains("developer"));
    assert!(html.contains("Account updated"));
    assert_eq!(html.matches(r#"class="sub-nav-tabs""#).count(), 1);
    assert!(html.contains(r#"href="/account_page""#));
    assert!(html.contains(r#"href="/api_tokens_page""#));
    assert!(!html.contains("style="));
}

#[test]
fn test_auth_views_no_inline_styles_or_inline_scripts() {
    let disabled = render_signup_disabled_page().0;
    assert!(!disabled.contains("style="));
    assert!(!disabled.contains("<script>"));

    let success = render_signup_success_page("alice").0;
    assert!(!success.contains("style="));
    assert!(!success.contains("<script>"));
    assert!(success.contains(r#"data-redirect-url="/my_view_page""#));
    assert!(success.contains("/assets/mantis.js"));
}
