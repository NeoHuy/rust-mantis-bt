use crate::auth::AuthContext;
use crate::models::AccessLevel;
use crate::views::html_escape;
use crate::views::layout::{render_layout, render_unauthenticated_layout};
use axum::response::Html;

pub fn render_login_page(flash_error: Option<&str>, allow_signup: bool) -> Html<String> {
    let signup_toolbar = if allow_signup {
        if crate::views::locale::language() == "vi" {
            r#"<div class="login-toolbar flex justify-between gap-2"><a href="/signup_page"><i class="fa fa-arrow-right" aria-hidden="true"></i> Đăng ký tài khoản</a><a href="/lost_pwd_page">Quên mật khẩu?</a></div>"#
        } else {
            r#"<div class="login-toolbar flex justify-between gap-2"><a href="/signup_page"><i class="fa fa-arrow-right" aria-hidden="true"></i> Signup for a new account</a><a href="/lost_pwd_page">Lost your password?</a></div>"#
        }
    } else {
        if crate::views::locale::language() == "vi" {
            r#"<div class="login-toolbar"><a href="/lost_pwd_page">Quên mật khẩu?</a></div>"#
        } else {
            r#"<div class="login-toolbar"><a href="/lost_pwd_page">Lost your password?</a></div>"#
        }
    };

    let form_html = format!(
        r#"
    <div class="login-box">
        <div class="login-header">
            <i class="fa fa-sign-in" aria-hidden="true"></i>
            <span>{i18n_login}</span>
        </div>
        <div class="login-body">
            <form method="POST" action="/login">
                <div class="login-field">
                    <label for="username">{i18n_username}</label>
                    <span class="input-icon input-icon-right">
                        <input type="text" name="username" id="username" placeholder="{i18n_username}" autofocus required />
                        <i class="ace-icon fa fa-user" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-field">
                    <label for="password">{i18n_password}</label>
                    <span class="input-icon input-icon-right">
                        <input type="password" name="password" id="password" placeholder="{i18n_password}" required />
                        <i class="ace-icon fa fa-lock" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-submit-row">
                    <label class="inline-flex items-center cursor-pointer text-xs text-neutral-600">
                        <input type="checkbox" name="perm_login" value="1" checked /> {i18n_remember_my_login_on_this_browser}
                    </label>
                    <button type="submit" class="btn-login-charcoal">
                        <i class="fa fa-key" aria-hidden="true"></i> {i18n_login}
                    </button>
                </div>
            </form>
        </div>
        {signup_toolbar}
    </div>
    "#,
        signup_toolbar = signup_toolbar,
        i18n_login = crate::views::locale::tr("Login"),
        i18n_username = crate::views::locale::tr("Username"),
        i18n_password = crate::views::locale::tr("Password"),
        i18n_remember_my_login_on_this_browser =
            crate::views::locale::tr("Remember my login on this browser"),
    );

    let title = if flash_error.is_some() {
        "Login Failed"
    } else {
        "Login"
    };

    render_unauthenticated_layout(title, flash_error, &form_html)
}

pub fn render_signup_page(
    flash_error: Option<&str>,
    username: &str,
    realname: &str,
    email: &str,
) -> Html<String> {
    let form_html = format!(
        r#"
    <div class="login-box">
        <div class="login-header">
            <i class="fa fa-users" aria-hidden="true"></i>
            <span>{i18n_create_new_account}</span>
        </div>
        <div class="login-body">
            <form method="POST" action="/signup">
                <div class="login-field">
                    <label for="username">{i18n_username}</label>
                    <span class="input-icon input-icon-right">
                        <input type="text" name="username" id="username" value="{}" placeholder="Username" autofocus required />
                        <i class="ace-icon fa fa-user" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-field">
                    <label for="realname">{i18n_real_name}</label>
                    <span class="input-icon input-icon-right">
                        <input type="text" name="realname" id="realname" value="{}" placeholder="Real Name (optional)" />
                        <i class="ace-icon fa fa-id-card-o" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-field">
                    <label for="email">Email *</label>
                    <span class="input-icon input-icon-right">
                        <input type="email" name="email" id="email" value="{}" placeholder="Email Address" required />
                        <i class="ace-icon fa fa-envelope" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-field">
                    <label for="password">{i18n_password_min_6_chars}</label>
                    <span class="input-icon input-icon-right">
                        <input type="password" name="password" id="password" placeholder="Password" required />
                        <i class="ace-icon fa fa-lock" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-field">
                    <label for="password_confirm">{i18n_confirm_password}</label>
                    <span class="input-icon input-icon-right">
                        <input type="password" name="password_confirm" id="password_confirm" placeholder="Confirm Password" required />
                        <i class="ace-icon fa fa-retweet" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-submit-row">
                    <span></span>
                    <button type="submit" class="btn-login-charcoal">
                        <i class="fa fa-user-plus" aria-hidden="true"></i> {i18n_sign_up}
                    </button>
                </div>
            </form>
        </div>
        <div class="login-toolbar">
            <a href="/login"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_already_have_an_account_sign_in}</a>
        </div>
    </div>
    "#,
        html_escape(username),
        html_escape(realname),
        html_escape(email),
        i18n_create_new_account = crate::views::locale::tr("Create New Account"),
        i18n_username = crate::views::locale::tr("Username *"),
        i18n_real_name = crate::views::locale::tr("Real Name"),
        i18n_password_min_6_chars = crate::views::locale::tr("Password * (min 6 chars)"),
        i18n_confirm_password = crate::views::locale::tr("Confirm Password *"),
        i18n_sign_up = crate::views::locale::tr("Sign Up"),
        i18n_already_have_an_account_sign_in =
            crate::views::locale::tr("Already have an account? Sign In"),
    );

    let title = if flash_error.is_some() {
        "Sign Up Failed"
    } else {
        "Create New Account"
    };

    render_unauthenticated_layout(title, flash_error, &form_html)
}

pub fn render_signup_disabled_page() -> Html<String> {
    render_unauthenticated_layout(
        "Registration Disabled",
        Some("User registration is currently disabled."),
        if crate::views::locale::language() == "vi" {
            r#"<div class="login-box"><div class="login-body text-center"><p>Đăng ký tài khoản hiện bị tắt.</p><p class="mt-3.5"><a href="/login" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> Quay lại đăng nhập</a></p></div></div>"#
        } else {
            r#"<div class="login-box"><div class="login-body text-center"><p>User registration is currently disabled.</p><p class="mt-3.5"><a href="/login" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> Back to Login</a></p></div></div>"#
        },
    )
}

pub fn render_signup_success_page(username: &str) -> Html<String> {
    let content = format!(
        r#"
    <div class="login-box" data-redirect-url="/my_view_page" data-redirect-seconds="5">
        <div class="login-header !bg-[#629b58] !text-white">
            <i class="fa fa-check-circle" aria-hidden="true"></i>
            <span>{i18n_registration_successful}</span>
        </div>
        <div class="login-body text-center px-5 py-6">
            <p class="text-[15px] font-semibold text-[#3c763d] mb-3">
                {i18n_account_created_successfully}
            </p>
            <p class="text-gray-600 mb-4">
                {i18n_you_are_now_logged_in_as} <strong>{}</strong>.
            </p>
            <p class="text-gray-500 text-[13px] mb-5">
                {i18n_you_will_be_redirected_to_the_dashb} <span id="countdown" data-redirect-countdown class="font-bold text-[#337ab7]">5</span> {i18n_seconds}
            </p>
            <div>
                <a href="/my_view_page" class="btn-login-charcoal no-underline inline-block">
                    {i18n_go_to_dashboard_now_rarr}
                </a>
            </div>
        </div>
    </div>
    "#,
        html_escape(username),
        i18n_registration_successful = crate::views::locale::tr("Registration Successful"),
        i18n_account_created_successfully =
            crate::views::locale::tr("Account created successfully!"),
        i18n_you_are_now_logged_in_as = crate::views::locale::tr("You are now logged in as"),
        i18n_you_will_be_redirected_to_the_dashb =
            crate::views::locale::tr("You will be redirected to the dashboard in"),
        i18n_seconds = crate::views::locale::tr("seconds..."),
        i18n_go_to_dashboard_now_rarr = crate::views::locale::tr("Go to Dashboard Now &rarr;"),
    );

    let asset_ver = env!("CARGO_PKG_VERSION");
    let lang = crate::views::locale::language();
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
    <meta charset="utf-8">
    <meta http-equiv="refresh" content="5;url=/my_view_page">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>{i18n_registration_successful_mantisbt}</title>
    <link rel="icon" type="image/png" href="/images/mantis_logo.png">
    <link rel="stylesheet" href="/assets/tailwind.css?v={asset_ver}">
    <link rel="stylesheet" href="/assets/font-awesome.min.css?v={asset_ver}">
    <script src="/assets/mantis.js?v={asset_ver}" defer></script>
</head>
<body class="login-layout light-login">
    <div class="login-container">
        <div class="login-logo-title">
            <img src="/assets/mantis_logo.png" alt="MantisBT Logo" class="login-logo">
        </div>
        {}
    </div>
</body>
</html>"#,
        content,
        i18n_registration_successful_mantisbt =
            crate::views::locale::tr("Registration Successful - MantisBT"),
    );

    Html(html)
}

pub fn render_account_page(ctx: &AuthContext, flash: Option<&str>) -> Html<String> {
    let access_level_name = AccessLevel::from_i32(ctx.user.access_level)
        .map(|a| a.as_str())
        .unwrap_or("unknown");

    let content = format!(
        r#"
        <div class="widget-box widget-color-blue2">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-user" aria-hidden="true"></i> {i18n_edit_account}</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/account_update">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col">{i18n_username}</td>
                                <td class="input-col"><input type="text" value="{}" disabled /></td>
                            </tr>
                            <tr>
                                <td class="label-col">{i18n_real_name}</td>
                                <td class="input-col"><input type="text" name="realname" value="{}" required /></td>
                            </tr>
                            <tr>
                                <td class="label-col">Email</td>
                                <td class="input-col"><input type="email" name="email" value="{}" /></td>
                            </tr>
                            <tr>
                                <td class="label-col">{i18n_current_password}</td>
                                <td class="input-col"><input type="password" name="current_password" placeholder="Required if changing password" /></td>
                            </tr>
                            <tr>
                                <td class="label-col">{i18n_password}</td>
                                <td class="input-col"><input type="password" name="password" placeholder="Leave blank to keep unchanged" /></td>
                            </tr>
                            <tr>
                                <td class="label-col">{i18n_confirm_password}</td>
                                <td class="input-col"><input type="password" name="password_confirm" placeholder="Confirm new password" /></td>
                            </tr>
                            <tr>
                                <td class="label-col">{i18n_access_level}</td>
                                <td class="input-col"><strong>{}</strong></td>
                            </tr>
                        </table>
                    </div>
                    <div class="mt-3.5">
                        <button type="submit" class="btn btn-primary"><i class="fa fa-save" aria-hidden="true"></i> {i18n_update_user}</button>
                    </div>
                </form>
            </div>
        </div>
        "#,
        html_escape(&ctx.user.username),
        html_escape(&ctx.user.realname),
        html_escape(&ctx.user.email),
        html_escape(access_level_name),
        i18n_edit_account = crate::views::locale::tr("Edit Account"),
        i18n_username = crate::views::locale::tr("Username"),
        i18n_real_name = crate::views::locale::tr("Real Name"),
        i18n_current_password = crate::views::locale::tr("Current Password"),
        i18n_password = crate::views::locale::tr("Password"),
        i18n_confirm_password = crate::views::locale::tr("Confirm Password"),
        i18n_access_level = crate::views::locale::tr("Access Level"),
        i18n_update_user = crate::views::locale::tr("Update User"),
    );

    render_layout("My Account", ctx, flash, &content)
}

fn render_public_auth_card(title: &str, body_html: &str) -> Html<String> {
    let asset_ver = env!("CARGO_PKG_VERSION");
    let lang = crate::views::locale::language();
    Html(format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>{title} - MantisBT</title>
    <link rel="icon" type="image/png" href="/images/mantis_logo.png">
    <link rel="stylesheet" href="/assets/tailwind.css?v={asset_ver}">
    <link rel="stylesheet" href="/assets/font-awesome.min.css?v={asset_ver}">
</head>
<body class="login-layout">
    <div class="login-container">
        <div class="login-brand">
            <img src="/images/mantis_logo.png" alt="MantisBT Logo">
            <span>MantisBT</span>
        </div>
        <div class="login-box">
            <div class="login-header">{title}</div>
            {body_html}
        </div>
    </div>
</body>
</html>"#,
        title = html_escape(crate::views::locale::tr(title)),
        asset_ver = asset_ver,
        body_html = body_html,
    ))
}

pub fn render_lost_pwd_page(msg: Option<&str>, err: Option<&str>) -> Html<String> {
    let msg_html = msg
        .map(|m| format!(r#"<div class="flash-message">{}</div>"#, html_escape(m)))
        .unwrap_or_default();
    let err_html = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();
    let body = format!(
        r#"{msg_html}{err_html}
        <form method="POST" action="/lost_pwd">
            <div class="login-field">
                <label for="identifier">{i18n_username_or_email}</label>
                <input type="text" id="identifier" name="identifier" required autofocus>
            </div>
            <button type="submit" class="btn btn-primary w-full"><i class="fa fa-envelope" aria-hidden="true"></i> {i18n_send_reset_link}</button>
        </form>
        <div class="login-toolbar"><a href="/login">{i18n_back_to_login}</a></div>"#,
        i18n_username_or_email = crate::views::locale::tr("Username or Email"),
        i18n_send_reset_link = crate::views::locale::tr("Send Reset Link"),
        i18n_back_to_login = crate::views::locale::tr("Back to Login"),
    );
    render_public_auth_card("Lost Password", &body)
}

pub fn render_verify_reset_page(token: &str, msg: Option<&str>, err: Option<&str>) -> Html<String> {
    let msg_html = msg
        .map(|m| format!(r#"<div class="flash-message">{}</div>"#, html_escape(m)))
        .unwrap_or_default();
    let err_html = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();
    let body = format!(
        r#"{msg_html}{err_html}
        <form method="POST" action="/verify_reset">
            <input type="hidden" name="token" value="{token}">
            <div class="login-field">
                <label for="password">{i18n_new_password}</label>
                <input type="password" id="password" name="password" required>
            </div>
            <div class="login-field">
                <label for="password_confirm">{i18n_confirm_new_password}</label>
                <input type="password" id="password_confirm" name="password_confirm" required>
            </div>
            <button type="submit" class="btn btn-primary w-full"><i class="fa fa-key" aria-hidden="true"></i> {i18n_reset_password}</button>
        </form>
        <div class="login-toolbar"><a href="/login">{i18n_back_to_login}</a></div>"#,
        token = html_escape(token),
        i18n_new_password = crate::views::locale::tr("New Password"),
        i18n_confirm_new_password = crate::views::locale::tr("Confirm New Password"),
        i18n_reset_password = crate::views::locale::tr("Reset Password"),
        i18n_back_to_login = crate::views::locale::tr("Back to Login"),
    );
    render_public_auth_card("Reset Password", &body)
}

pub fn render_verify_email_page(msg: Option<&str>, err: Option<&str>) -> Html<String> {
    let msg_html = msg
        .map(|m| format!(r#"<div class="flash-message">{}</div>"#, html_escape(m)))
        .unwrap_or_default();
    let err_html = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();
    let body = format!(
        r#"{msg_html}{err_html}
        <div class="login-toolbar"><a href="/login">{i18n_proceed_to_login}</a></div>"#,
        i18n_proceed_to_login = crate::views::locale::tr("Proceed to Login"),
    );
    render_public_auth_card("Email Verification", &body)
}

pub fn render_login_reauth_page(
    ctx: &AuthContext,
    return_to: &str,
    err: Option<&str>,
) -> Html<String> {
    let err_html = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();
    let content = format!(
        r#"{err_html}
        <div class="section-title"><i class="fa fa-lock" aria-hidden="true"></i> {i18n_administrative_re_authentication}</div>
        <div class="widget-box widget-color-blue2 max-w-lg">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-shield" aria-hidden="true"></i> {i18n_confirm_your_password}</h4>
            </div>
            <div class="widget-body">
                <p class="text-xs text-gray-600 mb-3">{i18n_please_re_enter_your_password_to_ac}</p>
                <form method="POST" action="/login_reauth">
                    <input type="hidden" name="return_to" value="{return_to}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col"><label for="reauth_password">{i18n_password}</label></td>
                                <td class="input-col"><input type="password" id="reauth_password" name="password" required autofocus></td>
                            </tr>
                        </table>
                    </div>
                    <div class="widget-toolbox mt-3">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-check" aria-hidden="true"></i> {i18n_verify_password}</button>
                    </div>
                </form>
            </div>
        </div>"#,
        err_html = err_html,
        return_to = html_escape(return_to),
        i18n_administrative_re_authentication =
            crate::views::locale::tr("Administrative Re-Authentication"),
        i18n_confirm_your_password = crate::views::locale::tr("Confirm Your Password"),
        i18n_please_re_enter_your_password_to_ac = crate::views::locale::tr(
            "Please re-enter your password to access administrative screens."
        ),
        i18n_password = crate::views::locale::tr("Password"),
        i18n_verify_password = crate::views::locale::tr("Verify Password"),
    );
    render_layout("Re-Authenticate", ctx, None, &content)
}

#[cfg(test)]
#[path = "auth_test.rs"]
mod tests;
