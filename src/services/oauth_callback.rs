//! A single-use desktop redirect. Only the browser with the current state can
//! complete the request. Never echo the query, even on errors.
use anyhow::{bail, ensure, Context, Result};
use oauth2::{AuthorizationCode, CsrfToken, RedirectUrl};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(crate) struct Callback {
    listener: TcpListener,
    host: String,
}

enum Reply {
    Code(String),
    Denied,
}

impl Callback {
    pub fn bind() -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .context("Cannot open a local sign-in callback")?;
        listener.set_nonblocking(true)?;
        let host = listener.local_addr()?.to_string();
        Ok(Self { listener, host })
    }

    /// Entra registers http://localhost and accepts an ephemeral port.
    /// The listener remains restricted to the IPv4 loopback interface.
    pub fn bind_localhost() -> Result<Self> {
        let mut callback = Self::bind()?;
        callback.host = format!("localhost:{}", callback.listener.local_addr()?.port());
        Ok(callback)
    }

    pub fn redirect(&self) -> Result<RedirectUrl> {
        RedirectUrl::new(format!("http://{}/", self.host)).context("Invalid local redirect")
    }

    pub fn wait(
        self,
        state: &CsrfToken,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<AuthorizationCode> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            ensure!(
                !cancelled.load(Ordering::Relaxed),
                "Calendar sign-in cancelled"
            );
            let mut stream = match self.listener.accept() {
                Ok((stream, peer)) if peer.ip().is_loopback() => stream,
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(40));
                    continue;
                }
                Err(_) => bail!("Could not receive the local sign-in response"),
            };
            let reply = self.receive(&mut stream, state, deadline);
            let (status, body) = match &reply {
                Some(Reply::Code(_)) => (
                    "200 OK",
                    "Return to Rust Calendar to check sign-in. You can close this tab.",
                ),
                Some(Reply::Denied) => (
                    "200 OK",
                    "Calendar access was declined. You can close this tab.",
                ),
                None => (
                    "400 Bad Request",
                    "Invalid sign-in response. Return to Rust Calendar.",
                ),
            };
            let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
            let _ = write!(stream,
                "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\n\r\n{body}",body.len());
            match reply {
                Some(Reply::Code(code)) => return Ok(AuthorizationCode::new(code)),
                Some(Reply::Denied) => bail!("Calendar sign-in declined or cancelled"),
                None => continue,
            }
        }
        bail!("Calendar sign-in timed out. Select Connect to try again.")
    }

    fn receive(
        &self,
        stream: &mut TcpStream,
        state: &CsrfToken,
        deadline: Instant,
    ) -> Option<Reply> {
        let mut bytes = [0; 16 * 1024];
        let mut used = 0;
        let limit = deadline.min(Instant::now() + Duration::from_secs(2));
        loop {
            stream
                .set_read_timeout(Some(limit.checked_duration_since(Instant::now())?))
                .ok()?;
            let count = stream.read(&mut bytes[used..]).ok()?;
            if count == 0 {
                return None;
            }
            used += count;
            let mut headers = [httparse::EMPTY_HEADER; 64];
            let mut request = httparse::Request::new(&mut headers);
            if request.parse(&bytes[..used]).ok()?.is_partial() {
                continue;
            }
            let mut hosts = request
                .headers
                .iter()
                .filter(|h| h.name.eq_ignore_ascii_case("host"));
            if request.method != Some("GET")
                || hosts.next()?.value != self.host.as_bytes()
                || hosts.next().is_some()
            {
                return None;
            }
            return parse(request.path?, state.secret());
        }
    }
}

fn parse(path: &str, expected: &str) -> Option<Reply> {
    let query = path.strip_prefix("/?")?;
    let mut state = None;
    let mut code = None;
    let mut error = None;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        let field = match key.as_ref() {
            "state" => &mut state,
            "code" => &mut code,
            "error" => &mut error,
            _ => continue,
        };
        if value.trim().is_empty() || field.replace(value).is_some() {
            return None;
        }
    }
    if state.as_deref()? != expected {
        return None;
    }
    match (code, error) {
        (Some(code), None) => Some(Reply::Code(code.into_owned())),
        (None, Some(_)) => Some(Reply::Denied),
        _ => None,
    }
}
