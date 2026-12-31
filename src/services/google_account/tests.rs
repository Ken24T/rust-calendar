use super::*;
use crate::services::{credentials::LOCKED, database::Database};
use oauth2::{http, CsrfToken, HttpRequest, HttpResponse};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpStream,
    time::Duration as Timeout,
};
use url::Url;

const ID: &str = "123-demo.apps.googleusercontent.com";
const SECRET: &str = "synthetic-test-secret";

fn database() -> Database {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    db
}

fn stored() -> Credentials {
    Credentials {
        client_id: ID.into(),
        client_secret: SECRET.into(),
        email: "test@example.com".into(),
        access: "synthetic-access".into(),
        refresh: "synthetic-refresh".into(),
        expires_at: Some((Local::now() + Duration::minutes(10)).to_rfc3339()),
        scope: Some(oauth::EVENTS.into()),
    }
}

fn token() -> BasicTokenResponse {
    serde_json::from_str(r#"{"access_token":"fresh","token_type":"Bearer","expires_in":3600}"#)
        .unwrap()
}

fn response(status: u16, body: &str) -> std::io::Result<HttpResponse> {
    Ok(http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(body.as_bytes().to_vec())
        .unwrap())
}

fn browser(host: &str, target: &str, header: &str) -> String {
    let mut stream = TcpStream::connect(host).unwrap();
    stream
        .set_read_timeout(Some(Timeout::from_secs(4)))
        .unwrap();
    write!(stream, "GET {target} HTTP/1.1\r\nHost: {header}\r\n\r\n").unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    reply
}

#[test]
fn loopback_binds_state_and_pkce_to_one_browser_request() {
    use std::cell::RefCell;
    let challenge = RefCell::new(String::new());
    let redirect = RefCell::new(String::new());
    let sender = RefCell::new(None);
    let mock = |request: HttpRequest| {
        assert_eq!(
            request.uri().to_string(),
            "https://oauth2.googleapis.com/token"
        );
        let form: HashMap<_, _> = url::form_urlencoded::parse(request.body()).collect();
        assert_eq!(form["client_id"], ID);
        assert_eq!(form["client_secret"], SECRET);
        assert_eq!(form["grant_type"], "authorization_code");
        assert_eq!(form["code"], "fake+code");
        assert_eq!(form["redirect_uri"], redirect.borrow().as_str());
        let verifier = oauth2::PkceCodeVerifier::new(form["code_verifier"].to_string());
        assert_eq!(
            oauth2::PkceCodeChallenge::from_code_verifier_sha256(&verifier).as_str(),
            challenge.borrow().as_str()
        );
        response(
            200,
            r#"{"access_token":"synthetic","refresh_token":"new","token_type":"bearer","expires_in":3600}"#,
        )
    };
    let result = oauth::authorise(&mock, ID, SECRET, &AtomicBool::new(false), |raw| {
        let url = Url::parse(raw).unwrap();
        assert_eq!(
            url.origin().ascii_serialization(),
            "https://accounts.google.com"
        );
        assert!(!raw.contains(SECRET));
        let fields: HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(fields["scope"], format!("openid email {}", oauth::EVENTS));
        assert_eq!(fields["code_challenge_method"], "S256");
        assert_eq!(fields["access_type"], "offline");
        assert!(!fields.contains_key("code_verifier"));
        *challenge.borrow_mut() = fields["code_challenge"].to_string();
        *redirect.borrow_mut() = fields["redirect_uri"].to_string();
        let local = Url::parse(&fields["redirect_uri"]).unwrap();
        assert_eq!(local.host_str(), Some("127.0.0.1"));
        let host = format!("127.0.0.1:{}", local.port().unwrap());
        let state = fields["state"].to_string();
        *sender.borrow_mut() = Some(std::thread::spawn(move || {
            let good = format!("/?state={state}&code=fake%2Bcode");
            for invalid in [
                "/?state=wrong&code=no".to_string(),
                "/favicon.ico".into(),
                format!("{good}&state={state}"),
                format!("{good}&code=again"),
                format!("{good}&error=access_denied"),
            ] {
                assert!(browser(&host, &invalid, &host).starts_with("HTTP/1.1 400"));
            }
            assert!(browser(&host, &good, "example.invalid").starts_with("HTTP/1.1 400"));
            let reply = browser(&host, &good, &host);
            assert!(reply.starts_with("HTTP/1.1 200"));
            assert!(!reply.contains("fake") && !reply.contains(&state));
            assert!(reply.contains("no-store"));
        }));
        Ok(())
    })
    .unwrap();
    sender.into_inner().unwrap().join().unwrap();
    assert_eq!(result.access_token().secret(), "synthetic");
}

#[test]
fn cancellation_timeout_and_denial_close_the_listener() {
    for (cancel, timeout) in [(true, 5), (false, 0)] {
        let listener = callback::Callback::bind().unwrap();
        let url = Url::parse(listener.redirect().unwrap().as_str()).unwrap();
        let addr = ("127.0.0.1", url.port().unwrap());
        assert!(listener
            .wait(
                &CsrfToken::new_random(),
                &AtomicBool::new(cancel),
                Timeout::from_secs(timeout)
            )
            .is_err());
        assert!(TcpStream::connect(addr).is_err());
    }
    let listener = callback::Callback::bind().unwrap();
    let url = Url::parse(listener.redirect().unwrap().as_str()).unwrap();
    let host = format!("127.0.0.1:{}", url.port().unwrap());
    let worker = std::thread::spawn(move || {
        browser(
            &host,
            "/?state=valid&error=access_denied&error_description=hidden",
            &host,
        )
    });
    let err = listener
        .wait(
            &CsrfToken::new("valid".into()),
            &AtomicBool::new(false),
            Timeout::from_secs(4),
        )
        .unwrap_err();
    assert!(err.to_string().contains("declined"));
    assert!(!worker.join().unwrap().contains("hidden"));
}

#[test]
fn refresh_reuses_same_grant_and_invalid_grant_disconnects_without_logging_the_response() {
    let db = database();
    let conn = db.connection();
    let service = GoogleAccountService::new(conn).unwrap();
    save(conn, None, &stored(), true).unwrap();
    let (first, mut credentials) = service.credentials().unwrap();
    service
        .complete_refresh(&first, &mut credentials, Ok(token()))
        .unwrap();
    assert_eq!(service.valid_access_token().unwrap(), "fresh");
    let (handle, mut refreshed) = service.credentials().unwrap();
    assert_eq!(handle, first);
    assert_eq!(refreshed.refresh, "synthetic-refresh");
    let http = |req: HttpRequest| {
        let form: HashMap<_, _> = url::form_urlencoded::parse(req.body()).collect();
        assert_eq!(form["client_secret"], SECRET);
        assert_eq!(form["refresh_token"], "synthetic-refresh");
        response(
            400,
            r#"{"error":"invalid_grant","error_description":"sensitive-provider-response"}"#,
        )
    };
    let error = oauth::refresh(&http, ID, SECRET, &refreshed.refresh);
    let err = service
        .complete_refresh(&handle, &mut refreshed, error)
        .unwrap_err();
    assert!(!format!("{err:#}").contains("sensitive-provider-response"));
    assert!(Kind::Google.read(conn, &handle).is_err());
    let state = GoogleAccountService::status(conn).unwrap();
    assert!(!state.is_connected());
    assert_eq!(state.oauth_client_id.as_deref(), Some(ID));
}

#[test]
fn restoring_same_profile_after_token_rotation_uses_the_current_grant() {
    use crate::services::backup::BackupService;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("calendar.db");
    let db = Database::open_calendar(&path).unwrap().unwrap();
    let conn = db.connection();
    save(conn, None, &stored(), true).unwrap();
    let backup = BackupService::create_backup(&path, None).unwrap();
    let service = GoogleAccountService::new(conn).unwrap();
    let (handle, mut creds) = service.credentials().unwrap();
    let mut rotated = token();
    rotated.set_refresh_token(Some(oauth2::RefreshToken::new("rotated-refresh".into())));
    service
        .complete_refresh(&handle, &mut creds, Ok(rotated))
        .unwrap();
    BackupService::restore_backup(&backup, &path).unwrap();
    let (restored, current) = service.credentials().unwrap();
    assert_eq!(restored, handle);
    assert_eq!(current.refresh, "rotated-refresh");
    assert_eq!(service.valid_access_token().unwrap(), "fresh");
    service.disconnect().unwrap();
    BackupService::restore_backup(&backup, &path).unwrap();
    assert!(service.valid_access_token().is_err());
}

#[test]
fn reconnect_cannot_inherit_credentials_or_accept_partial_consent() {
    let mut creds = stored();
    assert!(creds.apply(&token(), true).is_err());
    let mut partial = token();
    partial.set_scopes(Some(vec![oauth2::Scope::new("email".into())]));
    assert!(stored().apply(&partial, false).is_err());
    let mock =
        |_: HttpRequest| -> std::io::Result<HttpResponse> { panic!("no token call expected") };
    assert!(oauth::authorise(
        &mock,
        "unknown",
        SECRET,
        &AtomicBool::new(false),
        |_| panic!("no browser expected")
    )
    .is_err());
}

#[test]
fn failed_save_preserves_old_credentials_and_disconnect_removes_them() {
    let db = database();
    let conn = db.connection();
    let service = GoogleAccountService::new(conn).unwrap();
    save(conn, None, &stored(), true).unwrap();
    let original = service.handle().unwrap().unwrap();
    let state = GoogleAccountService::status(conn).unwrap();
    assert!(state.is_connected());
    assert!(!format!("{state:?}").contains("synthetic"));
    assert!(conn
        .query_row(
            "SELECT access_token IS NULL AND refresh_token IS NULL FROM google_account",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    conn.execute_batch("CREATE TEMP TRIGGER reject_update BEFORE UPDATE ON google_account BEGIN SELECT RAISE(ABORT,'failed write'); END;").unwrap();
    assert!(save(conn, Some(&original), &stored(), true).is_err());
    assert_eq!(service.valid_access_token().unwrap(), "synthetic-access");
    conn.execute_batch("DROP TRIGGER reject_update").unwrap();
    service.disconnect().unwrap();
    assert!(Kind::Google.read(conn, &original).is_err());
    assert!(!GoogleAccountService::status(conn).unwrap().is_connected());
}

#[test]
fn locked_store_preserves_legacy_state_and_never_falls_back_to_sqlite() {
    let db = database();
    let conn = db.connection();
    conn.execute(
        "INSERT INTO google_account (id,oauth_client_id,account_email,access_token,refresh_token)
        VALUES(1,?1,'test@example.com','old-access','old-refresh')",
        [ID],
    )
    .unwrap();
    LOCKED.set(true);
    assert!(migrate(conn).is_err());
    assert!(save(conn, None, &stored(), true).is_err());
    assert!(GoogleAccountService::status(conn).unwrap().legacy_pending);
    LOCKED.set(false);
    migrate(conn).unwrap();
    let state = GoogleAccountService::status(conn).unwrap();
    assert!(state.is_connected() && !state.legacy_pending);
    let (_, saved) = GoogleAccountService::new(conn)
        .unwrap()
        .credentials()
        .unwrap();
    assert_eq!(saved.refresh, "old-refresh");
    assert_eq!(saved.access, "old-access");
}
