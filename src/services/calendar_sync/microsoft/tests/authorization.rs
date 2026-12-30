use super::*;
use std::{
    cell::RefCell,
    collections::HashMap,
    io::{Read, Write},
    net::TcpStream,
};

#[test]
fn public_desktop_flow_uses_the_registered_localhost_redirect_and_pkce() {
    let challenge = RefCell::new(String::new());
    let redirect = RefCell::new(String::new());
    let browser = RefCell::new(None);
    let http = |request: HttpRequest| {
        let form: HashMap<_, _> = url::form_urlencoded::parse(request.body()).collect();
        assert_eq!(form["client_id"], CLIENT);
        assert_eq!(form["code"], "fixture");
        assert!(!form.contains_key("client_secret"));
        assert_eq!(form["redirect_uri"], redirect.borrow().as_str());
        let verifier = oauth2::PkceCodeVerifier::new(form["code_verifier"].to_string());
        assert_eq!(
            oauth2::PkceCodeChallenge::from_code_verifier_sha256(&verifier).as_str(),
            challenge.borrow().as_str()
        );
        token_response(
            200,
            json!({"access_token":"volatile","token_type":"Bearer","refresh_token":SECRET}),
        )
    };
    let grant = registration()
        .authorise(&http, &AtomicBool::new(false), |raw| {
            let url = Url::parse(raw).unwrap();
            assert_eq!(
                url.origin().ascii_serialization(),
                "https://login.microsoftonline.com"
            );
            assert_eq!(url.path(), format!("/{TENANT}/oauth2/v2.0/authorize"));
            let params: HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(
                params["scope"],
                "openid profile offline_access https://graph.microsoft.com/Calendars.ReadWrite"
            );
            assert_eq!(params["code_challenge_method"], "S256");
            challenge.replace(params["code_challenge"].to_string());
            redirect.replace(params["redirect_uri"].to_string());
            let callback = Url::parse(&params["redirect_uri"]).unwrap();
            assert_eq!(callback.host_str(), Some("localhost"));
            let port = callback.port().unwrap();
            let state = params["state"].to_string();
            browser.replace(Some(std::thread::spawn(move || {
                let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                write!(
                    stream,
                    "GET /?state={state}&code=fixture HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"
                )
                .unwrap();
                let mut response = String::new();
                stream.read_to_string(&mut response).unwrap();
                assert!(response.contains("200 OK"));
                assert!(!response.contains("fixture"));
            })));
            Ok(())
        })
        .unwrap();
    browser.into_inner().unwrap().join().unwrap();
    assert_eq!(*grant.refresh, SECRET);
}

#[test]
fn invalid_registration_and_missing_grants_fail_without_private_diagnostics() {
    for tenant in [
        "common",
        "organizations",
        "../another/path",
        "https://invalid.example",
    ] {
        assert!(Registration::new(tenant, CLIENT).is_err());
    }
    assert!(Registration::new(TENANT, "").is_err());
    let denied = |_: HttpRequest| {
        token_response(
            400,
            json!({"error":"invalid_grant","error_description":SECRET}),
        )
    };
    let err = registration().refresh(&denied, SECRET).err().unwrap();
    assert!(!format!("{err:?}").contains(SECRET));
    let missing = |_: HttpRequest| {
        token_response(
            200,
            json!({"access_token":"volatile","token_type":"Bearer","scope":"openid profile"}),
        )
    };
    assert!(registration().refresh(&missing, SECRET).is_err());
    let unchanged = |_: HttpRequest| {
        token_response(
            200,
            json!({"access_token":"volatile","token_type":"Bearer","scope":"Calendars.ReadWrite"}),
        )
    };
    assert_eq!(
        *registration().refresh(&unchanged, SECRET).unwrap().refresh,
        SECRET
    );
}
