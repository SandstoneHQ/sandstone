//! The list of plugins that other people made and we looked at, in community/plugins.json.
//!
//!     cargo run --example plugins -- add FILE.wasm https://where.it/is.wasm
//!     cargo run --example plugins -- bad ID [UNTIL-VERSION] "Why, in a sentence"
//!     cargo run --example plugins -- sign OUT.json
//!
//! `sign` needs the key that signs versions of Sandstone. docs/plugins.md says what to look at first.

use rune_json::{Value, json, parse_owned, to_string};
use sandstone::plug::{about, cell, list};

const LIST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/community/plugins.json");

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&a.iter().map(String::as_str).collect::<Vec<_>>()) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run(a: &[&str]) -> Result<(), String> {
    let v = parse_owned(&std::fs::read_to_string(LIST).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut seq = v.get("seq").and_then(|s| s.as_i64()).unwrap_or(0);
    let part = |k: &str| v.get(k).and_then(|x| x.as_array()).unwrap_or_default().to_vec();
    let (mut all, mut bad) = (part("plugins"), part("bad"));
    match a {
        ["add", file, url] => {
            let f = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            let x = cell::about(&f)?;
            if x.id.ends_with(".sandstone") { return Err("Only ours end with .sandstone.".into()) }
            if !url.starts_with("https://") { return Err("The address has to begin with https://.".into()) }
            all.retain(|p| p.get("about").and_then(|b| b.get("id")).and_then(|i| i.as_str()) != Some(&x.id));
            println!("{} {} by {}, wants: {}", x.name, x.number(), x.by, x.wants.iter().map(|w| sandstone::plug::window::does(&w.0)).collect::<Vec<_>>().join(", "));
            all.push(json!({ "about": parse_owned(&cell::says(&f)?).map_err(|e| e.to_string())?, "url": *url, "sha256": list::sha(&f) }));
            seq += 1;
        }
        ["bad", id, why] => { bad.push(json!({ "id": *id, "why": *why })); seq += 1 }
        ["bad", id, until, why] => {
            about::version(until).ok_or("That isn\u{2019}t a version.")?;
            bad.push(json!({ "id": *id, "until": *until, "why": *why }));
            seq += 1;
        }
        ["sign", out] => {
            let home = std::env::var("HOME").map_err(|e| e.to_string())?;
            let seed = std::fs::read_to_string(format!("{home}/.config/sandstone-release/seed")).map_err(|_| "The key that signs isn\u{2019}t on this computer.")?;
            let seed = seed_of(seed.trim()).ok_or("That key can\u{2019}t be read.")?;
            let file = list::sign(&to_string(&v).map_err(|e| e.to_string())?, &seed)?;
            let l = list::List::open(&file, include_bytes!("../assets/update.key"))?;
            std::fs::write(out, &file).map_err(|e| e.to_string())?;
            println!("{} plugins, {} taken off, number {}", l.all.len(), l.bad.len(), l.seq);
            return Ok(());
        }
        _ => return Err("add FILE.wasm ADDRESS, bad ID [UNTIL] WHY, or sign OUT.json".into()),
    }
    let line = |v: &[Value]| v.iter().map(|x| to_string(x).unwrap_or_default()).collect::<Vec<_>>().join(",\n    ");
    std::fs::write(LIST, format!("{{\n  \"seq\": {seq},\n  \"plugins\": [\n    {}\n  ],\n  \"bad\": [\n    {}\n  ]\n}}\n", line(&all), line(&bad))).map_err(|e| e.to_string())
}

/// 32 bytes in base64, as Rune's tool writes it.
fn seed_of(s: &str) -> Option<Vec<u8>> {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut held, mut n) = (Vec::new(), 0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        held = held << 6 | ABC.iter().position(|x| *x == c)? as u32;
        n += 6;
        if n >= 8 { n -= 8; out.push((held >> n) as u8) }
    }
    (out.len() == 32).then_some(out)
}
