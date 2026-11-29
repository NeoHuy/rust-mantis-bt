use crate::auth::AuthContext;
use crate::models::AccessLevel;
use crate::views::html_escape;
use crate::views::layout::{render_layout, render_unauthenticated_layout};
use axum::response::Html;

pub fn render_login_page(flash_error: Option<&str>, allow_signup: bool) -> Html<String> {
    let signup_toolbar = if allow_signup {
        r#"<div class="login-toolbar flex justify-between gap-2"><a href="/signup_page"><i class="fa fa-arrow-right" aria-hidden="true"></i> Signup for a new account</a><a href="/lost_pwd_page">Lost your password?</a></div>"#
    } else {
        r#"<div class="login-toolbar"><a href="/lost_pwd_page">Lost your password?</a></div>"#
    };

    let form_html = format!(
        r#"
    <div class="login-box">
        <div class="login-header">
            <i class="fa fa-sign-in" aria-hidden="true"></i>
            <span>Login</span>
        </div>
        <div class="login-body">
            <form method="POST" action="/login">
                <div class="login-field">
                    <label for="username">Username</label>
                    <span class="input-icon input-icon-right">
                        <input type="text" name="username" id="username" placeholder="Username" autofocus required />
                        <i class="ace-icon fa fa-user" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-field">
                    <label for="password">Password</label>
                    <span class="input-icon input-icon-right">
                        <input type="password" name="password" id="password" placeholder="Password" required />
                        <i class="ace-icon fa fa-lock" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-submit-row">
                    <label class="inline-flex items-center cursor-pointer text-xs text-neutral-600">
                        <input type="checkbox" name="perm_login" value="1" checked /> Remember my login on this browser
                    </label>
                    <button type="submit" class="btn-login-charcoal">
                        <i class="fa fa-key" aria-hidden="true"></i> Login
                    </button>
                </div>
            </form>
        </div>
        {signup_toolbar}
    </div>
    "#,
        signup_toolbar = signup_toolbar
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
            <span>Create New Account</span>
        </div>
        <div class="login-body">
            <form method="POST" action="/signup">
                <div class="login-field">
                    <label for="username">Username *</label>
                    <span class="input-icon input-icon-right">
                        <input type="text" name="username" id="username" value="{}" placeholder="Username" autofocus required />
                        <i class="ace-icon fa fa-user" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-field">
                    <label for="realname">Real Name</label>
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
                    <label for="password">Password * (min 6 chars)</label>
                    <span class="input-icon input-icon-right">
                        <input type="password" name="password" id="password" placeholder="Password" required />
                        <i class="ace-icon fa fa-lock" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-field">
                    <label for="password_confirm">Confirm Password *</label>
                    <span class="input-icon input-icon-right">
                        <input type="password" name="password_confirm" id="password_confirm" placeholder="Confirm Password" required />
                        <i class="ace-icon fa fa-retweet" aria-hidden="true"></i>
                    </span>
                </div>
                <div class="login-submit-row">
                    <span></span>
                    <button type="submit" class="btn-login-charcoal">
                        <i class="fa fa-user-plus" aria-hidden="true"></i> Sign Up
                    </button>
                </div>
            </form>
        </div>
        <div class="login-toolbar">
            <a href="/login"><i class="fa fa-arrow-left" aria-hidden="true"></i> Already have an account? Sign In</a>
        </div>
    </div>
    "#,
        html_escape(username),
        html_escape(realname),
        html_escape(email)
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
        r#"<div class="login-box"><div class="login-body text-center"><p>User registration is currently disabled.</p><p class="mt-3.5"><a href="/login" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> Back to Login</a></p></div></div>"#,
    )
}

pub fn render_signup_success_page(username: &str) -> Html<String> {
    let content = format!(
        r#"
    <div class="login-box" data-redirect-url="/my_view_page" data-redirect-seconds="5">
        <div class="login-header !bg-[#629b58] !text-white">
            <i class="fa fa-check-circle" aria-hidden="true"></i>
            <span>Registration Successful</span>
        </div>
        <div class="login-body text-center px-5 py-6">
            <p class="text-[15px] font-semibold text-[#3c763d] mb-3">
                Account created successfully!
            </p>
            <p class="text-gray-600 mb-4">
                You are now logged in as <strong>{}</strong>.
            </p>
            <p class="text-gray-500 text-[13px] mb-5">
                You will be redirected to the dashboard in <span id="countdown" data-redirect-countdown class="font-bold text-[#337ab7]">5</span> seconds...
            </p>
            <div>
                <a href="/my_view_page" class="btn-login-charcoal no-underline inline-block">
                    Go to Dashboard Now &rarr;
                </a>
            </div>
        </div>
    </div>
    "#,
        html_escape(username)
    );

    let asset_ver = env!("CARGO_PKG_VERSION");
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta http-equiv="refresh" content="5;url=/my_view_page">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Registration Successful - MantisBT</title>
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
        content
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
                <h4 class="widget-title"><i class="fa fa-user" aria-hidden="true"></i> Edit Account</h4>
            </div>
            <div class="widget-body">
                <form method="POST" action="/account_update">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col">Username</td>
                                <td class="input-col"><input type="text" value="{}" disabled /></td>
                            </tr>
                            <tr>
                                <td class="label-col">Real Name</td>
                                <td class="input-col"><input type="text" name="realname" value="{}" required /></td>
                            </tr>
                            <tr>
                                <td class="label-col">Email</td>
                                <td class="input-col"><input type="email" name="email" value="{}" /></td>
                            </tr>
                            <tr>
                                <td class="label-col">Current Password</td>
                                <td class="input-col"><input type="password" name="current_password" placeholder="Required if changing password" /></td>
                            </tr>
                            <tr>
                                <td class="label-col">Password</td>
                                <td class="input-col"><input type="password" name="password" placeholder="Leave blank to keep unchanged" /></td>
                            </tr>
                            <tr>
                                <td class="label-col">Confirm Password</td>
                                <td class="input-col"><input type="password" name="password_confirm" placeholder="Confirm new password" /></td>
                            </tr>
                            <tr>
                                <td class="label-col">Access Level</td>
                                <td class="input-col"><strong>{}</strong></td>
                            </tr>
                        </table>
                    </div>
                    <div class="mt-3.5">
                        <button type="submit" class="btn btn-primary"><i class="fa fa-save" aria-hidden="true"></i> Update User</button>
                    </div>
                </form>
            </div>
        </div>
        "#,
        html_escape(&ctx.user.username),
        html_escape(&ctx.user.realname),
        html_escape(&ctx.user.email),
        html_escape(access_level_name),
    );

    render_layout("My Account", ctx, flash, &content)
}

fn render_public_auth_card(title: &str, body_html: &str) -> Html<String> {
    let asset_ver = env!("CARGO_PKG_VERSION");
    Html(format!(
        r#"<!DOCTYPE html>
<html lang="en">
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
        title = html_escape(title),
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
                <label for="identifier">Username or Email</label>
                <input type="text" id="identifier" name="identifier" required autofocus>
            </div>
            <button type="submit" class="btn btn-primary w-full"><i class="fa fa-envelope" aria-hidden="true"></i> Send Reset Link</button>
        </form>
        <div class="login-toolbar"><a href="/login">Back to Login</a></div>"#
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
                <label for="password">New Password</label>
                <input type="password" id="password" name="password" required>
            </div>
            <div class="login-field">
                <label for="password_confirm">Confirm New Password</label>
                <input type="password" id="password_confirm" name="password_confirm" required>
            </div>
            <button type="submit" class="btn btn-primary w-full"><i class="fa fa-key" aria-hidden="true"></i> Reset Password</button>
        </form>
        <div class="login-toolbar"><a href="/login">Back to Login</a></div>"#,
        token = html_escape(token),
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
        <div class="login-toolbar"><a href="/login">Proceed to Login</a></div>"#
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
        <div class="section-title"><i class="fa fa-lock" aria-hidden="true"></i> Administrative Re-Authentication</div>
        <div class="widget-box widget-color-blue2 max-w-lg">
            <div class="widget-header">
                <h4 class="widget-title"><i class="fa fa-shield" aria-hidden="true"></i> Confirm Your Password</h4>
            </div>
            <div class="widget-body">
                <p class="text-xs text-gray-600 mb-3">Please re-enter your password to access administrative screens.</p>
                <form method="POST" action="/login_reauth">
                    <input type="hidden" name="return_to" value="{return_to}">
                    <div class="table-responsive">
                        <table class="form-table">
                            <tr>
                                <td class="label-col"><label for="reauth_password">Password</label></td>
                                <td class="input-col"><input type="password" id="reauth_password" name="password" required autofocus></td>
                            </tr>
                        </table>
                    </div>
                    <div class="widget-toolbox mt-3">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-check" aria-hidden="true"></i> Verify Password</button>
                    </div>
                </form>
            </div>
        </div>"#,
        err_html = err_html,
        return_to = html_escape(return_to),
    );
    render_layout("Re-Authenticate", ctx, None, &content)
}

#[cfg(test)]
#[path = "auth_test.rs"]
mod tests;
