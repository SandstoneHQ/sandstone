//! What is asked once and answered once: signing in, paying, spaces, people and files.

use std::time::Duration;

use rune_json::Value;
use ureq::Agent;

/// Our server. `SANDSTONE_SERVER` is for tests and for building against another one.
pub fn place() -> Option<String> {
    let p = std::env::var("SANDSTONE_SERVER").ok().or_else(|| option_env!("SANDSTONE_SERVER").map(str::to_owned))?;
    Some(p.trim_end_matches('/').to_owned()).filter(|p| !p.is_empty())
}

#[derive(Clone)]
pub struct Api {
    pub base: String,
    pub secret: String,
    agent: Agent,
}

/// Why something was not done, in words for a person. `code` is the status, or 0 when nobody answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Fail {
    pub code: u16,
    pub words: String,
}

pub const NOBODY: &str = "The server can\u{2019}t be reached. Are you online?";

impl Api {
    pub fn new(base: String, secret: String) -> Api {
        let config = Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(10))).timeout_recv_response(Some(Duration::from_secs(30)))
            .user_agent(format!("Sandstone/{}", crate::update::VERSION)).max_redirects(0).build();
        Api { base, secret, agent: config.new_agent() }
    }

    fn nobody<T>(_: T) -> Fail {
        Fail { code: 0, words: NOBODY.into() }
    }

    /// Asks for `path` under `/api`. An answer without anything in it is `Null`.
    pub fn ask(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Fail> {
        let url = format!("{}/api{path}", self.base);
        let bearer = format!("Bearer {}", self.secret);
        let text = body.map(|b| rune_json::to_string(b).unwrap_or_default());
        let mut req = ureq::http::Request::builder().method(method).uri(&url).header("Accept", "application/json").header("Sandstone-Speaks", super::wire::SPEAKS);
        if !self.secret.is_empty() {
            req = req.header("Authorization", &bearer);
        }
        let mut res = match text {
            Some(t) => self.agent.run(req.header("Content-Type", "application/json").body(t).map_err(Self::nobody)?),
            None => self.agent.run(req.body(()).map_err(Self::nobody)?),
        }.map_err(Self::nobody)?;
        let code = res.status().as_u16();
        let text = res.body_mut().with_config().limit(8 << 20).read_to_string().map_err(Self::nobody)?;
        let v = if text.trim().is_empty() { Value::Null } else { rune_json::parse_owned(&text).unwrap_or(Value::Null) };
        if (200..300).contains(&code) {
            return Ok(v);
        }
        let words = v.get("message").and_then(|m| m.as_str()).filter(|m| !m.is_empty() && code < 500).map(str::to_owned);
        Err(Fail { code, words: words.unwrap_or_else(|| match code {
            401 => "This device was signed out".into(),
            404 => "That isn\u{2019}t there any more".into(),
            429 => "Too many tries. Wait a minute".into(),
            _ => "Something went wrong on the server. Try again".into(),
        }) })
    }

    /// Sends a file to the address that the server gave for it, which is not ours to say who we are to.
    pub fn send(&self, method: &str, url: &str, headers: &[(String, String)], bytes: &[u8]) -> Result<(), Fail> {
        let mut req = ureq::http::Request::builder().method(method).uri(url);
        for (k, v) in headers.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("content-length")) {
            req = req.header(k, v);
        }
        let res = self.agent.run(req.body(bytes).map_err(Self::nobody)?).map_err(Self::nobody)?;
        let code = res.status().as_u16();
        if (200..300).contains(&code) { Ok(()) } else { Err(Fail { code, words: "The file could not be sent".into() }) }
    }

    pub fn get(&self, url: &str, most: u64) -> Result<Vec<u8>, Fail> {
        let mut res = self.agent.get(url).call().map_err(Self::nobody)?;
        let code = res.status().as_u16();
        if code != 200 {
            return Err(Fail { code, words: "The file could not be fetched".into() });
        }
        res.body_mut().with_config().limit(most).read_to_vec().map_err(Self::nobody)
    }
}
