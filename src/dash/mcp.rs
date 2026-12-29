//! Asking an MCP server for data, without an AI in between: the dashboard names the tool and what to give it.

use rune_json::{Value, json};
use ureq::Body;
use ureq::http::Response;

use super::board::How;
use super::web::{self, Call, Stop};
use super::{keys, sign};

const SPEAKS: &str = "2025-11-25";

/// A tool of a server, as it describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tool {
    pub name: String,
    pub title: String,
    pub about: String,
    /// It says that it changes nothing.
    pub reads: bool,
    /// Its values: name, what it is for, what kind it is, and whether it has to be there.
    pub takes: Vec<(String, String, String, bool)>,
}

pub struct Talk {
    url: String,
    near: bool,
    how: Option<How>,
    /// What says who asks: a key, or what signing in gave.
    pass: Option<String>,
    session: String,
    speaks: String,
    next: i64,
}

impl Talk {
    /// `how` is there for services that want a key. Without it, somebody signs in when the server asks for that.
    pub fn open(url: &str, account: &str, how: Option<How>, near: bool) -> Result<Talk, Stop> {
        let mut t = Talk { url: url.into(), near, pass: None, session: String::new(), speaks: String::new(), next: 0, how };
        t.pass = match &t.how {
            Some(_) => keys::read(&keys::name(super::board::host(url), account)).map_err(Stop::Wrong)?,
            None => sign::pass(url, near, false)?,
        };
        match t.hello() {
            // It ran out before it said it would.
            Err(Stop::SignIn) if t.how.is_none() && t.pass.is_some() => {
                t.pass = sign::pass(url, near, true)?;
                t.hello()?;
            }
            r => r?,
        }
        Ok(t)
    }

    fn hello(&mut self) -> Result<(), Stop> {
        (self.session, self.speaks) = (String::new(), String::new());
        let v = self.ask("initialize", json!({ "protocolVersion": SPEAKS, "capabilities": {}, "clientInfo": { "name": "Sandstone", "version": crate::update::VERSION } }))?;
        self.speaks = v.get("protocolVersion").and_then(Value::as_str).unwrap_or(SPEAKS).to_owned();
        self.post(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        Ok(())
    }

    fn post(&mut self, body: &Value) -> Result<Response<Body>, Stop> {
        let mut c = Call { url: self.url.clone(), post: true, headers: vec![("Content-Type".into(), "application/json".into()), ("Accept".into(), "application/json, text/event-stream".into())], body: rune_json::to_string(body).unwrap_or_default().into_bytes() };
        if !self.session.is_empty() { c.headers.push(("Mcp-Session-Id".into(), self.session.clone())) }
        if !self.speaks.is_empty() { c.headers.push(("MCP-Protocol-Version".into(), self.speaks.clone())) }
        if let Some(p) = &self.pass { web::keyed(&mut c, self.how.as_ref().unwrap_or(&How::Bearer), p) }
        let mut r = web::send(&c, self.near, 0)?;
        match r.status().as_u16() {
            200..=299 => {}
            401 => {
                if self.how.is_some() { return Err(Stop::Key { had: self.pass.is_some() }) }
                sign::remember(&self.url, &web::head(&r, "www-authenticate"));
                return Err(Stop::SignIn);
            }
            403 => return Err(Stop::Wrong("You aren\u{2019}t allowed to see this there.".into())),
            404 | 405 | 410 => return Err(Stop::Wrong("There is no MCP server at that address. It often ends in /mcp.".into())),
            300..=399 => return Err(Stop::Wrong("That address leads somewhere else. Write the one it leads to.".into())),
            429 => return Err(Stop::Busy(web::head(&r, "retry-after").parse().ok())),
            500.. => return Err(Stop::Busy(None)),
            n => {
                let words = web::text(&mut r).ok().and_then(|t| rune_json::parse_owned(&t).ok()).and_then(|v| web::said(&v));
                return Err(Stop::Wrong(words.map_or_else(|| format!("It answered with an error, number {n}."), |s| format!("It says: {s}"))));
            }
        }
        let id = web::head(&r, "mcp-session-id");
        if !id.is_empty() { self.session = id }
        Ok(r)
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, Stop> {
        self.next += 1;
        let id = self.next;
        let mut r = self.post(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let v = web::answer(&mut r, id)?;
        if let Some(e) = v.get("error") { return Err(Stop::Wrong(web::said(e).map_or_else(|| "It answered with an error.".into(), |s| format!("It says: {s}")))) }
        v.get("result").cloned().ok_or_else(|| Stop::Wrong("It answered with something that isn\u{2019}t MCP.".into()))
    }

    pub fn tools(&mut self) -> Result<Vec<Tool>, Stop> {
        let (mut out, mut next) = (Vec::new(), None::<String>);
        for _ in 0..20 {
            let v = self.ask("tools/list", match &next { Some(c) => json!({ "cursor": c.as_str() }), None => json!({}) })?;
            out.extend(v.get("tools").and_then(Value::as_array).into_iter().flatten().filter_map(tool));
            next = v.get("nextCursor").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_owned);
            if next.is_none() { break }
        }
        Ok(out)
    }

    pub fn call(&mut self, name: &str, args: Value) -> Result<Value, Stop> {
        let v = self.ask("tools/call", json!({ "name": name, "arguments": args }))?;
        let words: Vec<&str> = v.get("content").and_then(Value::as_array).into_iter().flatten().filter_map(|c| c.get("text").and_then(Value::as_str)).collect();
        if v.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(Stop::Wrong(format!("It says: {}", words.join(" ").chars().take(240).collect::<String>())));
        }
        if let Some(x) = v.get("structuredContent").filter(|x| !matches!(x, Value::Null)) { return Ok(plain(x)) }
        // Most write their JSON as text.
        let mut all: Vec<Value> = words.iter().filter_map(|w| inner(w)).collect();
        Ok(match all.len() { 0 => json!({ "text": words.join("\n") }), 1 => all.remove(0), _ => Value::from(all) })
    }
}

/// Some put the list alone under a name that says nothing.
fn plain(v: &Value) -> Value {
    match v.as_object() {
        Some(o) if o.len() == 1 => match v.get("result") { Some(Value::String(s)) => inner(s).unwrap_or_else(|| v.clone()), Some(x @ (Value::Array(_) | Value::Object(_))) => x.clone(), _ => v.clone() },
        _ => v.clone(),
    }
}

/// The JSON in a text, also between other words or in a fence.
fn inner(s: &str) -> Option<Value> {
    let s = s.trim();
    let read = |s: &str| rune_json::parse_owned(s).ok().filter(|v| matches!(v, Value::Array(_) | Value::Object(_)));
    read(s).or_else(|| {
        let from = s.find(['{', '['])?;
        let to = s.rfind(['}', ']'])?;
        read(s.get(from..=to)?)
    })
}

fn tool(v: &Value) -> Option<Tool> {
    let s = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().trim().to_owned();
    let name = s(v.get("name"));
    let hints = v.get("annotations");
    let must: Vec<&str> = v.get("inputSchema").and_then(|x| x.get("required")).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let takes = v.get("inputSchema").and_then(|x| x.get("properties")).and_then(Value::as_object).map(|o| o.iter().map(|(k, v)| {
        let kind = match v.get("enum").and_then(Value::as_array) { Some(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "), None => s(v.get("type")) };
        (k.to_string(), s(v.get("description")), kind, must.contains(&&**k))
    }).collect()).unwrap_or_default();
    let title = Some(s(v.get("title"))).filter(|t| !t.is_empty()).unwrap_or_else(|| s(hints.and_then(|h| h.get("title"))));
    let reads = hints.and_then(|h| h.get("readOnlyHint")).and_then(Value::as_bool) == Some(true);
    (!name.is_empty()).then(|| Tool { title: if title.is_empty() { super::run::human(&name) } else { title }, about: s(v.get("description")), reads, takes, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_is_found_in_what_a_tool_says() {
        let s = |t: &str| inner(t).map(|v| rune_json::to_string(&v).unwrap());
        assert_eq!(s("Here you are:\n```json\n{\"sent\": 4}\n```").as_deref(), Some("{\"sent\":4}"));
        assert_eq!(s("[1, 2]").as_deref(), Some("[1,2]"));
        assert_eq!(s("Nothing today"), None);
        assert_eq!(rune_json::to_string(&plain(&json!({ "result": "[{\"a\":1}]" }))).unwrap(), "[{\"a\":1}]");
    }

    #[test]
    fn a_tool_that_says_nothing_about_it_may_change_things() {
        let t = tool(&json!({ "name": "get_stats", "inputSchema": { "properties": { "days": { "type": "number" } }, "required": ["days"] } })).unwrap();
        assert!(!t.reads && t.title == "Get stats" && t.takes == [("days".into(), String::new(), "number".into(), true)]);
        assert!(tool(&json!({ "name": "x", "annotations": { "readOnlyHint": true } })).unwrap().reads);
    }
}
