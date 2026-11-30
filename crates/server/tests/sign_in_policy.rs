//! Who can sign in per workspace: the admin-only setting, and what the Google callback does with it.
use axum::{
    body::Body,
    extract::Form,
    http::{header, Request, StatusCode},
    routing::{get, post},
    Json, Router,
};
use http_body_util::BodyExt;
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

/// Mock Google: the code picks the account; `unverified` is Google's own "email not verified".
async fn mock_google() -> String {
    let app = Router::new()
        .route(
            "/token",
            post(|Form(f): Form<HashMap<String, String>>| async move {
                Json(serde_json::json!({ "access_token": f["code"] }))
            }),
        )
        .route(
            "/userinfo",
            get(|h: axum::http::HeaderMap| async move {
                let at = h[header::AUTHORIZATION].to_str().unwrap().to_owned();
                let (email, verified, hd) = match at.trim_start_matches("Bearer ") {
                    "inside" => ("alice@example.com", true, Some("example.com")),
                    "unverified" => ("carol@example.com", false, Some("example.com")),
                    "personal" => ("frank@example.com", true, None),
                    "spoof" => ("gina@example.com", true, Some("other.com")),
                    "lookalike" => ("bob@evil-example.com", true, Some("evil-example.com")),
                    "subdomain" => ("dave@mail.example.com", true, Some("mail.example.com")),
                    _ => ("eve@other.com", true, Some("other.com")),
                };
                Json(serde_json::json!({ "email": email, "email_verified": verified, "hd": hd }))
            }),
        );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    base
}

async fn app(dir: &std::path::Path, domain_rule: bool) -> Router {
    let base = mock_google().await;
    let cfg = Config {
        data_dir: dir.into(),
        dev_login: true,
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
    if domain_rule {
        let tid = db::tenant_ids(&control).unwrap().remove(0);
        let p = db::SignInPolicy {
            policy: "domain".into(),
            domain: Some("example.com".into()),
        };
        db::set_sign_in_policy(&control, &tid, &p).unwrap();
    }
    routes::router(cfg, Arc::new(Mutex::new(control)))
}

async fn google_sign_in(app: &Router, code: &str) -> (StatusCode, Vec<String>) {
    let start = app
        .clone()
        .oneshot(Request::get("/auth/google").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let state = start
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .find_map(|v| {
            v.to_str()
                .unwrap()
                .strip_prefix("recapz_oauth_state=")
                .map(|s| s.split(';').next().unwrap().to_owned())
        })
        .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::get(format!("/auth/callback?code={code}&state={state}"))
                .header(header::COOKIE, format!("recapz_oauth_state={state}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let cookies = res
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_owned())
        .collect();
    (res.status(), cookies)
}

fn signed_in(cookies: &[String]) -> bool {
    cookies.iter().any(|c| c.starts_with("recapz_session="))
}

#[tokio::test]
async fn the_callback_admits_only_a_verified_email_at_exactly_the_allowed_domain() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path(), true).await;

    let (s, c) = google_sign_in(&app, "inside").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert!(signed_in(&c), "{c:?}");
    for code in [
        "unverified",
        "personal",
        "spoof",
        "lookalike",
        "subdomain",
        "outside",
    ] {
        let (s, c) = google_sign_in(&app, code).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{code}");
        assert!(!signed_in(&c), "{code}");
    }
    let control = db::open_control(dir.path()).unwrap();
    let rows: Vec<(String, String)> = control
        .prepare("SELECT u.email, m.role FROM memberships m JOIN users u ON u.id = m.user_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        vec![("alice@example.com".to_owned(), "member".to_owned())],
        "one member row, nobody else (the boss has not signed in yet)"
    );
}

#[tokio::test]
async fn without_the_rule_an_uninvited_account_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path(), false).await;
    let (s, c) = google_sign_in(&app, "inside").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!signed_in(&c));
}

#[tokio::test]
async fn only_an_admin_reads_or_changes_the_rule_and_bad_input_saves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(dir.path(), false).await;
    let control = db::open_control(dir.path()).unwrap();
    let tid = db::tenant_ids(&control).unwrap().remove(0);
    control
        .execute(
            "INSERT INTO invites (email, tenant_id, role) VALUES ('amy@example.com', ?1, 'member')",
            [&tid],
        )
        .unwrap();
    let login = |email: &str| {
        Request::post("/auth/dev-login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(r#"{{"email":"{email}"}}"#)))
            .unwrap()
    };
    let session = |r: axum::response::Response| {
        r.headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_owned())
            .find(|c| c.starts_with("recapz_session="))
            .unwrap()
    };
    let boss = session(
        app.clone()
            .oneshot(login("boss@example.com"))
            .await
            .unwrap(),
    );
    let amy = session(app.clone().oneshot(login("amy@example.com")).await.unwrap());
    let call = |method: &str, cookie: &str, body: &str, csrf: bool| {
        let b = Request::builder()
            .method(method)
            .uri("/api/settings/sign-in-policy")
            .header(header::CONTENT_TYPE, "application/json");
        let b = if csrf {
            b.header(header::COOKIE, format!("{cookie}; recapz_csrf=t"))
                .header("x-csrf-token", "t")
        } else {
            b.header(header::COOKIE, cookie)
        };
        b.body(Body::from(body.to_string())).unwrap()
    };
    let send = |req: Request<Body>| async {
        let res = app.clone().oneshot(req).await.unwrap();
        let s = res.status();
        let b = String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec())
            .unwrap();
        (s, b)
    };
    let invited = r#"{"policy":"invited","domain":null}"#;
    let domain = r#"{"policy":"domain","domain":"example.com"}"#;

    assert_eq!(
        send(call("GET", &amy, "", true)).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(call("PUT", &amy, domain, true)).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(call("PUT", &boss, domain, false)).await.0,
        StatusCode::FORBIDDEN,
        "no CSRF token"
    );
    assert_eq!(
        send(call(
            "PUT",
            &boss,
            r#"{"policy":"domain","domain":"@example.com"}"#,
            true
        ))
        .await,
        (
            StatusCode::BAD_REQUEST,
            "domain must look like example.com".to_owned()
        )
    );
    assert_eq!(
        send(call(
            "PUT",
            &boss,
            r#"{"policy":"anyone","domain":null}"#,
            true
        ))
        .await,
        (
            StatusCode::BAD_REQUEST,
            "policy must be invited or domain".to_owned()
        )
    );
    assert_eq!(
        send(call("GET", &boss, "", true)).await,
        (StatusCode::OK, invited.to_owned()),
        "refused changes save nothing"
    );
    assert_eq!(
        send(call(
            "PUT",
            &boss,
            r#"{"policy":"domain","domain":" Example.COM "}"#,
            true
        ))
        .await,
        (StatusCode::OK, domain.to_owned())
    );
    assert_eq!(
        send(call("GET", &boss, "", true)).await,
        (StatusCode::OK, domain.to_owned())
    );
}
