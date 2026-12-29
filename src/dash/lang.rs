//! The language dashboards are written in. This part turns the text into lines and expressions, and remembers where
//! each one came from, so that a mistake can be pointed at.
//!
//! A line is a name, then values, then maybe a block: `bar "Orders" color blue { show orders }`. Values with spaces
//! around a sign belong together, so `x 1 + 2` has one value and `x 1 -2` has two.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Or,
    And,
    Else,
    Is,
    Not,
    Less,
    Most,
    More,
    Least,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// And its unit, such as `m` in `15m`.
    Number(f64, String),
    Text(String),
    Word(String),
    Call(String, Vec<Expr>),
    Pair(Sign, Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Minus(Box<Expr>),
    Field(Box<Expr>, String),
    At(Box<Expr>, Box<Expr>),
    List(Vec<Expr>),
    /// A text with values in it.
    Join(Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub what: What,
    /// The byte it begins at.
    pub at: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub name: String,
    /// What a line brings in itself: the name after `let`, or those before `in`.
    pub names: Vec<String>,
    pub values: Vec<Expr>,
    pub inside: Vec<Line>,
    /// It has a block, which may be empty.
    pub block: bool,
    /// Text that isn't in this language: an address, or data as JSON.
    pub raw: String,
    pub at: usize,
    pub to: usize,
}

/// What is wrong, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
    pub at: usize,
    pub why: String,
}

impl Wrong {
    pub fn new(at: usize, why: impl Into<String>) -> Wrong {
        Wrong { at, why: why.into() }
    }

    /// The line it is on, counted from one.
    pub fn line(&self, of: &str) -> usize {
        of.as_bytes()[..self.at.min(of.len())].iter().filter(|b| **b == b'\n').count() + 1
    }
}

type Read<T> = Result<T, Wrong>;

const DEEPEST: usize = 60;
/// How many values can stand in each other in the end. Signs and fields after each other count too.
const TALLEST: usize = 75;
/// Longer than any dashboard a person or an agent writes.
pub const LONGEST: usize = 64 << 10;

/// The lines whose rest is not in this language.
const RAW: [&str; 5] = ["get", "post", "mcp", "json", "about"];

struct Reader<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
    deep: usize,
    /// How tall the tallest value is of those read since somebody last asked.
    tall: usize,
}

fn letter(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b >= 128
}

pub fn read(s: &str) -> Read<Vec<Line>> {
    if s.len() > LONGEST {
        return Err(Wrong::new(LONGEST, "This is too long for one dashboard."));
    }
    Reader { s, b: s.as_bytes(), i: 0, deep: 0, tall: 0 }.lines(None)
}

impl Reader<'_> {
    fn here(&self) -> u8 {
        self.ahead(0)
    }

    /// 0 at the end.
    fn ahead(&self, n: usize) -> u8 {
        self.b.get(self.i + n).copied().unwrap_or(0)
    }

    fn bad<T>(&self, why: &str) -> Read<T> {
        Err(Wrong::new(self.i, why))
    }

    /// Skips spaces and comments, and line ends as well where they mean nothing.
    fn skip(&mut self, ends: bool) {
        loop {
            match self.here() {
                b' ' | b'\t' | b'\r' => self.i += 1,
                b'\n' if ends => self.i += 1,
                b'/' if self.ahead(1) == b'/' => while self.i < self.b.len() && self.here() != b'\n' { self.i += 1 },
                _ => return,
            }
        }
    }

    fn word(&mut self) -> String {
        let from = self.i;
        while letter(self.here()) || self.here().is_ascii_digit() {
            self.i += 1;
        }
        self.s[from..self.i].to_owned()
    }

    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return self.bad("Too many brackets inside each other.");
        }
        let out = f(self)?;
        self.deep -= 1;
        Ok(out)
    }

    fn lines(&mut self, opened: Option<usize>) -> Read<Vec<Line>> {
        let mut out = Vec::new();
        loop {
            self.skip(true);
            while self.here() == b';' {
                self.i += 1;
                self.skip(true);
            }
            if self.i >= self.b.len() {
                return match opened {
                    Some(at) => Err(Wrong::new(at, "A block is not closed. Its } is missing.")),
                    None => Ok(out),
                };
            }
            if self.here() == b'}' {
                return if opened.is_some() { Ok(out) } else { self.bad("There is no block to close here.") };
            }
            out.push(self.line()?);
        }
    }

    fn name(&mut self, why: &str) -> Read<String> {
        if letter(self.here()) { Ok(self.word()) } else { self.bad(why) }
    }

    fn line(&mut self) -> Read<Line> {
        let at = self.i;
        let mut l = Line { name: self.name("Every line starts with a word.")?, at, ..Line::default() };
        self.skip(false);
        if RAW.contains(&l.name.as_str()) {
            l.raw = self.raw()?;
            l.to = self.i;
            return Ok(l);
        }
        match l.name.as_str() {
            "for" => {
                loop {
                    let n = self.name("This needs a name, as in for r in rows.")?;
                    self.skip(false);
                    if n == "in" { break }
                    l.names.push(n);
                    if self.here() == b',' {
                        self.i += 1;
                        self.skip(false);
                    }
                }
                if l.names.is_empty() || l.names.len() > 2 {
                    return Err(Wrong::new(at, "This needs a name, as in for r in rows."));
                }
            }
            "let" | "component" | "prop" => {
                l.names.push(self.name("This needs a name after it.")?);
                if l.name == "let" && self.here() == b'(' {
                    self.i += 1;
                    loop {
                        self.skip(true);
                        match self.here() {
                            b')' => break self.i += 1,
                            b',' => self.i += 1,
                            _ => { let n = self.name("Only names go here, as in let half(n) = n / 2.")?; l.names.push(n) }
                        }
                    }
                    if l.names.len() == 1 {
                        return self.bad("A function takes at least one value.");
                    }
                }
                self.skip(false);
                if self.here() == b'=' && self.ahead(1) != b'=' {
                    self.i += 1;
                    self.skip(false);
                }
            }
            // `from mail "Email tool"`, where `mail` is what its data is called.
            "from" if letter(self.here()) => {
                l.names.push(self.word());
                self.skip(false);
            }
            "else" if letter(self.here()) => {
                let at = self.i;
                if self.word() != "if" {
                    return Err(Wrong::new(at, "After else comes a block, or if."));
                }
                l.names.push("if".into());
                self.skip(false);
            }
            _ => {}
        }
        loop {
            self.skip(false);
            match self.here() {
                0 | b'\n' | b'}' | b';' | b'{' => break,
                b',' => self.i += 1,
                _ => { let v = self.whole(false, 0)?; l.values.push(v) }
            }
        }
        if self.here() == b'{' {
            let at = self.i;
            self.i += 1;
            l.inside = self.deeper(|r| r.lines(Some(at)))?;
            self.i += 1;
            l.block = true;
        }
        l.to = self.i;
        Ok(l)
    }

    /// The rest of the line, or everything between brackets, with them when it is data. Brackets in texts don't count.
    fn raw(&mut self) -> Read<String> {
        let from = self.i;
        if !matches!(self.here(), b'{' | b'[') {
            // A block may close on the same line, after a space.
            while self.i < self.b.len() && self.here() != b'\n' && !(self.here() == b'}' && self.b[self.i - 1] == b' ') {
                self.i += 1;
            }
            return Ok(self.s[from..self.i].trim().to_owned());
        }
        let (mut deep, mut quoted) = (0usize, false);
        while self.i < self.b.len() {
            let b = self.here();
            self.i += 1;
            match b {
                b'\\' if quoted => self.i += 1,
                b'"' => quoted = !quoted,
                b'{' | b'[' if !quoted => deep += 1,
                b'}' | b']' if !quoted => {
                    deep -= 1;
                    if deep == 0 {
                        return Ok(self.s[from..self.i].to_owned());
                    }
                }
                _ => {}
            }
        }
        Err(Wrong::new(from, "A block is not closed. Its } is missing."))
    }

    /// The sign here, how strongly it holds, and how long it is.
    fn sign(&self) -> Option<(Sign, usize, usize)> {
        let n = self.ahead(1);
        Some(match self.here() {
            b'|' if n == b'|' => (Sign::Or, 1, 2),
            b'?' if n == b'?' => (Sign::Else, 1, 2),
            b'&' if n == b'&' => (Sign::And, 2, 2),
            b'=' if n == b'=' => (Sign::Is, 3, 2),
            b'!' if n == b'=' => (Sign::Not, 3, 2),
            b'<' if n == b'=' => (Sign::Most, 4, 2),
            b'>' if n == b'=' => (Sign::Least, 4, 2),
            b'<' => (Sign::Less, 4, 1),
            b'>' => (Sign::More, 4, 1),
            b'+' => (Sign::Add, 5, 1),
            b'-' => (Sign::Sub, 5, 1),
            b'*' => (Sign::Mul, 6, 1),
            b'/' if n != b'/' => (Sign::Div, 6, 1),
            b'%' => (Sign::Rem, 6, 1),
            b'o' | b'a' => {
                let (w, s, holds) = if self.here() == b'o' { ("or", Sign::Or, 1) } else { ("and", Sign::And, 2) };
                let after = self.ahead(w.len());
                if !self.b[self.i..].starts_with(w.as_bytes()) || letter(after) || after.is_ascii_digit() { return None }
                (s, holds, w.len())
            }
            _ => return None,
        })
    }

    /// An expression with its signs. Inside brackets, line ends are only spaces.
    fn whole(&mut self, bracket: bool, least: usize) -> Read<Expr> {
        self.deeper(|r| {
            let was = std::mem::take(&mut r.tall);
            let mut left = r.one(bracket)?;
            loop {
                let start = r.i;
                r.skip(bracket);
                let Some((sign, holds, long)) = r.sign().filter(|s| s.1 > least) else {
                    r.i = start;
                    r.tall = r.tall.max(was);
                    return Ok(left);
                };
                // A sign with a space only in front of it starts the next value.
                let next = r.ahead(long);
                if !bracket && r.i > start && sign == Sign::Sub && next != b' ' && next != b'\t' {
                    r.i = start;
                    r.tall = r.tall.max(was);
                    return Ok(left);
                }
                let at = r.i;
                r.i += long;
                r.skip(bracket);
                let right = r.whole(bracket, holds)?;
                left = Expr { what: What::Pair(sign, Box::new(left), Box::new(right)), at };
                r.taller()?;
            }
        })
    }

    fn taller(&mut self) -> Read<()> {
        self.tall += 1;
        if self.tall > TALLEST { self.bad("This is too long for one line. Give parts of it a name with let.") } else { Ok(()) }
    }

    fn one(&mut self, bracket: bool) -> Read<Expr> {
        let was = std::mem::take(&mut self.tall);
        let e = self.value(bracket)?;
        self.taller()?;
        self.tall = self.tall.max(was);
        Ok(e)
    }

    fn value(&mut self, bracket: bool) -> Read<Expr> {
        let at = self.i;
        let b = self.here();
        let what = match b {
            b'(' => {
                self.i += 1;
                self.skip(true);
                let e = self.whole(true, 0)?;
                self.skip(true);
                if self.here() != b')' {
                    return self.bad("A ) is missing here.");
                }
                self.i += 1;
                e.what
            }
            b'-' | b'!' => {
                self.i += 1;
                let e = Box::new(self.deeper(|r| r.one(bracket))?);
                if b == b'-' { What::Minus(e) } else { What::Not(e) }
            }
            b'[' => What::List(self.several(b']')?),
            b'"' => self.quoted()?,
            b'#' => {
                self.i += 1;
                self.word();
                What::Text(self.s[at..self.i].to_owned())
            }
            b if b.is_ascii_digit() || (b == b'.' && self.ahead(1).is_ascii_digit()) => {
                while self.here().is_ascii_digit() || (self.here() == b'.' && self.ahead(1).is_ascii_digit()) {
                    self.i += 1;
                }
                let Ok(n) = self.s[at..self.i].parse::<f64>() else { return Err(Wrong::new(at, "This number can\u{2019}t be read.")) };
                let from = self.i;
                let after = self.ahead(1);
                if self.here() == b'%' && !after.is_ascii_digit() && !letter(after) && after != b'(' {
                    self.i += 1;
                } else {
                    while letter(self.here()) { self.i += 1 }
                }
                What::Number(n, self.s[from..self.i].to_owned())
            }
            b if letter(b) => {
                let name = self.word();
                // `not a == b` turns the whole question around.
                if name == "not" && self.here() != b'(' {
                    self.skip(bracket);
                    return Ok(Expr { what: What::Not(Box::new(self.whole(bracket, 2)?)), at });
                }
                if name == "not" {
                    return Ok(Expr { what: What::Not(Box::new(self.deeper(|r| r.whole(bracket, 2))?)), at });
                }
                if self.here() == b'(' { What::Call(name, self.several(b')')?) } else { What::Word(name) }
            }
            _ => return self.bad("A value is missing here."),
        };
        let mut out = Expr { what, at };
        loop {
            if self.here() == b'.' && letter(self.ahead(1)) {
                self.i += 1;
                let name = self.word();
                out = Expr { what: What::Field(Box::new(out), name), at };
                self.taller()?;
            } else if self.here() == b'[' {
                let mut all = self.several(b']')?;
                if all.len() != 1 {
                    return self.bad("One value goes between these brackets.");
                }
                out = Expr { what: What::At(Box::new(out), Box::new(all.remove(0))), at };
                self.taller()?;
            } else {
                return Ok(out);
            }
        }
    }

    fn several(&mut self, close: u8) -> Read<Vec<Expr>> {
        let from = self.i;
        self.i += 1;
        let mut out = Vec::new();
        loop {
            self.skip(true);
            match self.here() {
                0 => return Err(Wrong::new(from, "This bracket is not closed.")),
                b',' => self.i += 1,
                b if b == close => {
                    self.i += 1;
                    return Ok(out);
                }
                _ => { let e = self.whole(true, 0)?; out.push(e) }
            }
        }
    }

    /// A text. Values go into it with {} around them.
    fn quoted(&mut self) -> Read<What> {
        let at = self.i;
        self.i += 1;
        let (mut parts, mut words) = (Vec::new(), String::new());
        loop {
            match self.here() {
                0 | b'\n' => return Err(Wrong::new(at, "This text is not closed. Its \" is missing.")),
                b'"' => break self.i += 1,
                b'\\' => {
                    self.i += 1;
                    match self.s[self.i..].chars().next() {
                        Some('n') => { words.push('\n'); self.i += 1 }
                        Some(c) => { words.push(c); self.i += c.len_utf8() }
                        None => {}
                    }
                }
                b'{' => {
                    if !words.is_empty() {
                        parts.push(Expr { what: What::Text(std::mem::take(&mut words)), at });
                    }
                    self.i += 1;
                    self.skip(true);
                    let e = self.whole(true, 0)?;
                    parts.push(e);
                    self.skip(true);
                    if self.here() != b'}' {
                        return self.bad("A } is missing in this text.");
                    }
                    self.i += 1;
                }
                _ => {
                    let c = self.s[self.i..].chars().next().unwrap_or(' ');
                    words.push(c);
                    self.i += c.len_utf8();
                }
            }
        }
        if parts.is_empty() {
            return Ok(What::Text(words));
        }
        if !words.is_empty() {
            parts.push(Expr { what: What::Text(words), at });
        }
        Ok(What::Join(parts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(e: &Expr) -> String {
        let all = |v: &[Expr]| v.iter().map(shown).collect::<Vec<_>>().join(", ");
        match &e.what {
            What::Number(n, u) => format!("{n}{u}"),
            What::Text(s) => format!("'{s}'"),
            What::Word(s) => s.clone(),
            What::Call(n, a) => format!("{n}({})", all(a)),
            What::Pair(s, a, b) => format!("({} {s:?} {})", shown(a), shown(b)),
            What::Not(a) => format!("!{}", shown(a)),
            What::Minus(a) => format!("-{}", shown(a)),
            What::Field(a, n) => format!("{}.{n}", shown(a)),
            What::At(a, b) => format!("{}[{}]", shown(a), shown(b)),
            What::List(a) => format!("[{}]", all(a)),
            What::Join(a) => format!("{{{}}}", all(a)),
        }
    }

    fn tree(all: &[Line], deep: usize) -> String {
        all.iter().map(|l| {
            let mut s = format!("{}{}", "  ".repeat(deep), l.name);
            l.names.iter().for_each(|n| s += &format!(" {n}"));
            l.values.iter().for_each(|v| s += &format!(" {}", shown(v)));
            if !l.raw.is_empty() { s += &format!(" <{}>", l.raw) }
            s + "\n" + &tree(&l.inside, deep + 1)
        }).collect()
    }

    fn why(s: &str) -> String {
        match read(s) { Ok(l) => tree(&l, 0), Err(w) => format!("{} {}", w.at, w.why) }
    }

    #[test]
    fn a_dashboard_is_read_into_lines_blocks_and_values() {
        assert_eq!(why("dashboard \"Cold email\" { refresh 15m }\n// a note\nfrom mail \"Tool\" { get https://a.io/x?a=1//2 }\nnumber \"Sent\" { show mail.sent; good up }"),
            "dashboard 'Cold email'\n  refresh 15m\nfrom mail 'Tool'\n  get <https://a.io/x?a=1//2>\nnumber 'Sent'\n  show mail.sent\n  good up\n");
        assert_eq!(why("x 1 -2 3 - 4 a-b (1 +\n 2) -x"), "x 1 -2 (3 Sub 4) (a Sub b) (1 Add 2) -x\n");
        assert_eq!(why("x 1 + 2 * 3 == 7 and !no or 8 - 4 - 2"), "x ((((1 Add (2 Mul 3)) Is 7) And !no) Or ((8 Sub 4) Sub 2))\n");
        assert_eq!(why("x a[0].name max(1, f([2, 3])) #ff00aa 50% .5"), "x a[0].name max(1, f([2, 3])) '#ff00aa' 50% 0.5\n");
        assert_eq!(why("t \"a {r.b + 1} c\\\"\\{ é\""), "t {'a ', (r.b Add 1), ' c\"{ é'}\n");
        assert_eq!(why("for r, i in rows { if i > 2 { a } else if i == 1 { b } else { c } }\nlet half(n) = n / 2\ncomponent my { prop tint blue }"),
            "for r i rows\n  if (i More 2)\n    a\n  else if (i Is 1)\n    b\n  else\n    c\nlet half n (n Div 2)\ncomponent my\n  prop tint 'blue'\n".replace("'blue'", "blue"));
        assert_eq!(why("from x { json {\"a\": \"}\", \"b\": [1]} }"), "from x\n  json <{\"a\": \"}\", \"b\": [1]}>\n");
    }

    #[test]
    fn a_mistake_says_what_is_wrong_and_where() {
        for (s, say) in [("bar {\n a 1", "4 A block is not closed. Its } is missing."), ("a }", "2 There is no block to close here."), ("a (1 + ", "7 A value is missing here."),
            ("a (1", "4 A ) is missing here."), ("a \"b\nc", "2 This text is not closed. Its \" is missing."), ("5 a", "0 Every line starts with a word."), ("for rows {}", "9 This needs a name, as in for r in rows.")] {
            assert_eq!(why(s), say, "{s}");
        }
        assert_eq!(Wrong::new(6, "").line("a\nb\nccc"), 3);
    }

    #[test]
    fn nothing_that_is_written_stops_the_app() {
        let good = "line \"Revénue {a[0].b}\" { let x = max(1, -2) * [3, 4][0]\n for r, i in rows { text \"{r.x}\" at (1 + 2) } json { \"a\": 1 } get https://é.io }";
        for (i, _) in good.char_indices() {
            let _ = read(&good[..i]);
            let next = i + good[i..].chars().next().map_or(0, char::len_utf8);
            for odd in ["{", "}", "(", ")", "\"", "[", "]", ",", ".", "-", "\\", "\n", "é", "%", "#"] {
                let _ = read(&format!("{}{odd}{}", &good[..i], &good[next..]));
            }
        }
        for deep in ["(", "[", "-", "!", "a {", "a(", "\"{"] {
            assert!(read(&format!("a {}", deep.repeat(5000))).is_err(), "{deep}");
        }
        assert!(read(&"a\n".repeat(LONGEST)).is_err());
        // Long lines are as deep as brackets, for whoever goes through them afterwards.
        for (one, end) in [("1+", "1"), ("x || ", "x"), ("1 * 2 + ", "1")] {
            assert!(read(&format!("a {}{end}", one.repeat(5000))).is_err(), "{one}");
            assert!(read(&format!("a {}{end}", one.repeat(30))).is_ok(), "{one}");
        }
        assert!(read(&format!("a b{}", ".c".repeat(5000))).is_err() && read(&format!("a b{}", "[0]".repeat(5000))).is_err());
        let sum = "1+".repeat(40) + "1";
        assert!(read(&format!("a {}", (0..40).fold(sum.clone(), |s, _| format!("({s})+{sum}")))).is_err());
    }
}
