//! Native-app authorization code flow. Only the system browser sees the login.
use crate::{Error, Result};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use url::{Url, form_urlencoded};

pub(super) const REDIRECT: &str = "http://127.0.0.1/opencfo/callback";
const FAILED: Error = Error::Invalid(
    "Cannot start browser sign-in. Check your default browser and local network permissions.",
);
const CANCELED: Error = Error::Invalid("Brokerage sign-in cancelled.");
static WAITING: AtomicBool = AtomicBool::new(false);

pub fn cancel() -> bool {
    WAITING.swap(false, Ordering::SeqCst)
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| FAILED)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(super) struct Authorization {
    pub redirect: String,
    pub verifier: String,
    pub code: String,
}

pub(super) fn sign_in(endpoint: &str, app_key: &str) -> Result<Authorization> {
    authorize(endpoint, app_key, |url| {
        webbrowser::open(url.as_str()).map_err(|_| FAILED)
    })
}

fn authorize(
    endpoint: &str,
    app_key: &str,
    open: impl FnOnce(&Url) -> Result<()>,
) -> Result<Authorization> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| FAILED)?;
    listener.set_nonblocking(true).map_err(|_| FAILED)?;
    let addr = listener.local_addr().map_err(|_| FAILED)?;
    let mut redirect = Url::parse(REDIRECT).map_err(|_| FAILED)?;
    redirect.set_port(Some(addr.port())).map_err(|_| FAILED)?;
    let verifier = random()?;
    let state = random()?;
    let mut url = Url::parse(endpoint).map_err(|_| FAILED)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", app_key)
        .append_pair("redirect_uri", redirect.as_str())
        .append_pair("state", &state)
        .append_pair("code_challenge_method", "S256")
        .append_pair(
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        );

    WAITING.store(true, Ordering::SeqCst);
    let result = open(&url).and_then(|()| {
        let deadline = Instant::now() + Duration::from_secs(120);
        while WAITING.load(Ordering::SeqCst) {
            if Instant::now() >= deadline {
                return Err(Error::Invalid("Sign-in timed out. Try connecting again."));
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    if let Some(code) = receive(stream, &addr.to_string(), redirect.path(), &state)
                    {
                        return Ok(Authorization {
                            redirect: redirect.into(),
                            verifier,
                            code: code?,
                        });
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                Err(_) => return Err(FAILED),
            }
        }
        Err(CANCELED)
    });
    if cancel() { result } else { Err(CANCELED) }
}

// Ignore unrelated requests (including browser preconnects and favicon requests).
fn receive(mut stream: TcpStream, host: &str, path: &str, state: &str) -> Option<Result<String>> {
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut buf = [0; 8192];
    let mut len = 0;
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut request = httparse::Request::new(&mut headers);
    loop {
        stream
            .set_read_timeout(Some(deadline.checked_duration_since(Instant::now())?))
            .ok()?;
        let n = stream.read(&mut buf[len..]).ok()?;
        if n == 0 {
            return None;
        }
        len += n;
        if buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    if !request.parse(&buf[..len]).ok()?.is_complete() || request.method != Some("GET") {
        return None;
    }
    let mut hosts = request
        .headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case("host"));
    if hosts.next()?.value != host.as_bytes() || hosts.next().is_some() {
        return None;
    }
    let (target, query) = request.path?.split_once('?')?;
    if target != path {
        return None;
    }
    let result = callback(query, state)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(1)))
        .ok()?;
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\nReturn to Open CFO to check the connection. You can close this tab.");
    Some(result)
}

fn callback(query: &str, expected: &str) -> Option<Result<String>> {
    let mut state = None;
    let mut code = None;
    let mut denied = false;
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "state" if state.is_none() => state = Some(value),
            "code" if code.is_none() => code = Some(value),
            "code" | "state" => return None,
            "error" => denied = true,
            _ => {}
        }
    }
    if state? != expected {
        return None;
    }
    if denied {
        return Some(Err(CANCELED));
    }
    Some(Ok(code.filter(|s| !s.is_empty())?.into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn browser_callback_is_bound_to_the_request() {
        assert!(callback("code=one&state=other", "valid").is_none());
        assert!(callback("code=one&code=two&state=valid", "valid").is_none());
        assert!(callback("code=one&state=valid&state=other", "valid").is_none());
        assert!(
            callback("error=access_denied&state=valid", "valid")
                .unwrap()
                .is_err()
        );
        let mut challenge = String::new();
        let auth = authorize("https://example.invalid/authorize", "synthetic", |url| {
            let params: HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(params["code_challenge_method"], "S256");
            assert!(!params.contains_key("code_verifier"));
            challenge = params["code_challenge"].to_string();
            let redirect = Url::parse(&params["redirect_uri"]).unwrap();
            let host = format!("127.0.0.1:{}", redirect.port().unwrap());
            for state in ["invalid", &params["state"]] {
                let mut stream = TcpStream::connect(&host).unwrap();
                write!(
                    stream,
                    "GET {}?state={state}&code=abc%2B1 HTTP/1.1\r\nHost: {host}\r\n\r\n",
                    redirect.path()
                )
                .unwrap();
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(auth.code, "abc+1");
        assert_eq!(auth.verifier.len(), 43);
        assert_eq!(
            challenge,
            URL_SAFE_NO_PAD.encode(Sha256::digest(auth.verifier))
        );
        assert!(
            authorize("https://example.invalid", "key", |_| {
                assert!(cancel());
                Ok(())
            })
            .is_err()
        );
    }
}
