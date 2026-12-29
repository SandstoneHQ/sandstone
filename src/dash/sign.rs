//! Signing in to an MCP server in the browser, the way the protocol describes it (OAuth 2.1 with PKCE). Sandstone never
//! sees a password. What it gets for it is kept in the secure storage of this device, see `keys.rs`.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ring::rand::SecureRandom;
use rune_json::{Value, json};

use super::board::escaped;
use super::web::{self, Call, Stop};
use super::keys;

/// One at a time: two that renew the same sign-in at once would undo each other's.
static TURN: Mutex<()> = Mutex::new(());

/// What a server said about where to sign in, until somebody does.
fn hints() -> &'static Mutex<HashMap<String, String>> {
    static H: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    H.get_or_init(Mutex::default)
}

pub fn remember(url: &str, said: &str) {
    if let Ok(mut h) = hints().lock() { h.insert(url.into(), said.into()); }
}

pub fn name(url: &str) -> String {
    format!("mcp {}", url.split(['?', '#']).next().unwrap_or(url).trim_end_matches('/'))
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned()
}

pub fn random(n: usize) -> String {
    let mut b = vec![0u8; n];
    // Without random numbers nothing here is safe, so it stops.
    ring::rand::SystemRandom::new().fill(&mut b).expect("the system gives random numbers");
    coded(&b)
}

/// Base64 for addresses, without the signs at the end.
fn coded(b: &[u8]) -> String {
    rune_base64::URL_SAFE_NO_PAD.encode(b)
}

/// What proves who asks, renewed when it is nearly over or when `again` says that it didn't work.
pub fn pass(url: &str, near: bool, again: bool) -> Result<Option<String>, Stop> {
    let _turn = TURN.lock();
    let Some(kept) = keys::read(&name(url)).map_err(Stop::Wrong)? else { return Ok(None) };
    let Ok(v) = rune_json::parse_owned(&kept) else { return Ok(None) };
    let until = v.get("until").and_then(Value::as_i64).unwrap_or(i64::MAX);
    if !again && crate::when::now() < until - 60 { return Ok(Some(s(&v, "access"))) }
    let renew = s(&v, "refresh");
    if renew.is_empty() { return if again { Err(Stop::SignIn) } else { Ok(Some(s(&v, "access"))) } }
    let mut form = vec![("grant_type", "refresh_token".to_owned()), ("refresh_token", renew.clone()), ("client_id", s(&v, "client")), ("resource", s(&v, "resource"))];
    if !s(&v, "secret").is_empty() { form.push(("client_secret", s(&v, "secret"))) }
    let got = match post_form(&s(&v, "token"), &form, near) {
        Ok(g) => g,
        // Away is not the same as signed out.
        Err(e @ (Stop::Busy(_) | Stop::Wrong(_))) if !matches!(&e, Stop::Wrong(w) if w.starts_with("It says")) => return Err(e),
        Err(_) => return Err(Stop::SignIn),
    };
    keep(url, &got, &s(&v, "client"), &s(&v, "secret"), &s(&v, "token"), &s(&v, "resource"), &renew).map(Some)
}

fn keep(url: &str, got: &Value, client: &str, secret: &str, token: &str, resource: &str, was: &str) -> Result<String, Stop> {
    let access = s(got, "access_token");
    if access.is_empty() { return Err(Stop::SignIn) }
    let refresh = Some(s(got, "refresh_token")).filter(|r| !r.is_empty()).unwrap_or_else(|| was.to_owned());
    let mut v = vec![("access".to_owned(), Value::from(access.as_str())), ("refresh".into(), Value::from(refresh)), ("client".into(), Value::from(client)), ("secret".into(), Value::from(secret)), ("token".into(), Value::from(token)), ("resource".into(), Value::from(resource))];
    if let Some(n) = got.get("expires_in").and_then(Value::as_i64) { v.push(("until".into(), Value::from(crate::when::now() + n.clamp(0, 366 * 86_400)))) }
    keys::write(&name(url), &rune_json::to_string(&Value::from(v)).unwrap_or_default()).map_err(Stop::Wrong)?;
    Ok(access)
}

fn form(all: &[(&str, String)]) -> String {
    all.iter().filter(|x| !x.1.is_empty()).map(|(k, v)| format!("{k}={}", escaped(v))).collect::<Vec<_>>().join("&")
}

fn post_form(url: &str, all: &[(&str, String)], near: bool) -> Result<Value, Stop> {
    safe(url, near)?;
    let c = Call { url: url.into(), post: true, headers: vec![("Content-Type".into(), "application/x-www-form-urlencoded".into()), ("Accept".into(), "application/json".into())], body: form(all).into_bytes() };
    reply(&c, near)
}

fn reply(c: &Call, near: bool) -> Result<Value, Stop> {
    let mut r = web::send(c, near, 0)?;
    let n = r.status().as_u16();
    if n >= 500 || n == 429 { return Err(Stop::Busy(None)) }
    let v = rune_json::parse_owned(&web::text(&mut r)?).unwrap_or(Value::Null);
    if (200..300).contains(&n) { Ok(v) } else { Err(Stop::Wrong(web::said(&v).map_or_else(|| format!("It says: error {n}"), |w| format!("It says: {w}")))) }
}

/// Where somebody signs in is said by a server, so it has to be a safe address.
fn safe(url: &str, near: bool) -> Result<(), Stop> {
    if url.starts_with("https://") || near && url.starts_with("http://127.0.0.1:") { Ok(()) } else { Err(Stop::Wrong("Its sign-in isn\u{2019}t at a safe address, so Sandstone doesn\u{2019}t go there.".into())) }
}

fn page(url: &str, near: bool) -> Option<Value> {
    safe(url, near).ok()?;
    let c = Call { url: url.into(), headers: vec![("Accept".into(), "application/json".into()), ("MCP-Protocol-Version".into(), "2025-06-18".into())], ..Call::default() };
    reply(&c, near).ok().filter(|v| v.as_object().is_some())
}

/// An address in two: up to the slash after the name, and the rest.
fn split(url: &str) -> (String, String) {
    let at = url.find("://").map_or(0, |i| i + 3);
    let n = url[at..].find('/').map_or(url.len(), |i| at + i);
    (url[..n].to_owned(), url[n..].split(['?', '#']).next().unwrap_or("").trim_end_matches('/').to_owned())
}

/// The part of the header that says `k="…"`.
fn part(header: &str, k: &str) -> Option<String> {
    let i = header.find(&format!("{k}="))? + k.len() + 1;
    let r = &header[i..];
    Some(match r.strip_prefix('"') { Some(r) => r.split('"').next()?.to_owned(), None => r.split([',', ' ']).next()?.to_owned() })
}

struct Door {
    enter: String,
    token: String,
    register: String,
    scope: String,
    resource: String,
    issuer: String,
}

/// Finds out where to sign in for a server.
fn door(url: &str, near: bool) -> Result<Door, Stop> {
    let hint = hints().lock().ok().and_then(|h| h.get(url).cloned()).unwrap_or_default();
    let (base, path) = split(url);
    let about = part(&hint, "resource_metadata").and_then(|u| page(&u, near))
        .or_else(|| page(&format!("{base}/.well-known/oauth-protected-resource{path}"), near))
        .or_else(|| page(&format!("{base}/.well-known/oauth-protected-resource"), near));
    let issuer = about.as_ref().and_then(|v| v.get("authorization_servers")?.as_array()?.first()?.as_str().map(str::to_owned)).unwrap_or_else(|| base.clone());
    let (ib, ip) = split(&issuer);
    let meta = [format!("{ib}/.well-known/oauth-authorization-server{ip}"), format!("{ib}/.well-known/openid-configuration{ip}"), format!("{ib}{ip}/.well-known/openid-configuration")].iter().find_map(|u| page(u, near).filter(|v| !s(v, "authorization_endpoint").is_empty()));
    // What belongs to one sign-in must not be said by another one.
    let named = meta.as_ref().map(|m| s(m, "issuer")).filter(|i| !i.is_empty());
    if named.as_ref().is_some_and(|i| !crate::leave::belongs(super::board::host(i), super::board::host(&issuer))) { return Err(Stop::Wrong("Its sign-in says that it belongs to another service, so Sandstone stopped.".into())) }
    // Without a description, the old places.
    let m = meta.unwrap_or_else(|| json!({ "authorization_endpoint": format!("{ib}/authorize"), "token_endpoint": format!("{ib}/token"), "registration_endpoint": format!("{ib}/register") }));
    if let Some(all) = m.get("code_challenge_methods_supported").and_then(Value::as_array) && !all.iter().any(|x| x.as_str() == Some("S256")) {
        return Err(Stop::Wrong("Its sign-in is too old to be safe, so Sandstone doesn\u{2019}t use it. Ask the service for an API key.".into()));
    }
    let list = |v: Option<&Value>| v.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let scope = part(&hint, "scope").unwrap_or_else(|| list(about.as_ref().and_then(|a| a.get("scopes_supported"))));
    let resource = about.as_ref().map(|a| s(a, "resource")).filter(|r| !r.is_empty()).unwrap_or_else(|| format!("{base}{path}"));
    // What one server hands out must not be for another one.
    if split(&resource).0 != base { return Err(Stop::Wrong("Its sign-in is for another service, so Sandstone stopped.".into())) }
    let d = Door { enter: s(&m, "authorization_endpoint"), token: s(&m, "token_endpoint"), register: s(&m, "registration_endpoint"), scope, resource, issuer: named.unwrap_or(issuer) };
    safe(&d.enter, near)?;
    safe(&d.token, near)?;
    Ok(d)
}

const DONE: &str = "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'><title>Signed in</title><style>body{font:17px/1.5 system-ui;display:grid;place-items:center;height:90vh;margin:0;color:#1f1d1a;background:#fbfaf7}@media(prefers-color-scheme:dark){body{color:#eee;background:#191817}}p{opacity:.65;margin:.3em}h1{font-size:24px;margin:0}div{text-align:center}</style><div><h1>TITLE</h1><p>WORDS</p></div>";

/// Lets somebody sign in. `show` opens the page in their browser, and `stop` ends the waiting.
pub fn enter(url: &str, near: bool, stop: &Arc<AtomicBool>, show: impl FnOnce(String)) -> Result<(), Stop> {
    let d = door(url, near)?;
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| Stop::Wrong("This device can\u{2019}t wait for the answer of the browser.".into()))?;
    let port = l.local_addr().map_err(|_| Stop::Wrong("This device can\u{2019}t wait for the answer of the browser.".into()))?.port();
    let back = format!("http://127.0.0.1:{port}/callback");
    if d.register.is_empty() { return Err(Stop::Wrong("This service doesn\u{2019}t let apps like Sandstone sign in by themselves. If it has API keys, write key bearer under its address.".into())) }
    safe(&d.register, near)?;
    let mut about = vec![("client_name".to_owned(), Value::from("Sandstone")), ("redirect_uris".into(), json!([back.as_str()])), ("grant_types".into(), json!(["authorization_code", "refresh_token"])), ("response_types".into(), json!(["code"])), ("token_endpoint_auth_method".into(), Value::from("none")), ("application_type".into(), Value::from("native"))];
    if !d.scope.is_empty() { about.push(("scope".into(), Value::from(d.scope.as_str()))) }
    let c = Call { url: d.register.clone(), post: true, headers: vec![("Content-Type".into(), "application/json".into()), ("Accept".into(), "application/json".into())], body: rune_json::to_string(&Value::from(about)).unwrap_or_default().into_bytes() };
    let me = reply(&c, near)?;
    let (client, secret) = (s(&me, "client_id"), s(&me, "client_secret"));
    if client.is_empty() { return Err(Stop::Wrong("The service didn\u{2019}t let Sandstone in.".into())) }
    let (proof, state) = (random(48), random(24));
    let hashed = coded(ring::digest::digest(&ring::digest::SHA256, proof.as_bytes()).as_ref());
    let q = form(&[("response_type", "code".into()), ("client_id", client.clone()), ("redirect_uri", back.clone()), ("code_challenge", hashed), ("code_challenge_method", "S256".into()), ("state", state.clone()), ("scope", d.scope.clone()), ("resource", d.resource.clone())]);
    show(format!("{}{}{q}", d.enter, if d.enter.contains('?') { "&" } else { "?" }));
    let code = wait(&l, &state, &d.issuer, stop)?;
    let mut f = vec![("grant_type", "authorization_code".to_owned()), ("code", code), ("redirect_uri", back), ("client_id", client.clone()), ("code_verifier", proof), ("resource", d.resource.clone())];
    if !secret.is_empty() { f.push(("client_secret", secret.clone())) }
    let got = post_form(&d.token, &f, near)?;
    let _turn = TURN.lock();
    keep(url, &got, &client, &secret, &d.token, &d.resource, "").map(|_| ())
}

/// Waits until the browser comes back with a code, for as long as somebody may need to find their password.
fn wait(l: &TcpListener, state: &str, issuer: &str, stop: &AtomicBool) -> Result<String, Stop> {
    let _ = l.set_nonblocking(true);
    let until = Instant::now() + Duration::from_secs(600);
    while Instant::now() < until {
        if stop.load(Ordering::Relaxed) { return Err(Stop::SignIn) }
        let Ok((mut c, _)) = l.accept() else {
            std::thread::sleep(Duration::from_millis(80));
            continue;
        };
        let _ = c.set_nonblocking(false);
        let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
        let (mut buf, mut n) = ([0u8; 8192], 0);
        while n < buf.len() && !buf[..n].windows(2).any(|w| w == b"\r\n") {
            match c.read(&mut buf[n..]) { Ok(k) if k > 0 => n += k, _ => break }
        }
        let line = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or_default().to_owned();
        let to = line.split(' ').nth(1).unwrap_or_default();
        let get = |k: &str| to.split_once('?').and_then(|(_, q)| q.split('&').find_map(|p| p.strip_prefix(k)?.strip_prefix('='))).map(open);
        // Anything else that knocks here is none of ours, such as the browser asking for an icon.
        let ours = to.starts_with("/callback?") && get("state").as_deref() == Some(state) && get("iss").is_none_or(|i| i.trim_end_matches('/') == issuer.trim_end_matches('/'));
        let answer = |c: &mut std::net::TcpStream, code: &str, title: &str, words: &str| {
            let p = DONE.replace("TITLE", title).replace("WORDS", words);
            let _ = write!(c, "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{p}", p.len());
        };
        if !ours {
            answer(&mut c, "404 Not Found", "Nothing here", "Go back to Sandstone.");
            continue;
        }
        if let Some(code) = get("code") {
            answer(&mut c, "200 OK", "You are signed in", "You can close this page and go back to Sandstone.");
            return Ok(code);
        }
        answer(&mut c, "200 OK", "You weren\u{2019}t signed in", "Go back to Sandstone to try again.");
        return Err(match get("error").as_deref() { Some("access_denied") | None => Stop::SignIn, Some(e) => Stop::Wrong(format!("It says: {}", super::run::human(e))) });
    }
    Err(Stop::Wrong("Nobody signed in for ten minutes. Try again when you are ready.".into()))
}

/// %20 and + as they were.
fn open(v: &str) -> String {
    let b = v.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        match b[i] {
            b'%' if v.get(i + 1..i + 3).is_some_and(|h| u8::from_str_radix(h, 16).is_ok()) => { out.push(u8::from_str_radix(&v[i + 1..i + 3], 16).unwrap_or(b'?')); i += 2 }
            b'+' => out.push(b' '),
            x => out.push(x),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proof_is_hashed_as_the_standard_has_it() {
        // From the standard itself, RFC 7636.
        let h = coded(ring::digest::digest(&ring::digest::SHA256, b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").as_ref());
        assert_eq!(h, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn addresses_and_headers_are_taken_apart() {
        assert_eq!(split("https://a.com/x/mcp?y=1"), ("https://a.com".into(), "/x/mcp".into()));
        assert_eq!(split("https://a.com"), ("https://a.com".into(), String::new()));
        let h = "Bearer error=\"x\", resource_metadata=\"https://a.com/.well-known/r\", scope=read";
        assert_eq!((part(h, "resource_metadata").as_deref(), part(h, "scope").as_deref(), part(h, "nope")), (Some("https://a.com/.well-known/r"), Some("read"), None));
        assert_eq!(open("a%20b+c%zz"), "a b c%zz");
    }

    #[test]
    fn it_signs_in_only_at_safe_addresses() {
        assert!(safe("http://a.com/x", false).is_err() && safe("http://127.0.0.1:9/x", false).is_err() && safe("https://a.com", false).is_ok() && safe("http://127.0.0.1:9/x", true).is_ok());
    }
}
