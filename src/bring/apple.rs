//! Apple Notes has no file to export, so on a Mac the app itself is asked. macOS asks the person first.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

use super::{End, Goes, Into, Note, Refs, Went, html, pages};
use crate::doc::Data;

/// Writes a line of JSON for each note. A locked one has no words to give.
const ASK: &str = r#"
ObjC.import('Foundation');
const app = Application('Notes');
const say = x => $.NSFileHandle.fileHandleWithStandardOutput.writeData($(JSON.stringify(x) + '\n').dataUsingEncoding($.NSUTF8StringEncoding));
const skip = new Set(['Recently Deleted']);
const walk = (f, path) => {
  const name = f.name();
  if (skip.has(name)) return;
  const here = path.concat(name), notes = f.notes;
  const n = notes.length;
  for (let i = 0; i < n; i++) {
    try {
      const x = notes[i], locked = x.passwordProtected();
      say({ folder: here, title: x.name(), body: locked ? '' : x.body(), created: +x.creationDate(), edited: +x.modificationDate(), locked });
    } catch (e) { say({ failed: true, folder: here }); }
  }
  for (let i = 0; i < f.folders.length; i++) walk(f.folders[i], here);
};
const accounts = app.accounts;
let total = 0;
for (let i = 0; i < accounts.length; i++) total += accounts[i].notes.length;
say({ total });
for (let i = 0; i < accounts.length; i++) {
  const a = accounts[i], top = accounts.length > 1 ? [a.name()] : [];
  // An account may list folders in folders beside the others.
  const inner = new Set();
  const under = f => { for (let k = 0; k < f.folders.length; k++) { inner.add(f.folders[k].id()); under(f.folders[k]); } };
  for (let j = 0; j < a.folders.length; j++) under(a.folders[j]);
  for (let j = 0; j < a.folders.length; j++) if (!inner.has(a.folders[j].id())) walk(a.folders[j], top);
}
"#;

pub fn read(into: &mut Into) -> Went {
    // Tests on other computers say what to run instead.
    let run = std::env::var_os("SANDSTONE_APPLE_NOTES");
    let mut c = match &run {
        Some(p) => Command::new(p),
        None => Command::new("/usr/bin/osascript"),
    };
    if run.is_none() { c.args(["-l", "JavaScript", "-e", ASK]); }
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("Apple Notes could not be asked: {e}"))?;
    let out = child.stdout.take().expect("what it says");
    let mut any = false;
    for line in BufReader::new(out).lines() {
        let line = line.map_err(|e| e.to_string())?;
        any = true;
        if let Err(e) = one(&line, into) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    if !ok || !any {
        return Err(End::Failed("Apple Notes didn\u{2019}t let Sandstone read. Allow it in System Settings, under Privacy and Security, Automation".into()));
    }
    into.leave("Whether items in checklists were ticked, which Apple Notes doesn\u{2019}t say");
    Ok(())
}

struct Here<'a>(&'a mut Into);

impl Refs for Here<'_> {
    fn media(&mut self, src: &str, words: &str) -> Option<Data> {
        pages::inline(src).map(|(name, bytes)| self.0.file(&name, bytes, words))
    }

    fn link(&mut self, to: &str) -> Goes {
        pages::outside(to).unwrap_or(Goes::Nowhere)
    }
}

fn one(line: &str, into: &mut Into) -> Went {
    let Ok(v) = rune_json::parse_owned(line) else { return Ok(()) };
    if let Some(n) = v.get("total").and_then(|n| n.as_i64()) {
        into.found(n.max(0) as usize);
        return Ok(());
    }
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
    let folder: Vec<String> = v.get("folder").and_then(|x| x.as_array()).unwrap_or_default().iter().filter_map(|x| x.as_str().map(str::to_owned)).collect();
    let title = text("title");
    if v.get("locked").and_then(|x| x.as_bool()) == Some(true) {
        into.leave(format!("\u{201c}{title}\u{201d}, which is locked"));
        return Ok(());
    }
    if v.get("failed").is_some() {
        into.leave(format!("A note in {} that Apple Notes could not read", folder.last().map_or("Notes", String::as_str)));
        return Ok(());
    }
    let mut blocks = html::blocks(&text("body"), &mut Here(into));
    // The first line is the title there.
    if blocks.first().is_some_and(|d| !d.kind.held() && d.text.trim() == title.trim()) { blocks.remove(0); }
    let at = |k: &str| v.get(k).and_then(|x| x.as_f64()).map(|ms| (ms / 1000.0) as i64);
    into.note(Note { title, blocks, created: at("created"), edited: at("edited"), folder, ..Note::default() })
}
