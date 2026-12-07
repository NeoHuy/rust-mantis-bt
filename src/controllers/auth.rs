use crate::auth::{make_cookie_header, parse_cookies, AuthContext};
use crate::db::Db;
use crate::views;
use axum::extract::{Form, Query, State};
use axum::http::header::{HeaderMap, SET_COOKIE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
    pub perm_login: Option<String>,
}

#[derive(Deserialize)]
pub struct SignupForm {
    pub username: String,
    pub realname: Option<String>,
    pub email: String,
    pub password: String,
    pub password_confirm: String,
}

#[derive(Deserialize)]
pub struct SetProjectForm {
    pub project_id: i64,
    pub return_url: Option<String>,
}

#[derive(Deserialize)]
pub struct AccountUpdateForm {
    pub realname: String,
    pub email: String,
    pub password: Option<String>,
    pub password_confirm: Option<String>,
    pub current_password: Option<String>,
}

#[derive(Deserialize)]
pub struct AccountQuery {
    pub msg: Option<String>,
}

pub fn router() -> Router<Db> {
    Router::new()
        .route("/login", get(login_page).post(login_submit))
        .route("/login_page", get(login_page))
        .route("/signup_page", get(signup_page))
        .route("/signup", post(signup_submit))
        .route("/logout", post(logout))
        .route("/set_project", post(set_project))
        .route("/account_page", get(account_page))
        .route("/account_update", post(account_update))
        .route("/lost_pwd_page", get(lost_pwd_page))
        .route("/lost_pwd", post(lost_pwd))
        .route("/verify_reset_page", get(verify_reset_page))
        .route("/verify_reset", post(verify_reset))
        .route("/verify_email", get(verify_email).post(verify_email))
        .route("/login_reauth_page", get(login_reauth_page))
        .route("/login_reauth", post(login_reauth))
}

pub async fn login_page(headers: HeaderMap, State(db): State<Db>) -> Response {
    let cookies = parse_cookies(&headers);
    if let Some(cookie_str) = cookies.get("MANTIS_STRING_COOKIE") {
        if let Ok(Some(user)) = db.get_user_by_cookie(cookie_str) {
            if user.enabled == 1 && !crate::auth::is_session_expired(&user) {
                return Redirect::to("/my_view_page").into_response();
            }
        }
    }

    views::auth::render_login_page(None, db.is_signup_allowed()).into_response()
}

pub async fn login_submit(State(db): State<Db>, Form(form): Form<LoginForm>) -> Response {
    let username = form.username;
    let password = form.password;
    let db_auth = db.clone();
    let auth_res = tokio::task::spawn_blocking(move || db_auth.authenticate(&username, &password))
        .await
        .unwrap_or_else(|_| Err("Authentication task failed".to_string()));

    match auth_res {
        Ok(Some(user)) => {
            let max_age = match form.perm_login {
                Some(ref v) if !v.trim().is_empty() => Some(crate::auth::session_ttl_secs()),
                _ => None,
            };
            let cookie_val =
                make_cookie_header("MANTIS_STRING_COOKIE", &user.cookie_string, true, max_age);
            let target_url = "/my_view_page";
            let mut res = Redirect::to(target_url).into_response();
            if let Ok(hv) = HeaderValue::from_str(&cookie_val) {
                res.headers_mut().insert(SET_COOKIE, hv);
            }
            res
        }
        Err(_) | Ok(None) => (
            StatusCode::UNAUTHORIZED,
            views::auth::render_login_page(
                Some("Invalid username or password."),
                db.is_signup_allowed(),
            ),
        )
            .into_response(),
    }
}

pub async fn signup_page(headers: HeaderMap, State(db): State<Db>) -> Response {
    let cookies = parse_cookies(&headers);
    if let Some(cookie_str) = cookies.get("MANTIS_STRING_COOKIE") {
        if let Ok(Some(user)) = db.get_user_by_cookie(cookie_str) {
            if user.enabled == 1 && !crate::auth::is_session_expired(&user) {
                return Redirect::to("/my_view_page").into_response();
            }
        }
    }

    if !db.is_signup_allowed() {
        return (
            StatusCode::FORBIDDEN,
            views::auth::render_signup_disabled_page(),
        )
            .into_response();
    }

    views::auth::render_signup_page(None, "", "", "").into_response()
}

pub async fn signup_submit(State(db): State<Db>, Form(form): Form<SignupForm>) -> Response {
    if !db.is_signup_allowed() {
        return (
            StatusCode::FORBIDDEN,
            views::auth::render_signup_disabled_page(),
        )
            .into_response();
    }

    let realname = form.realname.as_deref().unwrap_or("").trim();

    if form.password != form.password_confirm {
        return (
            StatusCode::BAD_REQUEST,
            views::auth::render_signup_page(
                Some("Passwords do not match."),
                &form.username,
                realname,
                &form.email,
            ),
        )
            .into_response();
    }

    let username = form.username;
    let email = form.email;
    let password = form.password;
    let realname_owned = realname.to_string();
    let db_signup = db.clone();
    let u_clone = username.clone();
    let e_clone = email.clone();

    let signup_res = tokio::task::spawn_blocking(move || {
        db_signup.signup_user(&u_clone, &realname_owned, &e_clone, &password)
    })
    .await
    .unwrap_or_else(|_| Err("Signup task failed".to_string()));

    match signup_res {
        Ok(user) => {
            let require_verify = db
                .get_effective_config("require_email_verification", 0, 0)
                .ok()
                .flatten()
                .map(|c| {
                    let v = c.value.trim().to_ascii_lowercase();
                    v == "1" || v == "true"
                })
                .unwrap_or(false);

            if require_verify && !user.email.trim().is_empty() {
                if let Err(e) = db.set_user_enabled(user.id, false) {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        views::auth::render_verify_email_page(
                            None,
                            Some(&format!("Failed to initialize email verification: {}", e)),
                        ),
                    )
                        .into_response();
                }
                let raw_token = match db.create_user_token(user.id, "email_verify", "", 86400) {
                    Ok(t) => t,
                    Err(e) => {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            views::auth::render_verify_email_page(
                                None,
                                Some(&format!("Failed to create verification token: {}", e)),
                            ),
                        )
                            .into_response();
                    }
                };
                let link = format!(
                    "{}/verify_email?token={}",
                    db.base_url().trim_end_matches('/'),
                    crate::controllers::url_encode(&raw_token)
                );
                let body = format!(
                    "Hello {},\n\nPlease verify your email address by visiting:\n{}\n",
                    user.username, link
                );
                if let Err(e) =
                    db.queue_direct_email(&user.email, "Verify your MantisBT account", &body)
                {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        views::auth::render_verify_email_page(
                            None,
                            Some(&format!("Failed to queue verification email: {}", e)),
                        ),
                    )
                        .into_response();
                }
                return views::auth::render_verify_email_page(
                    Some("Account created. Please check your email for a verification link before logging in."),
                    None,
                )
                .into_response();
            }

            let cookie_val = make_cookie_header(
                "MANTIS_STRING_COOKIE",
                &user.cookie_string,
                true,
                Some(crate::auth::session_ttl_secs()),
            );
            let mut res = views::auth::render_signup_success_page(&user.username).into_response();
            if let Ok(hv) = HeaderValue::from_str(&cookie_val) {
                res.headers_mut().insert(SET_COOKIE, hv);
            }
            res
        }
        Err(err_msg) => (
            StatusCode::BAD_REQUEST,
            views::auth::render_signup_page(Some(&err_msg), &username, realname, &email),
        )
            .into_response(),
    }
}

pub async fn logout(headers: HeaderMap, State(db): State<Db>) -> Response {
    let cookies = parse_cookies(&headers);
    let imp_token = cookies
        .get("MANTIS_IMPERSONATOR_COOKIE")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    if let Some(tok) = imp_token {
        let _ = db.consume_user_token(tok, "impersonation");
    }
    if let Some(cookie_str) = cookies.get("MANTIS_STRING_COOKIE") {
        if !cookie_str.is_empty() {
            if let Ok(Some(user)) = db.get_user_by_cookie(cookie_str) {
                let _ = db.rotate_user_cookie(user.id);
            }
        }
    }

    let clear_auth = make_cookie_header("MANTIS_STRING_COOKIE", "", true, Some(0));
    let clear_proj = make_cookie_header("MANTIS_PROJECT_COOKIE", "", false, Some(0));
    let clear_imp = make_cookie_header("MANTIS_IMPERSONATOR_COOKIE", "", true, Some(0));

    let mut res = Redirect::to("/login").into_response();
    if let Ok(hv) = HeaderValue::from_str(&clear_auth) {
        res.headers_mut().insert(SET_COOKIE, hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&clear_proj) {
        res.headers_mut().append(SET_COOKIE, hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&clear_imp) {
        res.headers_mut().append(SET_COOKIE, hv);
    }
    res
}

pub async fn set_project(
    State(db): State<Db>,
    ctx: AuthContext,
    Form(form): Form<SetProjectForm>,
) -> Response {
    let mut new_pid = 0;
    if form.project_id > 0 {
        if let Ok(level) = db.effective_access_level(&ctx.user, form.project_id) {
            if level > 0 {
                new_pid = form.project_id;
            }
        }
    }

    let cookie_val = make_cookie_header("MANTIS_PROJECT_COOKIE", &new_pid.to_string(), false, None);

    let redirect_url = match form.return_url {
        Some(ref url) if url.starts_with('/') && !url.starts_with("//") => url.as_str(),
        _ => {
            if ctx.user.access_level >= 70 {
                "/manage_proj_page"
            } else {
                "/account_page"
            }
        }
    };

    let mut res = Redirect::to(redirect_url).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie_val) {
        res.headers_mut().insert(SET_COOKIE, hv);
    }
    res
}

pub async fn account_page(Query(query): Query<AccountQuery>, ctx: AuthContext) -> Html<String> {
    views::auth::render_account_page(&ctx, query.msg.as_deref())
}

pub async fn account_update(
    State(db): State<Db>,
    ctx: AuthContext,
    Form(form): Form<AccountUpdateForm>,
) -> Response {
    let new_password = form.password.as_deref().filter(|p| !p.trim().is_empty());
    if let Some(pass) = new_password {
        let confirm = form.password_confirm.as_deref().unwrap_or("");
        if pass != confirm {
            let content = "<p>Passwords do not match.</p>";
            return (
                StatusCode::BAD_REQUEST,
                views::layout::render_layout(
                    "Error",
                    &ctx,
                    Some("Passwords do not match."),
                    content,
                ),
            )
                .into_response();
        }
        let current_pw = form.current_password.as_deref().unwrap_or("").to_string();
        let user_pw = ctx.user.password.clone();
        let pw_valid = tokio::task::spawn_blocking(move || {
            !current_pw.trim().is_empty() && crate::auth::verify_password(&current_pw, &user_pw)
        })
        .await
        .unwrap_or(false);

        if !pw_valid {
            let content = "<p>Current password is incorrect or missing.</p>";
            return (
                StatusCode::BAD_REQUEST,
                views::layout::render_layout(
                    "Error",
                    &ctx,
                    Some("Current password is incorrect or missing."),
                    content,
                ),
            )
                .into_response();
        }
        if ctx.user.protected == 1 {
            let content = "<p>Protected account password cannot be changed.</p>";
            return (
                StatusCode::FORBIDDEN,
                views::layout::render_layout(
                    "Error",
                    &ctx,
                    Some("Protected account password cannot be changed."),
                    content,
                ),
            )
                .into_response();
        }
    }

    let db_update = db.clone();
    let uid = ctx.user.id;
    let realname = form.realname.clone();
    let email = form.email.clone();
    let access_level = ctx.user.access_level;
    let enabled = ctx.user.enabled == 1;
    let protected = ctx.user.protected == 1;
    let new_pw_owned = new_password.map(|s| s.to_string());

    let require_verify = db
        .get_effective_config("require_email_verification", 0, 0)
        .ok()
        .flatten()
        .map(|c| {
            let v = c.value.trim().to_ascii_lowercase();
            v == "1" || v == "true"
        })
        .unwrap_or(false);
    let email_changed = email.trim() != ctx.user.email.trim();
    let pending_new_email = if require_verify && email_changed && !email.trim().is_empty() {
        Some(email.trim().to_string())
    } else {
        None
    };
    let effective_email = if pending_new_email.is_some() {
        ctx.user.email.clone()
    } else {
        email
    };

    let update_res = tokio::task::spawn_blocking(move || {
        db_update.update_user(
            uid,
            &realname,
            &effective_email,
            new_pw_owned.as_deref(),
            access_level,
            enabled,
            protected,
        )
    })
    .await
    .unwrap_or_else(|_| Err("Update user task failed".to_string()));

    match update_res {
        Ok(_) => {
            let redirect_msg = if let Some(new_em) = pending_new_email {
                match db.create_user_token(ctx.user.id, "email_change", &new_em, 86400) {
                    Ok(raw_token) => {
                        let link = format!(
                            "{}/verify_email?token={}",
                            db.base_url().trim_end_matches('/'),
                            crate::controllers::url_encode(&raw_token)
                        );
                        let body = format!(
                            "Hello {},\n\nPlease confirm your new email address by visiting:\n{}\n",
                            ctx.user.username, link
                        );
                        if db
                            .queue_direct_email(&new_em, "Confirm your new email address", &body)
                            .is_ok()
                        {
                            "/account_page?msg=Account+updated.+Verification+email+sent+to+new+address".to_string()
                        } else {
                            "/account_page?err=Account+updated+but+failed+to+queue+verification+email".to_string()
                        }
                    }
                    Err(_) => {
                        "/account_page?err=Account+updated+but+failed+to+create+verification+token"
                            .to_string()
                    }
                }
            } else {
                "/account_page?msg=Account+updated+successfully".to_string()
            };
            let mut res = Redirect::to(&redirect_msg).into_response();
            if new_password.is_some() {
                if let Ok(Some(updated_user)) = db.get_user_by_id(ctx.user.id) {
                    let cookie_val = make_cookie_header(
                        "MANTIS_STRING_COOKIE",
                        &updated_user.cookie_string,
                        true,
                        Some(crate::auth::session_ttl_secs()),
                    );
                    if let Ok(hv) = HeaderValue::from_str(&cookie_val) {
                        res.headers_mut().insert(SET_COOKIE, hv);
                    }
                }
            }
            res
        }
        Err(e) => {
            let content = format!(
                "<p>Failed to update account: {}</p>",
                views::html_escape(&e)
            );
            (
                StatusCode::BAD_REQUEST,
                views::layout::render_layout("Error", &ctx, Some(&e), &content),
            )
                .into_response()
        }
    }
}

#[derive(Deserialize, Default)]
pub struct TokenQuery {
    pub token: Option<String>,
    pub msg: Option<String>,
    pub err: Option<String>,
}

#[derive(Deserialize)]
pub struct LostPwdForm {
    pub identifier: String,
}

#[derive(Deserialize)]
pub struct VerifyResetForm {
    pub token: String,
    pub password: String,
    pub password_confirm: String,
}

#[derive(Deserialize, Default)]
pub struct ReauthQuery {
    #[serde(rename = "return")]
    pub return_to: Option<String>,
    pub err: Option<String>,
}

#[derive(Deserialize)]
pub struct ReauthForm {
    pub return_to: Option<String>,
    pub password: String,
}

pub async fn lost_pwd_page(Query(q): Query<TokenQuery>) -> Html<String> {
    views::auth::render_lost_pwd_page(q.msg.as_deref(), q.err.as_deref())
}

pub async fn lost_pwd(State(db): State<Db>, Form(form): Form<LostPwdForm>) -> Response {
    let ident = form.identifier.trim();
    if !ident.is_empty() {
        let user_opt = db
            .get_user_by_username(ident)
            .ok()
            .flatten()
            .or_else(|| db.get_user_by_email_case_insensitive(ident).ok().flatten());
        if let Some(user) = user_opt {
            let throttled = db
                .has_recent_user_token(user.id, "password_reset", 120)
                .unwrap_or(false);
            if user.enabled == 1 && !user.email.trim().is_empty() && !throttled {
                if let Ok(raw_token) = db.create_user_token(user.id, "password_reset", "", 3600) {
                    let link = format!(
                        "{}/verify_reset_page?token={}",
                        db.base_url().trim_end_matches('/'),
                        crate::controllers::url_encode(&raw_token)
                    );
                    let body = format!(
                        "Hello {},\n\nA password reset was requested for your account. Visit:\n{}\n\nThis link expires in 60 minutes.\n",
                        user.username, link
                    );
                    let _ = db.queue_direct_email(&user.email, "MantisBT Password Reset", &body);
                }
            }
        }
    }
    // Identical response regardless of whether account exists (anti-enumeration)
    views::auth::render_lost_pwd_page(
        Some("If an account matching that username or email exists, a password reset link has been sent."),
        None,
    )
    .into_response()
}

pub async fn verify_reset_page(State(db): State<Db>, Query(q): Query<TokenQuery>) -> Response {
    let token = q.token.as_deref().unwrap_or("").trim();
    if token.is_empty()
        || !matches!(
            db.get_valid_user_token(token, "password_reset"),
            Ok(Some(_))
        )
    {
        return (
            StatusCode::BAD_REQUEST,
            views::auth::render_lost_pwd_page(
                None,
                Some("Invalid or expired password reset token."),
            ),
        )
            .into_response();
    }
    views::auth::render_verify_reset_page(token, q.msg.as_deref(), q.err.as_deref()).into_response()
}

pub async fn verify_reset(State(db): State<Db>, Form(form): Form<VerifyResetForm>) -> Response {
    if form.password != form.password_confirm {
        return (
            StatusCode::BAD_REQUEST,
            views::auth::render_verify_reset_page(
                &form.token,
                None,
                Some("Passwords do not match."),
            ),
        )
            .into_response();
    }
    if form.password.len() < 6 {
        return (
            StatusCode::BAD_REQUEST,
            views::auth::render_verify_reset_page(
                &form.token,
                None,
                Some("Password must be at least 6 characters."),
            ),
        )
            .into_response();
    }

    let token_row = match db.consume_user_token(&form.token, "password_reset") {
        Ok(Some(t)) => t,
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                views::auth::render_lost_pwd_page(
                    None,
                    Some("Invalid or expired password reset token."),
                ),
            )
                .into_response()
        }
    };

    let user = match db.get_user_by_id(token_row.user_id) {
        Ok(Some(u)) => u,
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                views::auth::render_lost_pwd_page(None, Some("User account not found.")),
            )
                .into_response()
        }
    };

    let db_upd = db.clone();
    let pw = form.password.clone();
    let res = tokio::task::spawn_blocking(move || {
        db_upd.update_user(
            user.id,
            &user.realname,
            &user.email,
            Some(&pw),
            user.access_level,
            user.enabled == 1,
            user.protected == 1,
        )
    })
    .await
    .unwrap_or_else(|_| Err("Password reset failed".to_string()));

    match res {
        Ok(_) => {
            let _ = db.invalidate_user_tokens(token_row.user_id, "password_reset");
            let _ = db.unlock_user(token_row.user_id);
            views::auth::render_verify_email_page(
                Some("Your password has been reset. You may now log in."),
                None,
            )
            .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            views::auth::render_verify_reset_page(&form.token, None, Some(&e)),
        )
            .into_response(),
    }
}

pub async fn verify_email(State(db): State<Db>, Query(q): Query<TokenQuery>) -> Response {
    let token = q.token.as_deref().unwrap_or("").trim();
    if token.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            views::auth::render_verify_email_page(None, Some("Missing verification token.")),
        )
            .into_response();
    }

    match db.verify_signup_email_token(token) {
        Ok(Some(())) => {
            return views::auth::render_verify_email_page(
                Some("Email verified! Your account is now active."),
                None,
            )
            .into_response();
        }
        Ok(None) => {}
        Err(msg) => {
            return (
                StatusCode::BAD_REQUEST,
                views::auth::render_verify_email_page(None, Some(&msg)),
            )
                .into_response();
        }
    }

    match db.verify_email_change_token(token) {
        Ok(Some(())) => {
            return views::auth::render_verify_email_page(
                Some("Your email address has been updated."),
                None,
            )
            .into_response();
        }
        Ok(None) => {}
        Err(msg) => {
            return (
                StatusCode::BAD_REQUEST,
                views::auth::render_verify_email_page(None, Some(&msg)),
            )
                .into_response();
        }
    }

    (
        StatusCode::BAD_REQUEST,
        views::auth::render_verify_email_page(None, Some("Invalid or expired verification token.")),
    )
        .into_response()
}

pub async fn login_reauth_page(ctx: AuthContext, Query(q): Query<ReauthQuery>) -> Response {
    let ret = q
        .return_to
        .as_deref()
        .filter(|p| crate::auth::is_safe_local_redirect(p))
        .unwrap_or("/manage_overview_page");
    views::auth::render_login_reauth_page(&ctx, ret, q.err.as_deref()).into_response()
}

pub async fn login_reauth(
    State(db): State<Db>,
    ctx: AuthContext,
    Form(form): Form<ReauthForm>,
) -> Response {
    let ret = form
        .return_to
        .as_deref()
        .filter(|p| crate::auth::is_safe_local_redirect(p))
        .unwrap_or("/manage_overview_page")
        .to_string();

    let db_auth = db.clone();
    let uid = ctx.user.id;
    let candidate = form.password;
    let ok = tokio::task::spawn_blocking(move || db_auth.verify_reauth_password(uid, &candidate))
        .await
        .unwrap_or(Ok(false))
        .unwrap_or(false);

    if !ok {
        return Redirect::to(&format!(
            "/login_reauth_page?return={}&err={}",
            crate::controllers::url_encode(&ret),
            crate::controllers::url_encode("Incorrect password or account locked.")
        ))
        .into_response();
    }

    Redirect::to(&ret).into_response()
}

#[cfg(test)]
#[path = "auth_test.rs"]
mod tests;
