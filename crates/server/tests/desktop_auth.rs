//! Desktop sign-in: Google in the system browser, then a one-time code swapped for the session cookie.
use axum::{
    body::Body,
    extract::Form,
    http::{header, HeaderMap, Request, StatusCode},
    routing::{get, post},
    Json, Router,
};
use recapz_core::db;
use recapz_server::{
    config::{Config, Google},
    routes,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tower::ServiceExt;

const ORIGIN: &str = "http://localhost:8080";
/// The app's random state; the real one is 32 random characters.
const STATE: &str = "app-state-0123456789abcdef";

/// Mock Google: code `boss` is boss@example.com (a member), anything else is stranger@example.com.
async fn mock_google() -> String {
    let app = Router::new()
        .route(
            "/token",
            post(|Form(f): Form<HashMap<String, String>>| async move {
                let at = if f["code"] == "boss" {
                    "at-boss"
                } else {
                    "at-stranger"
                };
                Json(serde_json::json!({ "access_token": at }))
            }),
        )
        .route(
            "/userinfo",
            get(|h: axum::http::HeaderMap| async move {
                let email = if h[header::AUTHORIZATION] == "Bearer at-boss" {
                    "boss@example.com"
                } else {
                    "stranger@example.com"
                };
                Json(serde_json::json!({ "email": email, "email_verified": true }))
            }),
        );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    base
}

async fn app(dir: &std::path::Path) -> Router {
    let base = mock_google().await;
    let cfg = Config {
        data_dir: dir.into(),
        base_url: ORIGIN.into(),
        google: Google {
            client_id: "cid".into(),
            client_secret: "csecret".into(),
            auth_url: format!("{base}/auth"),
            token_url: format!("{base}/token"),
            userinfo_url: format!("{base}/userinfo"),
            ..Google::default()
        },
        ..Config::default()
    };
    let control = db::open_control(dir).unwrap();
    db::bootstrap_admin(&control, "boss@example.com").unwrap();
    routes::router(cfg, Arc::new(Mutex::new(control)))
}

struct Reply {
    status: StatusCode,
    location: Option<String>,
    cookies: Vec<String>,
    headers: HeaderMap,
    body: String,
}

async fn send(app: &Router, req: Request<Body>) -> Reply {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let location = res
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().into());
    let cookies = res
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_owned())
        .collect();
    let headers = res.headers().clone();
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    Reply {
        status,
        location,
        cookies,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

/// Runs /auth/desktop then the Google callback as `google_code`; returns the callback reply.
async fn browser_sign_in(app: &Router, google_code: &str) -> Reply {
    let start = send(
        app,
        Request::get(format!("/auth/desktop?state={STATE}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(start.status, StatusCode::SEE_OTHER);
    assert!(start.location.unwrap().contains("/auth?client_id=cid"));
    let cookie = start.cookies.join("; ");
    let state = start
        .cookies
        .iter()
        .find_map(|c| c.strip_prefix("recapz_oauth_state="))
        .unwrap();
    send(
        app,
        Request::get(format!("/auth/callback?code={google_code}&state={state}"))
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

fn code_of(r: &Reply) -> String {
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.location.is_none(), "the browser tab stays on the page");
    let h = |n| r.headers.get(n).unwrap().to_str().unwrap();
    assert_eq!(h(header::CACHE_CONTROL), "no-store");
    assert_eq!(h(header::REFERRER_POLICY), "no-referrer");
    assert!(r.body.contains("You can close this tab"));
    let rest = r
        .body
        .split_once("<a href=\"recapz://signed-in?code=")
        .unwrap_or_else(|| panic!("no deep link in {}", r.body))
        .1;
    let (code, rest) = rest.split_once("&amp;state=").unwrap();
    let (state, _) = rest.split_once('"').unwrap();
    assert_eq!(state, STATE, "the deep link carries the app's state back");
    assert!(
        r.body.contains(&format!(
            "location.replace(\"recapz://signed-in?code={code}&state={STATE}\")"
        )),
        "the page opens the app by itself"
    );
    code.to_owned()
}

fn exchange(code: &str, origin: Option<&str>, cookie: Option<&str>) -> Request<Body> {
    exchange_with(code, Some(STATE), origin, cookie)
}

fn exchange_with(
    code: &str,
    state: Option<&str>,
    origin: Option<&str>,
    cookie: Option<&str>,
) -> Request<Body> {
    let mut r =
        Request::post("/auth/desktop/exchange").header(header::CONTENT_TYPE, "application/json");
    if let Some(o) = origin {
        r = r.header(header::ORIGIN, o);
    }
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    let body = match state {
        Some(st) => format!(r#"{{"code":"{code}","state":"{st}"}}"#),
        None => format!(r#"{{"code":"{code}"}}"#),
    };
    r.body(Body::from(body)).unwrap()
}

#[tokio::test]
async fn member_signs_in_through_the_browser_and_exchanges_the_code_for_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;

    let cb = browser_sign_in(&app, "boss").await;
    let code = code_of(&cb);
    assert_eq!(code.len(), 64, "two UUIDs without dashes");
    assert!(
        !cb.cookies.iter().any(|c| c.starts_with("recapz_session=")),
        "the browser itself gets no session: {:?}",
        cb.cookies
    );

    let ex = send(&app, exchange(&code, Some(ORIGIN), None)).await;
    assert_eq!(ex.status, StatusCode::OK);
    assert_eq!(ex.cookies.len(), 2, "session and csrf: {:?}", ex.cookies);
    let me = send(
        &app,
        Request::get("/api/me")
            .header(header::COOKIE, ex.cookies.join("; "))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK);
}

#[tokio::test]
async fn a_code_works_once() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    let code = code_of(&browser_sign_in(&app, "boss").await);

    assert_eq!(
        send(&app, exchange(&code, Some(ORIGIN), None)).await.status,
        StatusCode::OK
    );
    let again = send(&app, exchange(&code, Some(ORIGIN), None)).await;
    assert_eq!(again.status, StatusCode::FORBIDDEN);
    assert!(again.cookies.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_code_expires_after_sixty_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    let code = code_of(&browser_sign_in(&app, "boss").await);
    tokio::time::advance(std::time::Duration::from_secs(61)).await;
    assert_eq!(
        send(&app, exchange(&code, Some(ORIGIN), None)).await.status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test(start_paused = true)]
async fn a_code_still_works_just_inside_sixty_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    let code = code_of(&browser_sign_in(&app, "boss").await);
    tokio::time::advance(std::time::Duration::from_secs(59)).await;
    assert_eq!(
        send(&app, exchange(&code, Some(ORIGIN), None)).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn an_unknown_code_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    assert_eq!(
        send(&app, exchange("nope", Some(ORIGIN), None))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn someone_who_is_not_a_member_or_invited_gets_no_code() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    let cb = browser_sign_in(&app, "stranger").await;
    assert_eq!(cb.status, StatusCode::FORBIDDEN);
    assert!(cb.location.is_none());
}

#[tokio::test]
async fn the_exchange_needs_this_sites_origin() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    let code = code_of(&browser_sign_in(&app, "boss").await);
    let stale = "recapz_session=old; recapz_csrf=t";

    // Wrong or missing Origin: refused with or without a session cookie, and the code stays usable.
    for origin in [Some("https://evil.example"), None] {
        for cookie in [None, Some(stale)] {
            let r = send(&app, exchange(&code, origin, cookie)).await;
            assert_eq!(r.status, StatusCode::FORBIDDEN, "{origin:?} {cookie:?}");
            // The handler's own Origin check refuses it, not the CSRF guard.
            assert_eq!(r.body, "wrong origin", "{origin:?} {cookie:?}");
            assert!(r.cookies.is_empty());
        }
    }

    assert_eq!(
        send(&app, exchange(&code, Some(ORIGIN), None)).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_stale_session_cookie_in_the_app_does_not_block_the_exchange() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    let code = code_of(&browser_sign_in(&app, "boss").await);

    // The web view still holds an expired session and sends no x-csrf-token.
    let ex = send(
        &app,
        exchange(
            &code,
            Some(ORIGIN),
            Some("recapz_session=old; recapz_csrf=t"),
        ),
    )
    .await;
    assert_eq!(ex.status, StatusCode::OK);
    let session = ex
        .cookies
        .iter()
        .find(|c| c.starts_with("recapz_session="))
        .unwrap();
    assert_ne!(session, "recapz_session=old");
    let me = send(
        &app,
        Request::get("/api/me")
            .header(header::COOKIE, ex.cookies.join("; "))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(me.status, StatusCode::OK);
}

#[tokio::test]
async fn other_posts_with_a_session_still_need_the_csrf_token() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    let r = send(
        &app,
        Request::post("/auth/logout")
            .header(header::ORIGIN, ORIGIN)
            .header(header::COOKIE, "recapz_session=old; recapz_csrf=t")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_abandoned_desktop_sign_in_does_not_hijack_the_next_web_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    // Starts /auth/desktop and never finishes; the browser keeps the flag cookie.
    let abandoned = send(
        &app,
        Request::get(format!("/auth/desktop?state={STATE}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let flag = abandoned
        .cookies
        .iter()
        .find(|c| c.starts_with("recapz_desktop="))
        .unwrap()
        .clone();

    let start = send(
        &app,
        Request::get("/auth/google")
            .header(header::COOKIE, &flag)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let state = start
        .cookies
        .iter()
        .find_map(|c| c.strip_prefix("recapz_oauth_state="))
        .unwrap()
        .to_owned();
    // The browser applies the removal and keeps only the new state cookie.
    let cb = send(
        &app,
        Request::get(format!("/auth/callback?code=boss&state={state}"))
            .header(header::COOKIE, format!("recapz_oauth_state={state}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(cb.location.as_deref(), Some("/"));
    assert!(cb.cookies.iter().any(|c| c.starts_with("recapz_session=")));
    assert!(
        start.cookies.iter().any(|c| c == "recapz_desktop="),
        "google_start clears the flag: {:?}",
        start.cookies
    );
}

#[tokio::test]
async fn the_code_only_works_with_the_state_the_app_started_with() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;

    // Wrong or missing state: refused, and the code is burned so it cannot be guessed against.
    for state in [Some("some-other-app-state-0123456789"), Some(""), None] {
        let code = code_of(&browser_sign_in(&app, "boss").await);
        let ex = send(&app, exchange_with(&code, state, Some(ORIGIN), None)).await;
        assert_eq!(ex.status, StatusCode::FORBIDDEN, "{state:?}");
        assert!(ex.cookies.is_empty());
        assert_eq!(
            send(&app, exchange(&code, Some(ORIGIN), None)).await.status,
            StatusCode::FORBIDDEN,
            "{state:?}: a wrong try uses the code up"
        );
    }
    // The matching state works.
    let code = code_of(&browser_sign_in(&app, "boss").await);
    assert_eq!(
        send(&app, exchange(&code, Some(ORIGIN), None)).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_desktop_sign_in_needs_a_well_formed_state() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path()).await;
    for uri in [
        "/auth/desktop".to_owned(),
        "/auth/desktop?state=short".to_owned(),
        "/auth/desktop?state=has%20a%20space%20in%20it%20xxxxxxxx".to_owned(),
        format!("/auth/desktop?state={}", "a".repeat(129)),
    ] {
        let r = send(&app, Request::get(&uri).body(Body::empty()).unwrap()).await;
        assert!(r.status.is_client_error(), "{uri}: {:?}", r.status);
        assert!(r.location.is_none(), "{uri}");
    }
}
