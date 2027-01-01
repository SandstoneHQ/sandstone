//! The way from one program of this person to another on the same computer. A socket beside the notes, where a system
//! has those. Windows doesn't for Rust, so there it is a port that only this computer can reach, and a file beside the
//! notes that says which one and holds a secret. Whoever can't read the notes can't read that either, and both ends
//! show that they know it before anything else is said: another program could wait at that port after we are gone.

#[cfg(unix)]
pub use socket::*;
#[cfg(not(unix))]
pub use port::*;

#[cfg(unix)]
mod socket {
    use std::io::Result;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::path::Path;

    pub use std::os::unix::net::UnixStream as Stream;

    pub struct Listener(UnixListener);

    impl Listener {
        pub fn bind(path: &Path) -> Result<Listener> {
            // Left there by one that was killed. There is only one app for these notes, so nobody is listening.
            let _ = std::fs::remove_file(path);
            let l = UnixListener::bind(path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Listener(l))
        }

        pub fn next(&self) -> Result<Stream> { self.0.accept().map(|x| x.0) }

        /// What lets somebody in, once they are here. The file does that already.
        pub fn check(&self) -> impl Fn(&Stream) -> bool + Send + 'static { |_| true }
    }

    pub fn connect(path: &Path) -> Result<Stream> { Stream::connect(path) }

    /// Which file it is, to know whether a newer copy put another one in its place.
    pub fn which(path: &Path) -> Option<u64> {
        std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(path).ok()?).into()
    }

    /// Starts the app, or `sandstone serve` for a `client`. It stays when whoever started it goes.
    pub fn start(program: &Path, client: bool) -> Result<Option<std::process::Child>> {
        let mut run = std::process::Command::new(program);
        if client { run.args(["serve", "--idle"]); }
        std::os::unix::process::CommandExt::process_group(&mut run, 0);
        run.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map(Some)
    }
}

#[cfg(any(not(unix), test))]
#[cfg_attr(unix, allow(dead_code))]
mod port {
    use std::io::{Error, ErrorKind, Read, Result, Write};
    use std::net::{Ipv4Addr, TcpListener};
    use std::path::Path;
    use std::time::Duration;

    use ring::hmac;
    use ring::rand::{SecureRandom, SystemRandom};

    pub use std::net::TcpStream as Stream;

    const PATIENCE: Duration = Duration::from_secs(5);
    type Secret = [u8; 32];

    pub struct Listener {
        l: TcpListener,
        secret: Secret,
    }

    fn random() -> Result<Secret> {
        let mut b = [0; 32];
        SystemRandom::new().fill(&mut b).map_err(|_| Error::other("no random numbers"))?;
        Ok(b)
    }

    impl Listener {
        pub fn bind(path: &Path) -> Result<Listener> {
            let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let secret = random()?;
            let mut all = l.local_addr()?.port().to_be_bytes().to_vec();
            all.extend(secret);
            // Beside it first, so that nobody reads half of it.
            let part = path.with_extension("sock-new");
            std::fs::write(&part, all)?;
            std::fs::rename(&part, path)?;
            Ok(Listener { l, secret })
        }

        pub fn next(&self) -> Result<Stream> {
            let (c, _) = self.l.accept()?;
            c.set_nodelay(true)?;
            Ok(c)
        }

        /// What lets somebody in, once they are here. It can take a moment, so it isn't done while others wait.
        pub fn check(&self) -> impl Fn(&Stream) -> bool + Send + 'static {
            let secret = self.secret;
            move |c| greet(c, &secret).is_ok()
        }
    }

    fn read(path: &Path) -> Result<(u16, Secret)> {
        let all = std::fs::read(path)?;
        let [a, b, secret @ ..] = &all[..] else { return Err(ErrorKind::InvalidData.into()) };
        Ok((u16::from_be_bytes([*a, *b]), secret.try_into().map_err(|_| Error::from(ErrorKind::InvalidData))?))
    }

    fn sign(secret: &Secret, end: u8, nonces: &[&[u8]]) -> hmac::Context {
        let mut c = hmac::Context::with_key(&hmac::Key::new(hmac::HMAC_SHA256, secret));
        c.update(&[end]);
        nonces.iter().for_each(|n| c.update(n));
        c
    }

    fn is(secret: &Secret, end: u8, nonces: &[&[u8]], said: &[u8]) -> Result<()> {
        let mut all = vec![end];
        nonces.iter().for_each(|n| all.extend_from_slice(n));
        hmac::verify(&hmac::Key::new(hmac::HMAC_SHA256, secret), &all, said).map_err(|_| ErrorKind::PermissionDenied.into())
    }

    /// The end that was called: hears a number, signs it with the secret and says one of its own, and hears that one signed.
    fn greet(mut c: &Stream, secret: &Secret) -> Result<()> {
        c.set_read_timeout(Some(PATIENCE))?;
        let mut theirs = Secret::default();
        c.read_exact(&mut theirs)?;
        let mine = random()?;
        c.write_all(&[sign(secret, b'a', &[&theirs, &mine]).sign().as_ref(), &mine].concat())?;
        let mut said = [0; 32];
        c.read_exact(&mut said)?;
        is(secret, b'b', &[&mine, &theirs], &said)?;
        c.set_read_timeout(None)
    }

    pub fn connect(path: &Path) -> Result<Stream> {
        let (port, secret) = read(path)?;
        let mut c = Stream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), PATIENCE)?;
        c.set_nodelay(true)?;
        c.set_read_timeout(Some(PATIENCE))?;
        let mine = random()?;
        c.write_all(&mine)?;
        let mut said = [0; 64];
        c.read_exact(&mut said)?;
        let (signed, theirs) = said.split_at(32);
        is(&secret, b'a', &[&mine, theirs], signed)?;
        c.write_all(sign(&secret, b'b', &[theirs, &mine]).sign().as_ref())?;
        c.set_read_timeout(None)?;
        Ok(c)
    }

    /// Which file it is, to know whether a newer copy put another one in its place.
    pub fn which(path: &Path) -> Option<u64> {
        read(path).ok().map(|(_, s)| u64::from_be_bytes(s[..8].try_into().unwrap_or_default()))
    }

    /// Starts the app, or `sandstone serve` for a `client`. It stays when whoever started it goes. A program that is started here holds
    /// on to what this one writes to, and the agent waits for the end of that until the app is closed. One that the desktop starts doesn't.
    #[cfg(windows)]
    pub fn start(program: &Path, client: bool) -> Result<Option<std::process::Child>> {
        if !client { return rune::open_path(program).map(|()| None).map_err(|e| Error::other(e.to_string())) }
        // The desktop passes no words on, only what is around. So another one of these asks it, and is gone as soon as the client answers.
        let mut run = std::process::Command::new(program);
        run.arg(AWAY).env(AS, "serve");
        run.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map(Some)
    }

    #[cfg(windows)]
    pub const AWAY: &str = "start-serve";
    #[cfg(windows)]
    const AS: &str = "SANDSTONE_AS";

    /// Whether this is the client, started by the desktop.
    #[cfg(windows)]
    pub fn is_client() -> bool { std::env::args_os().len() == 1 && std::env::var(AS).is_ok_and(|a| a == "serve") }

    #[cfg(windows)]
    pub fn away(socket: &Path) {
        let Ok(program) = std::env::current_exe() else { return };
        if rune::open_path(program).is_err() { return }
        for _ in 0..200 {
            std::thread::sleep(Duration::from_millis(100));
            if connect(socket).is_ok() { return }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::port::*;
    use std::io::{Read, Write};
    use std::path::PathBuf;

    fn at(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sandstone-near-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("notes.sock")
    }

    #[test]
    fn who_can_read_the_notes_gets_in() {
        let path = at("in");
        let l = Listener::bind(&path).unwrap();
        let check = l.check();
        let t = std::thread::spawn(move || {
            let mut c = l.next().unwrap();
            assert!(check(&c));
            let mut b = [0; 5];
            c.read_exact(&mut b).unwrap();
            c.write_all(&b).unwrap();
            b
        });
        let mut c = connect(&path).unwrap();
        c.write_all(b"hello").unwrap();
        let mut b = [0; 5];
        c.read_exact(&mut b).unwrap();
        assert_eq!((&t.join().unwrap(), &b), (b"hello", b"hello"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Another program on this computer finds the port, and doesn't know what is in the file.
    #[test]
    fn who_does_not_know_the_secret_stays_out() {
        let path = at("out");
        let l = Listener::bind(&path).unwrap();
        let port = u16::from_be_bytes(std::fs::read(&path).unwrap()[..2].try_into().unwrap());
        for sends in [vec![0; 64], b"{\"call\":\"search\"}\n".repeat(8), Vec::new()] {
            let mut c = Stream::connect(("127.0.0.1", port)).unwrap();
            let came = l.next().unwrap();
            c.write_all(&sends).unwrap();
            c.shutdown(std::net::Shutdown::Write).unwrap();
            assert!(!l.check()(&came));
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Sandstone is gone without tidying up, and something else waits at its port. It is told nothing, also when it says back what it hears.
    #[test]
    fn nobody_else_is_taken_for_sandstone() {
        let path = at("else");
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        std::fs::write(&path, [&l.local_addr().unwrap().port().to_be_bytes()[..], &[7; 32]].concat()).unwrap();
        let t = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut b = [0; 32];
            c.read_exact(&mut b).unwrap();
            c.write_all(&[b, b].concat()).unwrap();
            let mut rest = Vec::new();
            let _ = c.read_to_end(&mut rest);
            rest
        });
        assert!(connect(&path).is_err());
        assert!(t.join().unwrap().is_empty());
        for wrong in [&b""[..], b"x", &[1; 20]] {
            std::fs::write(&path, wrong).unwrap();
            assert!(connect(&path).is_err() && which(&path).is_none());
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// The one that goes only takes its own file with it.
    #[test]
    fn a_newer_one_is_another_file() {
        let path = at("newer");
        let _a = Listener::bind(&path).unwrap();
        let was = which(&path);
        let _b = Listener::bind(&path).unwrap();
        assert!(was.is_some() && which(&path).is_some() && was != which(&path));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
