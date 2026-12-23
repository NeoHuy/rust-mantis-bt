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
        active_project_id: 0,
        visible_projects: vec![],
        impersonator: None,
        maintenance_mode: false,
    }
}

#[test]
fn test_render_account_prefs_single_subnav_and_no_inline_js() {
    let ctx = make_ctx(25);
    let html = render_account_prefs_page(&ctx, &UserPref::default(), None, None).0;
    assert_eq!(html.matches(r#"class="sub-nav-tabs""#).count(), 1);
    assert!(!html.contains(r#"class="nav-tabs""#));
    assert!(html.contains("Account Preferences"));
    assert!(!html.contains("<script>"));
    assert!(!html.contains("onclick="));
}

#[test]
fn test_render_profiles_personal_and_global_tabs() {
    let ctx = make_ctx(70);
    let personal = render_profiles_page(&ctx, &[], false, None, None).0;
    assert_eq!(personal.matches(r#"class="sub-nav-tabs""#).count(), 1);
    assert!(!personal.contains(r#"class="nav-tabs""#));

    let global = render_profiles_page(&ctx, &[], true, None, None).0;
    assert_eq!(global.matches(r#"class="nav-tabs""#).count(), 1);
    assert!(!global.contains(r#"class="sub-nav-tabs""#));
}
