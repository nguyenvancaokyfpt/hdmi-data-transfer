//! Local HTTP port for Claude Code (`ANTHROPIC_BASE_URL`).
use super::{HISTORY, Link, Phase, Request, Step};
use hdmi_data_link::mux::Msg;
use std::io::{BufRead, BufReader, Error, Read, Result, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, atomic::Ordering::Relaxed, mpsc::channel};
use std::time::{Duration, Instant};

const PORT: u16 = 8787;
const MAX_BODY: usize = 48 << 20;
/// Hop-by-hop headers, not forwarded.
const SKIP: [&str; 8] = ["host", "connection", "content-length", "transfer-encoding", "accept-encoding", "expect", "keep-alive", "proxy-connection"];

pub fn bind() -> std::result::Result<(TcpListener, u16), String> {
    (PORT..PORT + 10).find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok().map(|l| (l, p))).ok_or("Could not open any port from 8787 to 8796 on this PC".into())
}

pub fn run(http: TcpListener, link: Arc<Link>) {
    let _ = http.set_nonblocking(true);
    while !link.stop.load(Relaxed) {
        match http.accept() {
            Ok((c, _)) => {
                let _ = c.set_nonblocking(false);
                let l = link.clone();
                std::thread::spawn(move || { let _ = serve(c, &l); });
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn refuse(w: &mut TcpStream, status: &str, why: &str) -> Result<()> {
    let kind = if status.starts_with("529") { "overloaded_error" } else { "api_error" };
    let j = serde_json::json!({"type": "error", "error": {"type": kind, "message": format!("HDMI Data: {why}")}}).to_string();
    write!(w, "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{j}", j.len())
}

struct Incoming { method: String, path: String, head: String, body: Vec<u8>, browser: bool }

fn read_request(r: &mut BufReader<TcpStream>, w: &mut TcpStream) -> Result<Option<Incoming>> {
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 { return Ok(None); }
    let mut it = line.split_whitespace();
    let (method, path) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("/").to_string());
    let (mut head, mut len, mut chunked, mut browser) = (format!("{method} {path}\n"), 0usize, false, false);
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() { break; }
        let Some((n, v)) = h.trim().split_once(':') else { continue };
        let (n, v) = (n.trim().to_ascii_lowercase(), v.trim());
        match n.as_str() {
            "content-length" => len = v.parse().map_err(Error::other)?,
            "transfer-encoding" => chunked = v.eq_ignore_ascii_case("chunked"),
            "expect" => w.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?,
            "origin" => browser = true,
            _ => {}
        }
        if !SKIP.contains(&n.as_str()) { head += &format!("{n}: {v}\n"); }
    }
    let mut body = vec![];
    if chunked {
        loop {
            let mut l = String::new();
            r.read_line(&mut l)?;
            let n = usize::from_str_radix(l.trim().split(';').next().unwrap_or(""), 16).map_err(Error::other)?;
            let at = body.len();
            if at + n > MAX_BODY { return Err(Error::other("request too large")); }
            body.resize(at + n, 0);
            r.read_exact(&mut body[at..])?;
            r.read_line(&mut l)?;
            if n == 0 { break; }
        }
    } else {
        if len > MAX_BODY { return Err(Error::other("request too large")); }
        body.resize(len, 0);
        r.read_exact(&mut body)?;
    }
    Ok(Some(Incoming { method, path, head, body, browser }))
}

/// Short name for the list: the model if there is one, otherwise the path.
fn describe(q: &Incoming) -> String {
    let path = q.path.split('?').next().unwrap_or("");
    let model = serde_json::from_slice::<serde_json::Value>(&q.body).ok().and_then(|v| v.get("model")?.as_str().map(str::to_string));
    match model {
        Some(m) if path == "/v1/messages" => m,
        Some(m) => format!("{m} ({})", path.trim_start_matches("/v1/messages/")),
        None => format!("{} {path}", q.method),
    }
}

fn serve(c: TcpStream, link: &Link) -> Result<()> {
    c.set_nodelay(true)?;
    let (mut r, mut w) = (BufReader::new(c.try_clone()?), c);
    while let Some(q) = read_request(&mut r, &mut w)? {
        // A web page in a browser has no reason to call this
        if q.browser { return refuse(&mut w, "403 Forbidden", "browser requests are not accepted"); }
        let t = Instant::now();
        loop {
            let phase = link.monitor().phase.clone();
            match phase {
                Phase::Connected(net) if !net.is_empty() => break,
                Phase::Pairing(_) => return refuse(&mut w, "503 Service Unavailable", "not paired with the phone yet"),
                _ if link.stop.load(Relaxed) || t.elapsed() > Duration::from_secs(20) =>
                    return refuse(&mut w, "529 Overloaded", if phase == Phase::Connecting { "not connected to the phone yet" } else { "the phone does not allow it or has no network" }),
                _ => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        let id = link.next_id.fetch_add(1, Relaxed) + 1;
        let (tx, rx) = channel();
        link.waiting.lock().unwrap().insert(id, tx);
        {
            let mut m = link.monitor();
            m.requests.push_front(Request { id, what: describe(&q), size: q.body.len() as u64, step: Step::Sending, at: Instant::now(), first: None, took: None, reply: 0 });
            m.requests.truncate(HISTORY);
        }
        link.queue.lock().unwrap().push_back((id, [(q.head.len() as u32).to_le_bytes().to_vec(), q.head.into_bytes(), q.body].concat()));
        let end = relay(&mut w, link, id, &rx, q.method == "HEAD");
        link.update(id, |r| {
            r.took = Some(r.at.elapsed().as_secs_f32());
            r.step = match &end { Ok(None) => Step::Done, Ok(Some(e)) => Step::Failed(e.clone()), Err(_) => Step::Cancelled };
        });
        if !matches!(end, Ok(None)) {
            link.cancel(id); // Claude Code hung up: do not spend bandwidth on this reply
            return Ok(());
        }
    }
    Ok(())
}

/// Forwards the reply to Claude Code. Ok(Some) = error on the phone side, Err = Claude Code hung up.
fn relay(w: &mut TcpStream, link: &Link, id: u32, rx: &std::sync::mpsc::Receiver<Msg>, head_only: bool) -> Result<Option<String>> {
    let (start, mut started, mut refused) = (Instant::now(), false, None);
    loop {
        let m = match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(m) => m,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Msg::Fail("Lost the connection to the phone".into()),
            Err(_) if start.elapsed() > Duration::from_secs(900) => Msg::Fail("The phone did not answer".into()),
            Err(_) => {
                // Notice when Claude Code closes the connection while still waiting
                w.set_nonblocking(true)?;
                let gone = matches!(w.peek(&mut [0]), Ok(0));
                w.set_nonblocking(false)?;
                if gone { return Err(Error::other("closed")); }
                continue;
            }
        };
        match m {
            Msg::Head(status, h) => {
                link.monitor().limits.update(&h);
                link.update(id, |r| (r.step, r.first) = (Step::Receiving, Some(r.at.elapsed().as_secs_f32())));
                write!(w, "HTTP/1.1 {status} OK\r\n{}transfer-encoding: chunked\r\n\r\n", h.lines().map(|l| format!("{l}\r\n")).collect::<String>())?;
                started = true;
                if status >= 400 { refused = Some(format!("The server returned an error: {status}")); }
            }
            Msg::Body(b) if !b.is_empty() && !head_only => {
                link.update(id, |r| r.reply += b.len() as u64);
                write!(w, "{:x}\r\n", b.len())?;
                w.write_all(&b)?;
                w.write_all(b"\r\n")?;
            }
            Msg::End => {
                if !head_only { w.write_all(b"0\r\n\r\n")?; }
                return Ok(refused);
            }
            Msg::Fail(e) => {
                if !started { refuse(w, "529 Overloaded", &e)?; } // Claude Code retries by itself
                return Ok(Some(e));
            }
            _ => {}
        }
    }
}
