//! Asking services for the data of a dashboard, straight from this device. Nothing of it goes over our server.

use std::io::{BufRead, BufReader, Read};
use std::net::{IpAddr, Ipv6Addr};
use std::rc::Rc;
use std::time::Duration;

use rune_json::Value;
use ureq::config::RedirectAuthHeaders;
use ureq::http::{Response, Uri};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Body};

use super::board::How;

/// Why there is no data. Some of it a person can do something about.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    Wrong(String),
    /// It wants a key, or another one than it was given.
    Key { had: bool },
    /// Somebody has to sign in there, in the browser.
    SignIn,
    /// The tool may do more than read.
    Changes(String),
    /// Too much for it just now. Seconds to wait, when it said so.
    Busy(Option<i64>),
}

pub const AWAY: &str = "It can\u{2019}t be reached. Are you online?";
const LARGEST: u64 = 4 << 20;

/// What a service is asked with.
#[derive(Clone, Default)]
pub struct Call {
    pub url: String,
    pub post: bool,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Looks names up, and says no to addresses inside somebody's own network: a dashboard that somebody else wrote must
/// not get to a router or to programs on this computer.
#[derive(Debug)]
struct Outside {
    /// Only this computer is asked, for tests.
    near: bool,
    then: DefaultResolver,
}

pub fn is_outside(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.is_multicast() || a.is_documentation()
                || o[0] == 0 || o[0] >= 240 || o[0] == 100 && (64..128).contains(&o[1]) || o[0] == 192 && o[1] == 0 && o[2] == 0 || o[0] == 198 && (18..20).contains(&o[1]))
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            // One that stands for an address of the older kind is judged as that.
            if let Some(v4) = a.to_ipv4_mapped() { return is_outside(v4.into()) }
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] || s[0] == 0x2002 {
                let (hi, lo) = if s[0] == 0x2002 { (s[1], s[2]) } else { (s[6], s[7]) };
                return is_outside(IpAddr::from([(hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8]));
            }
            a != Ipv6Addr::UNSPECIFIED && !a.is_loopback() && !a.is_multicast() && s[0] & 0xfe00 != 0xfc00 && s[0] & 0xffc0 != 0xfe80 && s[0] & 0xffc0 != 0xfec0 && s[..6] != [0; 6] && !(s[0] == 0x2001 && s[1] == 0xdb8)
        }
    }
}

impl Resolver for Outside {
    fn resolve(&self, uri: &Uri, config: &ureq::config::Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let all = self.then.resolve(uri, config, timeout)?;
        let mut out = self.empty();
        for a in all.iter().filter(|a| if self.near { a.ip().is_loopback() } else { is_outside(a.ip()) }) { out.push(*a) }
        if out.is_empty() { Err(ureq::Error::HostNotFound) } else { Ok(out) }
    }
}

pub fn agent(near: bool, hops: u32) -> Agent {
    let config = Agent::config_builder().http_status_as_error(false).https_only(!near).max_redirects(hops).redirect_auth_headers(RedirectAuthHeaders::Never).proxy(None)
        .timeout_connect(Some(Duration::from_secs(15))).timeout_recv_response(Some(Duration::from_secs(60))).timeout_recv_body(Some(Duration::from_secs(60)))
        .user_agent(format!("Sandstone/{}", crate::update::VERSION)).build();
    Agent::with_parts(config, DefaultConnector::default(), Outside { near, then: DefaultResolver::default() })
}

pub fn send(c: &Call, near: bool, hops: u32) -> Result<Response<Body>, Stop> {
    let mut q = ureq::http::Request::builder().method(if c.post { "POST" } else { "GET" }).uri(&c.url);
    for (k, v) in &c.headers { q = q.header(k, v) }
    let wrong = |e: &dyn std::fmt::Display| Stop::Wrong(format!("This can\u{2019}t be asked like that: {e}"));
    let a = agent(near, hops);
    let r = if c.post { a.run(q.body(&c.body[..]).map_err(|e| wrong(&e))?) } else { a.run(q.body(()).map_err(|e| wrong(&e))?) };
    r.map_err(|e| match e {
        ureq::Error::BadUri(_) | ureq::Error::Http(_) | ureq::Error::RequireHttpsOnly(_) => Stop::Wrong("That address isn\u{2019}t right.".into()),
        ureq::Error::TooManyRedirects => Stop::Wrong("That address leads somewhere else, and with a key Sandstone doesn\u{2019}t follow. Write the address it leads to.".into()),
        ureq::Error::Timeout(_) => Stop::Wrong("It took too long to answer.".into()),
        _ => Stop::Wrong(AWAY.into()),
    })
}

pub fn text(r: &mut Response<Body>) -> Result<String, Stop> {
    let b = r.body_mut().with_config().limit(LARGEST).read_to_vec().map_err(|e| Stop::Wrong(if matches!(e, ureq::Error::BodyExceedsLimit(_)) { "It sent more than 4 MB. Ask for less, for example with a limit in the address.".into() } else { AWAY.into() }))?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

pub fn head(r: &Response<Body>, name: &str) -> String {
    r.headers().get(name).and_then(|x| x.to_str().ok()).unwrap_or_default().to_owned()
}

/// Puts the key where the service wants it.
pub fn keyed(c: &mut Call, how: &How, key: &str) {
    match how {
        How::Bearer => c.headers.push(("Authorization".into(), format!("Bearer {key}"))),
        How::Basic => {
            // Some want the key as the name, with nothing for the password.
            let pair = if key.contains(':') { key.to_owned() } else { format!("{key}:") };
            c.headers.push(("Authorization".into(), format!("Basic {}", rune_base64::STANDARD.encode(pair.as_bytes()))));
        }
        How::Header(h) => c.headers.push((h.clone(), key.to_owned())),
        How::Query(q) => {
            let (u, end) = c.url.split_once('#').map_or((c.url.as_str(), None), |x| (x.0, Some(x.1)));
            let end = end.map(|e| format!("#{e}")).unwrap_or_default();
            c.url = format!("{u}{}{}={}{end}", if u.contains('?') { "&" } else { "?" }, super::board::escaped(q), super::board::escaped(key));
        }
    }
}

/// Some services write back what they were sent. Whoever asked must not find the key in that, however it is written.
pub fn without(s: String, key: &str) -> String {
    if key.len() < 4 { return s }
    let mut all = vec![key.to_owned(), super::board::escaped(key), super::board::escaped(key).to_lowercase(), rune_json::to_string(&Value::from(key)).unwrap_or_default().trim_matches('"').to_owned()];
    let hex: String = key.bytes().map(|b| format!("{b:02x}")).collect();
    all.extend([hex.to_uppercase(), hex]);
    // In base64 it looks different after one or two other letters. What only it decides is the middle.
    if key.len() >= 6 {
        for n in 0..3 {
            let mut b = vec![0u8; n];
            b.extend(key.bytes());
            let c = rune_base64::STANDARD_NO_PAD.encode(&b);
            let c = &c[(n * 8).div_ceil(6)..b.len() * 8 / 6];
            all.extend([c.to_owned(), c.replace('+', "-").replace('/', "_"), c.replace('/', "\\/")]);
        }
    }
    all.sort_by_key(|x| std::cmp::Reverse(x.len()));
    all.dedup();
    all.iter().filter(|x| !x.is_empty()).fold(s, |s, k| if s.contains(k.as_str()) { s.replace(k.as_str(), "\u{2022}\u{2022}\u{2022}") } else { s })
}

/// Asks once and reads what comes: JSON, or a sheet with commas.
pub fn get(c: Call, how: &How, key: Option<&str>, near: bool) -> Result<Value, Stop> {
    // A key must not go where the service sends us, so it isn't followed then.
    let hops = if key.is_some() || c.post { 0 } else { 5 };
    get_within(c, how, key, near, hops)
}

/// The same, going on to at most `hops` other addresses.
pub fn get_within(mut c: Call, how: &How, key: Option<&str>, near: bool, hops: u32) -> Result<Value, Stop> {
    c.headers.push(("Accept".into(), "application/json, text/csv;q=0.8, */*;q=0.5".into()));
    if c.post && !c.headers.iter().any(|h| h.0.eq_ignore_ascii_case("content-type")) { c.headers.push(("Content-Type".into(), "application/json".into())) }
    if let Some(k) = key { keyed(&mut c, how, k) }
    let mut r = send(&c, near, hops)?;
    match r.status().as_u16() {
        // It is still working it out.
        202 => return Err(Stop::Busy(Some(5))),
        200..=299 => {}
        300..=399 => return Err(Stop::Wrong(match head(&r, "location").as_str() { "" => "That address leads somewhere else.".into(), to => format!("That address leads to {} now. Write that one.", super::board::host(to)) })),
        401 => return Err(Stop::Key { had: key.is_some() }),
        403 if key.is_none() => return Err(Stop::Key { had: false }),
        403 => return Err(Stop::Wrong("Your key isn\u{2019}t allowed to see this. Give it more rights where you made it.".into())),
        404 | 410 => return Err(Stop::Wrong("There is nothing at that address.".into())),
        429 => return Err(Stop::Busy(head(&r, "retry-after").parse().ok())),
        500.. => return Err(Stop::Busy(None)),
        n => {
            let said = text(&mut r).ok().and_then(|t| rune_json::parse_owned(&t).ok()).and_then(|v| said(&v));
            return Err(Stop::Wrong(said.map_or_else(|| format!("It answered with an error, number {n}."), |s| format!("It says: {s}"))));
        }
    }
    let sheet = head(&r, "content-type").contains("csv");
    let t = text(&mut r)?;
    if sheet { return Ok(rows(&t)) }
    let t = t.trim_start_matches('\u{feff}').trim();
    if t.is_empty() { return Ok(Value::Null) }
    if t.starts_with('<') { return Err(Stop::Wrong("That is a page to look at, not data. Look for the word API or JSON in the help of the service.".into())) }
    if let Ok(v) = rune_json::parse_owned(t) { return Ok(v) }
    // One on each line.
    let lines: Vec<Value> = t.lines().filter(|l| !l.trim().is_empty()).map_while(|l| rune_json::parse_owned(l).ok()).collect();
    if lines.len() > 1 { Ok(Value::from(lines)) } else { Err(Stop::Wrong("What it sent isn\u{2019}t JSON or a sheet with commas.".into())) }
}

/// The words of an error, wherever a service puts them.
pub fn said(v: &Value) -> Option<String> {
    let s = |v: &Value| v.as_str().filter(|s| !s.trim().is_empty()).map(|s| s.trim().chars().take(200).collect::<String>());
    ["message", "error_description", "detail", "error", "title", "errors"].iter().find_map(|k| { let x = v.get(k)?; s(x).or_else(|| said(x)).or_else(|| x.as_array()?.first().and_then(|x| s(x).or_else(|| said(x)))) })
}

/// A sheet as rows with names, where what looks like a number is one.
pub fn rows(s: &str) -> Value {
    let first = s.lines().next().unwrap_or_default();
    let by = [',', ';', '\t'].into_iter().max_by_key(|c| first.matches(*c).count()).unwrap_or(',');
    let mut all = crate::bring::pages::csv(s, by).into_iter();
    let heads: Vec<String> = all.next().unwrap_or_default().iter().enumerate().map(|(i, h)| if h.trim().is_empty() { format!("column {}", i + 1) } else { h.trim().chars().take(200).collect() }).take(200).collect();
    // Every row has all the names again, so a long line of names is worth fewer rows.
    let most = 20_000.min((24 << 20) / heads.iter().map(|h| h.len() + 48).sum::<usize>().max(1));
    Value::from(all.take(most).map(|r| Value::from(heads.iter().zip(r).map(|(h, c)| (h.clone(), cell(&c))).collect::<Vec<_>>())).collect::<Vec<_>>())
}

fn cell(c: &str) -> Value {
    let t = c.trim();
    // A number that begins with 0 is a code, such as that of a city.
    let code = t.len() > 1 && t.starts_with('0') && !t.starts_with("0.") || t.starts_with('+');
    match t.parse::<f64>() { Ok(n) if n.is_finite() && !code && t.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') => super::board::json(&super::run::V::Num(n)), _ => Value::from(t) }
}

/// The answer with this number, from a stream of messages or from one.
pub fn answer(r: &mut Response<Body>, id: i64) -> Result<Value, Stop> {
    let mine = |v: &Value| v.get("id").and_then(Value::as_i64) == Some(id) && (v.get("result").is_some() || v.get("error").is_some());
    if !head(r, "content-type").contains("event-stream") {
        let t = text(r)?;
        let v = rune_json::parse_owned(&t).map_err(|_| Stop::Wrong("It answered with something that isn\u{2019}t MCP.".into()))?;
        return Ok(match v.as_array() { Some(a) => a.iter().find(|v| mine(v)).cloned().unwrap_or(Value::Null), None => v });
    }
    let mut data = String::new();
    let mut lines = BufReader::new(r.body_mut().as_reader().take(LARGEST));
    loop {
        let mut l = Vec::new();
        let n = lines.read_until(b'\n', &mut l).map_err(|_| Stop::Wrong(AWAY.into()))?;
        let l = String::from_utf8_lossy(&l);
        let l = l.trim_end_matches(['\n', '\r']);
        if let Some(d) = l.strip_prefix("data:") {
            if !data.is_empty() { data.push('\n') }
            data.push_str(d.strip_prefix(' ').unwrap_or(d));
        }
        if l.is_empty() && !data.is_empty() {
            if let Some(v) = rune_json::parse_owned(&data).ok().filter(|v| mine(v)) { return Ok(v) }
            data.clear();
        }
        if n == 0 { return Err(Stop::Wrong("It stopped in the middle of its answer.".into())) }
    }
}

/// A list of values shared without copying.
pub type Values = Rc<Vec<super::run::V>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_on_the_internet_are_asked() {
        for s in ["127.0.0.1", "10.1.2.3", "192.168.0.1", "172.20.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "fe80::1", "fd00::1", "::ffff:192.168.1.1", "64:ff9b::a00:1", "2002:7f00:1::", "::"] {
            assert!(!is_outside(s.parse().unwrap()), "{s}");
        }
        for s in ["1.1.1.1", "142.250.1.1", "2606:4700::1111", "::ffff:1.1.1.1"] { assert!(is_outside(s.parse().unwrap()), "{s}") }
    }

    #[test]
    fn a_sheet_becomes_rows_with_names() {
        let v = rows("Day,Sent,Zip,Note\n2026-12-01,12.5,08001,\"a, b\"\n2026-12-02,,1,x\n");
        assert_eq!(rune_json::to_string(&v).unwrap(), r#"[{"Day":"2026-12-01","Sent":12.5,"Zip":"08001","Note":"a, b"},{"Day":"2026-12-02","Sent":"","Zip":1,"Note":"x"}]"#);
    }

    #[test]
    fn a_sheet_with_endless_names_is_cut() {
        let wide = vec!["n".repeat(3000); 1000].join(",") + "\n" + &"1\n".repeat(100_000);
        let v = rows(&wide);
        let v = v.as_array().unwrap();
        assert!(v.len() < 1000 && v[0].as_object().unwrap().iter().all(|(k, _)| k.len() <= 200), "{}", v.len());
    }

    #[test]
    fn a_key_that_comes_back_is_taken_out() {
        let key = "sk_live/Ab+c12\u{22}9xyz";
        let b = |s: String| rune_base64::STANDARD.encode(s.as_bytes());
        for s in [key.to_owned(), super::super::board::escaped(key), b(key.into()), b(format!("{key}:")), b(format!("a{key}")), b(format!("ab{key}zz")), b(format!("Bearer {key}")).replace('+', "-").replace('/', "_"), rune_json::to_string(&Value::from(key)).unwrap()] {
            let out = without(format!("before {s} after"), key);
            assert!(out.starts_with("before ") && out.ends_with(" after") && out.contains("\u{2022}") && !out.contains(&s), "{s} {out}");
        }
        assert_eq!(without("nothing here".into(), key), "nothing here");
    }

    #[test]
    fn the_words_of_an_error_are_found() {
        let s = |t: &str| said(&rune_json::parse_owned(t).unwrap());
        assert_eq!(s(r#"{"error":{"message":"No such plan"}}"#).as_deref(), Some("No such plan"));
        assert_eq!(s(r#"{"errors":[{"detail":"Too old"}]}"#).as_deref(), Some("Too old"));
        assert_eq!(s(r#"{"a":1}"#), None);
    }
}
