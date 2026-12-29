//! Talks to a Docker-compatible engine over its own HTTP API: a Unix socket, a Windows named pipe
//! or plain TCP. Only the standard library and `serde_json`, so the binary stays small.

use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the engine listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoint {
    /// A Unix socket.
    Socket(PathBuf),
    /// A Windows named pipe.
    Pipe(String),
    /// `host:port`, without TLS.
    Tcp(String),
}

impl Endpoint {
    /// Parse a `DOCKER_HOST` value. `ssh://` and TLS hosts are not supported.
    pub fn parse(host: &str) -> Option<Self> {
        if let Some(p) = host.strip_prefix("unix://") {
            Some(Self::Socket(p.into()))
        } else if let Some(p) = host.strip_prefix("npipe://") {
            Some(Self::Pipe(p.replace('/', "\\")))
        } else {
            host.strip_prefix("tcp://")
                .or(host.strip_prefix("http://"))
                .map(|h| Self::Tcp(h.trim_end_matches('/').into()))
        }
    }

    /// A short name for the status line.
    pub fn label(&self) -> String {
        match self {
            Self::Socket(p) => {
                let s = p.display().to_string();
                match home() {
                    Some(h) => s.replacen(&h.display().to_string(), "~", 1),
                    None => s,
                }
            }
            Self::Pipe(p) => p.clone(),
            Self::Tcp(h) => h.clone(),
        }
    }

    fn open(&self) -> io::Result<Conn> {
        match self {
            #[cfg(unix)]
            Self::Socket(p) => Ok(Conn::Unix(std::os::unix::net::UnixStream::connect(p)?)),
            #[cfg(windows)]
            Self::Pipe(p) => open_pipe(p),
            Self::Tcp(h) => {
                let addr = std::net::ToSocketAddrs::to_socket_addrs(h.as_str())?
                    .next()
                    .ok_or_else(|| io::Error::other("the address does not resolve"))?;
                Ok(Conn::Tcp(std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3))?))
            }
            #[allow(unreachable_patterns)]
            _ => Err(io::Error::new(io::ErrorKind::Unsupported, "not available on this system")),
        }
    }
}

/// Another client can hold every pipe instance for a moment, so a busy pipe is tried again.
#[cfg(windows)]
fn open_pipe(path: &str) -> io::Result<Conn> {
    const PIPE_BUSY: i32 = 231;
    let mut tries = 0;
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(path) {
            Ok(f) => return Ok(Conn::Pipe(f)),
            Err(e) if e.raw_os_error() == Some(PIPE_BUSY) && tries < 40 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(e),
        }
    }
}

enum Conn {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    #[cfg(windows)]
    Pipe(std::fs::File),
    Tcp(std::net::TcpStream),
}

impl Conn {
    fn set_timeout(&self, t: Option<Duration>) {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => drop(s.set_read_timeout(t)),
            #[cfg(windows)]
            Self::Pipe(_) => {}
            Self::Tcp(s) => drop(s.set_read_timeout(t)),
        }
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.read(buf),
            #[cfg(windows)]
            Self::Pipe(f) => match f.read(buf) {
                // the engine closed its end
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(0),
                r => r,
            },
            Self::Tcp(s) => s.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.write(buf),
            #[cfg(windows)]
            Self::Pipe(f) => f.write(buf),
            Self::Tcp(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.flush(),
            #[cfg(windows)]
            Self::Pipe(f) => f.flush(),
            Self::Tcp(s) => s.flush(),
        }
    }
}

/// How a response says where its body ends.
#[derive(Clone, Copy, Debug)]
enum Framing {
    Chunked,
    Length(u64),
    UntilClose,
}

/// A response body, with the transfer encoding already undone.
pub struct Body {
    inner: BufReader<Conn>,
    framing: Framing,
    left: u64,
    done: bool,
}

impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            match self.framing {
                Framing::Chunked => {
                    self.left = next_chunk(&mut self.inner)?;
                    if self.left == 0 {
                        self.done = true;
                        return Ok(0);
                    }
                }
                Framing::Length(_) => {
                    self.done = true;
                    return Ok(0);
                }
                Framing::UntilClose => self.left = u64::MAX,
            }
        }
        let want = buf.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.inner.read(&mut buf[..want])?;
        if n == 0 {
            self.done = true;
            return Ok(0);
        }
        if !matches!(self.framing, Framing::UntilClose) {
            self.left -= n as u64;
            if self.left == 0 && matches!(self.framing, Framing::Chunked) {
                let mut crlf = [0; 2];
                self.inner.read_exact(&mut crlf)?;
            }
        }
        Ok(n)
    }
}

fn next_chunk(r: &mut impl BufRead) -> io::Result<u64> {
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(0);
    }
    let size = line.trim().split(';').next().unwrap_or_default();
    u64::from_str_radix(size, 16).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))
}

/// A connection to one engine. Every call opens its own connection.
#[derive(Clone, Debug)]
pub struct Engine {
    /// Where it listens.
    pub endpoint: Endpoint,
    /// Its product name and version, for the status line.
    pub version: String,
}

impl Engine {
    /// The first engine that answers.
    pub fn find() -> Result<Self, String> {
        let mut last = None;
        for endpoint in candidates() {
            let mut e = Self { endpoint, version: String::new() };
            match e.get("/version") {
                Ok(v) => {
                    let podman = v["Components"]
                        .as_array()
                        .is_some_and(|c| c.iter().any(|c| c["Name"].as_str().is_some_and(|n| n.contains("Podman"))));
                    let name = if podman { "Podman" } else { "Docker" };
                    e.version = format!("{name} {}", v["Version"].as_str().unwrap_or("?"));
                    return Ok(e);
                }
                Err(err) if exists(&e.endpoint) => last = Some(format!("{}: {err}", e.endpoint.label())),
                Err(_) => {}
            }
        }
        Err(last.unwrap_or_else(|| "No Docker engine is running on this computer.".into()))
    }

    /// Send a request and return the body of a successful answer.
    pub fn open(&self, method: &str, path: &str, streaming: bool) -> Result<Body, String> {
        let io = |e: io::Error| e.to_string();
        let mut conn = self.endpoint.open().map_err(io)?;
        conn.set_timeout(Some(Duration::from_secs(20)));
        let head =
            format!("{method} {path} HTTP/1.1\r\nHost: docker\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
        conn.write_all(head.as_bytes()).map_err(io)?;
        conn.flush().map_err(io)?;
        let mut inner = BufReader::new(conn);
        let (status, framing) = read_head(&mut inner).map_err(io)?;
        let left = if let Framing::Length(n) = framing { n } else { 0 };
        let body = Body { inner, framing, left, done: matches!(framing, Framing::Length(0)) || status == 204 };
        if status >= 400 {
            let mut text = String::new();
            body.take(1 << 16).read_to_string(&mut text).ok();
            let v: Value = serde_json::from_str(&text).unwrap_or_default();
            return Err(v["message"].as_str().map_or_else(|| format!("the engine answered {status}"), str::to_owned));
        }
        if streaming {
            body.inner.get_ref().set_timeout(None);
        }
        Ok(body)
    }

    /// GET a JSON document.
    pub fn get(&self, path: &str) -> Result<Value, String> {
        serde_json::from_reader(self.open("GET", path, false)?).map_err(|e| e.to_string())
    }

    /// Run a request whose answer does not matter.
    pub fn run(&self, method: &str, path: &str) -> Result<(), String> {
        io::copy(&mut self.open(method, path, false)?, &mut io::sink()).map(|_| ()).map_err(|e| e.to_string())
    }
}

fn read_head(r: &mut impl BufRead) -> io::Result<(u16, Framing)> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "not an HTTP answer");
    let mut line = String::new();
    r.read_line(&mut line)?;
    let status = line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or_else(bad)?;
    let mut framing = Framing::UntilClose;
    loop {
        line.clear();
        if r.read_line(&mut line)? == 0 {
            return Err(bad());
        }
        let Some((k, v)) = line.trim_end().split_once(':') else { break };
        if k.eq_ignore_ascii_case("transfer-encoding") && v.trim().eq_ignore_ascii_case("chunked") {
            framing = Framing::Chunked;
        } else if k.eq_ignore_ascii_case("content-length") {
            framing = Framing::Length(v.trim().parse().map_err(|_| bad())?);
        }
    }
    Ok((status, framing))
}

fn exists(e: &Endpoint) -> bool {
    match e {
        Endpoint::Socket(p) => p.exists(),
        Endpoint::Pipe(_) => false,
        Endpoint::Tcp(_) => true,
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

/// Places to look for an engine, in order: `DOCKER_HOST`, the active Docker context, then the
/// sockets that Docker, OrbStack, Colima, Rancher Desktop and Podman use.
fn candidates() -> Vec<Endpoint> {
    if let Some(e) = std::env::var("DOCKER_HOST").ok().filter(|h| !h.is_empty()) {
        return Endpoint::parse(&e).into_iter().collect();
    }
    let mut out: Vec<Endpoint> = Vec::new();
    let mut add = |e: Endpoint| {
        if !out.contains(&e) {
            out.push(e);
        }
    };
    let home = home();
    if let Some(e) = home.as_deref().and_then(context_endpoint) {
        add(e);
    }
    if cfg!(windows) {
        add(Endpoint::Pipe(r"\\.\pipe\docker_engine".into()));
        add(Endpoint::Pipe(r"\\.\pipe\dockerDesktopLinuxEngine".into()));
        add(Endpoint::Pipe(r"\\.\pipe\podman-machine-default".into()));
        return out;
    }
    add(Endpoint::Socket("/var/run/docker.sock".into()));
    if let Some(h) = &home {
        for p in [
            ".docker/run/docker.sock",
            ".docker/desktop/docker.sock",
            ".orbstack/run/docker.sock",
            ".colima/default/docker.sock",
            ".config/colima/default/docker.sock",
            ".rd/docker.sock",
        ] {
            add(Endpoint::Socket(h.join(p)));
        }
    }
    if let Some(run) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        add(Endpoint::Socket(run.join("docker.sock")));
        add(Endpoint::Socket(run.join("podman/podman.sock")));
    }
    out
}

/// The endpoint of the context picked with `docker context use`.
fn context_endpoint(home: &Path) -> Option<Endpoint> {
    let read = |p: PathBuf| -> Option<Value> { serde_json::from_slice(&std::fs::read(p).ok()?).ok() };
    let config = read(home.join(".docker/config.json"))?;
    let current = config["currentContext"].as_str()?;
    std::fs::read_dir(home.join(".docker/contexts/meta")).ok()?.flatten().find_map(|dir| {
        let meta = read(dir.path().join("meta.json"))?;
        (meta["Name"].as_str() == Some(current)).then_some(())?;
        Endpoint::parse(meta["Endpoints"]["docker"]["Host"].as_str()?)
    })
}

/// Splits an attached or logged stream into lines. Without a terminal the engine puts an 8-byte
/// header in front of every piece: the stream (1 out, 2 err), three zeros and a big-endian length.
pub fn read_lines(mut body: impl Read, tty: bool, mut line: impl FnMut(bool, String) -> bool) -> io::Result<()> {
    let mut pending: [Vec<u8>; 2] = Default::default();
    let mut buf = vec![0u8; 16 * 1024];
    let mut feed = |err: bool, bytes: &[u8]| -> bool {
        let p = &mut pending[usize::from(err)];
        for &b in bytes {
            if b == b'\n' {
                let text = plain(&String::from_utf8_lossy(p));
                p.clear();
                if !line(err, text) {
                    return false;
                }
            } else {
                p.push(b);
            }
        }
        true
    };
    if tty {
        loop {
            let n = body.read(&mut buf)?;
            if n == 0 || !feed(false, &buf[..n]) {
                return Ok(());
            }
        }
    }
    loop {
        let mut head = [0u8; 8];
        match body.read_exact(&mut head) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            r => r?,
        }
        let mut left = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        while left > 0 {
            let want = left.min(buf.len());
            let n = body.read(&mut buf[..want])?;
            if n == 0 || !feed(head[0] == 2, &buf[..n]) {
                return Ok(());
            }
            left -= n;
        }
    }
}

/// Drops terminal colour codes and other control characters.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' if chars.peek() == Some(&'[') => {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            '\t' => out.push_str("    "),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// One container, as the list shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Container {
    /// Full id.
    pub id: String,
    /// Name without the leading slash.
    pub name: String,
    /// Image it was started from.
    pub image: String,
    /// `running`, `exited`, `paused`...
    pub state: String,
    /// "Up 3 minutes", "Exited (1) 2 hours ago"...
    pub status: String,
    /// Compose project, or empty.
    pub project: String,
    /// Published ports: host, container.
    pub ports: Vec<(u64, u64)>,
}

impl Container {
    /// Read one entry of `/containers/json`.
    pub fn from_json(v: &Value) -> Self {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        let mut ports: Vec<(u64, u64)> = v["Ports"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((p["PublicPort"].as_u64()?, p["PrivatePort"].as_u64()?)))
            .collect();
        // an IPv4 and an IPv6 binding show up as two entries
        ports.sort_unstable();
        ports.dedup();
        Self {
            id: s("Id"),
            name: v["Names"][0].as_str().unwrap_or_default().trim_start_matches('/').to_owned(),
            image: s("Image"),
            state: s("State"),
            status: s("Status"),
            project: v["Labels"]["com.docker.compose.project"].as_str().unwrap_or_default().to_owned(),
            ports,
        }
    }

    /// Whether its processes are alive (a paused container counts).
    pub fn is_up(&self) -> bool {
        matches!(self.state.as_str(), "running" | "paused" | "restarting")
    }

    /// Whether it stopped with an error. 137 and 143 are what `docker stop` leaves behind.
    pub fn failed(&self) -> bool {
        let fine = ["Exited (0)", "Exited (137)", "Exited (143)"].iter().any(|s| self.status.starts_with(s));
        self.state == "dead" || (self.state == "exited" && !fine)
    }
}

/// One image on disk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Image {
    /// Full id.
    pub id: String,
    /// `name:tag`, or empty for an untagged image.
    pub tag: String,
    /// Bytes on disk.
    pub size: u64,
    /// When it was made, in Unix seconds.
    pub created: i64,
}

impl Image {
    /// Read one entry of `/images/json`.
    pub fn from_json(v: &Value) -> Self {
        Self {
            id: v["Id"].as_str().unwrap_or_default().to_owned(),
            tag: v["RepoTags"][0].as_str().filter(|t| *t != "<none>:<none>").unwrap_or_default().to_owned(),
            size: v["Size"].as_u64().unwrap_or(0),
            created: v["Created"].as_i64().unwrap_or(0),
        }
    }
}

/// One reading of a container's load.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    /// Percent of one core, so two busy cores read 200.
    pub cpu: f64,
    /// Bytes in use, without the file cache, like `docker stats`.
    pub memory: u64,
}

impl Load {
    /// Read one `/stats` message.
    pub fn from_json(v: &Value) -> Option<Self> {
        let (now, before) = (&v["cpu_stats"], &v["precpu_stats"]);
        let used = |s: &Value| s["cpu_usage"]["total_usage"].as_f64();
        let mem = &v["memory_stats"];
        let cache =
            mem["stats"]["inactive_file"].as_u64().or(mem["stats"]["total_inactive_file"].as_u64()).unwrap_or(0);
        let memory = mem["usage"].as_u64()?.saturating_sub(cache);
        let cpu = (|| {
            let total = used(now)? - used(before)?;
            let system = now["system_cpu_usage"].as_f64()? - before["system_cpu_usage"].as_f64()?;
            let cores = now["online_cpus"].as_f64().filter(|c| *c > 0.0)?;
            (system > 0.0 && total >= 0.0).then_some(total / system * cores * 100.0)
        })();
        Some(Self { cpu: cpu.unwrap_or(0.0), memory })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_hosts() {
        assert_eq!(Endpoint::parse("unix:///run/d.sock"), Some(Endpoint::Socket("/run/d.sock".into())));
        assert_eq!(
            Endpoint::parse("npipe:////./pipe/docker_engine"),
            Some(Endpoint::Pipe(r"\\.\pipe\docker_engine".into()))
        );
        assert_eq!(Endpoint::parse("tcp://127.0.0.1:2375"), Some(Endpoint::Tcp("127.0.0.1:2375".into())));
        assert_eq!(Endpoint::parse("ssh://me@box"), None);
    }

    #[test]
    fn reads_heads_and_chunks() {
        let mut r = io::Cursor::new("HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n1a;x=y\r\n");
        let (status, framing) = read_head(&mut r).unwrap();
        assert_eq!(status, 200);
        assert!(matches!(framing, Framing::Chunked));
        assert_eq!(next_chunk(&mut r).unwrap(), 26);
        assert!(read_head(&mut io::Cursor::new("nonsense\r\n\r\n")).is_err());
    }

    fn frame(stream: u8, text: &str) -> Vec<u8> {
        let mut f = vec![stream, 0, 0, 0];
        f.extend((text.len() as u32).to_be_bytes());
        f.extend(text.as_bytes());
        f
    }

    #[test]
    fn splits_log_frames_into_lines() {
        // one line cut into two frames, with an error line in between
        let bytes = [frame(1, "first\nsec"), frame(2, "\u{1b}[31mbad\u{1b}[0m\r\n"), frame(1, "ond\n")].concat();
        let mut got = Vec::new();
        read_lines(io::Cursor::new(bytes), false, |err, l| {
            got.push((err, l));
            true
        })
        .unwrap();
        assert_eq!(got, [(false, "first".into()), (true, "bad".into()), (false, "second".into())]);
    }

    #[test]
    fn reads_terminal_output_as_it_is() {
        let mut got = Vec::new();
        read_lines(io::Cursor::new(b"a\tb\r\nc\n"), true, |_, l| {
            got.push(l);
            true
        })
        .unwrap();
        assert_eq!(got, ["a    b", "c"]);
    }

    #[test]
    fn reads_containers() {
        let c = Container::from_json(&json!({
            "Id": "abc", "Names": ["/web"], "Image": "nginx", "State": "exited", "Status": "Exited (1) 2 minutes ago",
            "Labels": {"com.docker.compose.project": "shop"},
            "Ports": [{"PrivatePort": 80, "PublicPort": 8080, "IP": "::"}, {"PrivatePort": 80, "PublicPort": 8080, "IP": "0.0.0.0"},
                      {"PrivatePort": 443}]
        }));
        assert_eq!((c.name.as_str(), c.project.as_str(), c.ports.as_slice()), ("web", "shop", &[(8080, 80)][..]));
        assert!(c.failed() && !c.is_up());
    }

    #[test]
    fn works_out_the_load() {
        let v = json!({
            "cpu_stats": {"cpu_usage": {"total_usage": 300}, "system_cpu_usage": 2000, "online_cpus": 4},
            "precpu_stats": {"cpu_usage": {"total_usage": 100}, "system_cpu_usage": 1000},
            "memory_stats": {"usage": 1000, "stats": {"inactive_file": 400}}
        });
        assert_eq!(Load::from_json(&v), Some(Load { cpu: 80.0, memory: 600 }));
        // the first message has nothing to compare with, a stopped container has no memory
        let first =
            json!({"cpu_stats": {"cpu_usage": {"total_usage": 9}}, "precpu_stats": {}, "memory_stats": {"usage": 5}});
        assert_eq!(Load::from_json(&first), Some(Load { cpu: 0.0, memory: 5 }));
        assert_eq!(Load::from_json(&json!({"memory_stats": {}})), None);
    }
}
