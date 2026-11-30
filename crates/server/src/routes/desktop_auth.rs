//! Sign-in for the desktop app: Google runs in the system browser (Google blocks embedded webviews), the
//! server answers with a small page that opens `recapz://signed-in?code=…`, and the app's webview swaps that one-time code for the
//! normal session cookie.
use super::{
    csrf_cookie, enc, session_cookie, ApiError, App, Res, OAUTH_STATE_COOKIE, SESSION_TTL_MS,
};
use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue},
    response::{Html, IntoResponse, Redirect, Response},
    Json,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use recapz_core::db;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::time::Instant;

/// Marks a sign-in that started in the desktop app, so the Google callback ends in the app's deep link.
pub(super) const FLAG_COOKIE: &str = "recapz_desktop";
const CODE_TTL: Duration = Duration::from_secs(60);

/// One-time codes by SHA-256 of the code: the member, the app's `state` and when the code expires.
// ponytail: in memory and per process; a restart drops codes still inside their 60 s, and the member just
// signs in again. Move to the control database if the server ever runs as more than one process.
pub(super) type Codes =
    std::sync::Mutex<std::collections::HashMap<String, (String, String, Instant)>>;

fn hash(code: &str) -> String {
    Sha256::digest(code.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl App {
    fn mint_desktop_code(&self, user_id: String, state: String) -> String {
        let code = format!("{}{}", db::new_id(), db::new_id()).replace('-', "");
        let now = Instant::now();
        let mut codes = self.desktop_codes.lock().unwrap();
        codes.retain(|_, (_, _, exp)| *exp > now);
        codes.insert(hash(&code), (user_id, state, now + CODE_TTL));
        code
    }

    /// Removes the code whether or not it is still valid or the state matches, so it can never be tried twice.
    fn take_desktop_code(&self, code: &str, state: &str) -> Option<String> {
        let (user_id, bound, exp) = self.desktop_codes.lock().unwrap().remove(&hash(code))?;
        (exp > Instant::now() && bound == state).then_some(user_id)
    }
}

#[derive(Deserialize)]
pub(super) struct Start {
    state: String,
}

/// `GET /auth/desktop?state=…`: the normal Google sign-in, remembered as a desktop one. The app's random
/// `state` rides in the flag cookie and comes back on the deep link, so the app can tell its own sign-in
/// from one a web page pushed at it (login CSRF).
pub(super) async fn start(
    State(app): State<App>,
    jar: CookieJar,
    Query(q): Query<Start>,
) -> Res<(CookieJar, Redirect)> {
    let ok = (16..=128).contains(&q.state.len())
        && q.state
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !ok {
        return Err(ApiError::Denied("state is missing or malformed"));
    }
    let flag = Cookie::build((FLAG_COOKIE, q.state))
        .path("/auth")
        .http_only(true)
        .secure(app.secure())
        .same_site(SameSite::Lax)
        .max_age(time::Duration::minutes(10))
        .build();
    let (jar, to) = super::google_start(State(app), jar).await?;
    Ok((jar.add(flag), to))
}

/// Ends a desktop sign-in after Google vouched for the email: no session in the browser, only a code.
pub(super) async fn finish(
    app: &App,
    jar: CookieJar,
    email: String,
    name: Option<String>,
    hosted_domain: Option<String>,
) -> Res<Response> {
    let user = app
        .control(move |c| {
            db::user_for_sign_in(c, &email, name.as_deref(), hosted_domain.as_deref())
        })
        .await?
        .ok_or(ApiError::Forbidden)?;
    let state = jar
        .get(FLAG_COOKIE)
        .map(|c| c.value().to_owned())
        .unwrap_or_default();
    let code = app.mint_desktop_code(user.id, state.clone());
    let jar = jar
        .remove(Cookie::build(OAUTH_STATE_COOKIE).path("/auth").build())
        .remove(Cookie::build(FLAG_COOKIE).path("/auth").build());
    let link = format!(
        "recapz://signed-in?code={}&state={}",
        enc(&code),
        enc(&state)
    );
    Ok((jar, signed_in_page(&link)).into_response())
}

/// The page the browser tab ends on. It cannot close itself (the app opened the tab, so `window.close()` is
/// blocked), so it opens the deep link at once and tells the member the tab can go. The link is the only
/// variable part and is percent-encoded by `enc`, so it needs no HTML or script escaping beyond `&`.
/// Colors follow the Daylight skin; the browser's own light or dark setting picks the mode, because the
/// member's saved skin lives in the app's web view, not in this browser.
fn signed_in_page(link: &str) -> impl IntoResponse {
    let attr = link.replace('&', "&amp;");
    let page = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="referrer" content="no-referrer"><title>Signed in to Recapz</title><style>
:root{{color-scheme:light dark;--paper:#f2f4f7;--sheet:#fff;--ink:#18212f;--mute:#677489;--hair:#d6dce5;--btn:#2f63d8;--btn-fg:#fff}}
@media(prefers-color-scheme:dark){{:root{{--paper:#161c27;--sheet:#1d2532;--ink:#e6ebf2;--mute:#919db0;--hair:#323d4e;--btn:#79a1ff;--btn-fg:#111722}}}}
body{{margin:0;min-height:100vh;display:grid;place-items:center;background:var(--paper);color:var(--ink);font:15px/1.55 -apple-system,BlinkMacSystemFont,"Be Vietnam Pro",system-ui,sans-serif}}
main{{background:var(--sheet);border:1px solid var(--hair);border-radius:10px;padding:36px 28px;margin:16px;max-width:380px;text-align:center}}
h1{{font-size:1.15rem;font-weight:600;margin:0 0 8px}}p{{margin:0 0 18px;color:var(--mute)}}p.s{{font-size:.8rem;margin:16px 0 0}}
a{{display:inline-block;background:var(--btn);color:var(--btn-fg);padding:8px 16px;border-radius:6px;font-weight:500;text-decoration:none}}a:focus-visible{{outline:2px solid #e39a2d;outline-offset:2px}}
</style></head><body><main><h1>Signed in to Recapz</h1><p>You can close this tab and go back to the app.</p><a href="{attr}">Open Recapz</a><p class="s">The app opens by itself. If your browser asked and you pressed Cancel, use the button.</p></main><script>location.replace("{link}")</script></body></html>"#
    );
    let mut res = Html(page).into_response();
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    res
}

#[derive(Deserialize)]
pub(super) struct Exchange {
    code: String,
    /// Missing counts as wrong (empty never matches a stored state) and still uses the code up.
    #[serde(default)]
    state: String,
}

/// `POST /auth/desktop/exchange`: the code for the usual session cookie. The request must come from this
/// site's own origin (the app's webview). It skips the CSRF guard, so a stale session cookie in the web view
/// is simply replaced.
pub(super) async fn exchange(
    State(app): State<App>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(b): Json<Exchange>,
) -> Res<CookieJar> {
    let same_origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|o| o == app.cfg.base_url.trim_end_matches('/'));
    if !same_origin {
        return Err(ApiError::Denied("wrong origin"));
    }
    let user_id = app
        .take_desktop_code(&b.code, &b.state)
        .ok_or(ApiError::Denied(
            "sign-in code is invalid, expired or for another sign-in",
        ))?;
    let sid = app
        .control(move |c| db::create_session(c, &user_id, SESSION_TTL_MS))
        .await?;
    let secure = app.secure();
    Ok(jar
        .add(session_cookie(sid, secure))
        .add(csrf_cookie(secure)))
}
