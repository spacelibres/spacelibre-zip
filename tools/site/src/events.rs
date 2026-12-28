//! One writer loop for all loopback SSE connections. The reverse proxy handles TLS.
use std::{
    io::{self, Write},
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};
use tiny_http::{Request, Response};

pub type Version = [u32; 3];
pub enum Message {
    Subscribe(Request),
    Published(Version),
}

type Writer = Box<dyn Write + Send>;
const HEARTBEAT: Duration = Duration::from_secs(40);
const LIMIT: usize = 1024;

fn send(out: &mut dyn Write, version: Option<Version>) -> io::Result<()> {
    if let Some([major, minor, patch]) = version {
        write!(out, "event: release\ndata: {major}.{minor}.{patch}\n\n")?;
    } else {
        out.write_all(b": keepalive\n\n")?;
    }
    out.flush()
}

fn subscribe(req: Request, current: Option<Version>) -> io::Result<Writer> {
    let mut out = req.into_writer();
    out.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store, no-transform\r\nConnection: close\r\n\r\n")?;
    send(&mut out, current)?;
    Ok(out)
}

pub fn start(mut current: Option<Version>) -> mpsc::SyncSender<Message> {
    let (tx, rx) = mpsc::sync_channel(64);
    std::thread::spawn(move || {
        let mut clients: Vec<Writer> = Vec::new();
        let mut next = Instant::now() + HEARTBEAT;
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                clients.retain_mut(|c| send(c, None).is_ok());
                next = Instant::now() + HEARTBEAT;
                continue;
            }
            match rx.recv_timeout(wait) {
                Ok(Message::Subscribe(req)) => {
                    if clients.len() >= LIMIT {
                        let _ = req.respond(Response::empty(503));
                    } else if let Ok(out) = subscribe(req, current) {
                        clients.push(out);
                    }
                }
                Ok(Message::Published(v)) if Some(v) > current => {
                    current = Some(v);
                    clients.retain_mut(|c| send(c, current).is_ok());
                    println!("notified {} release streams", clients.len());
                }
                Ok(Message::Published(_)) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    tx
}

#[test]
fn snapshot_then_live_publication_and_replay() {
    use std::io::{BufRead, BufReader};
    use std::net::TcpStream;
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let hub = start(Some([0, 1, 60]));
    let connect = || {
        let mut socket = TcpStream::connect(server.server_addr().to_ip().unwrap()).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        socket
            .write_all(
                b"GET /events/releases HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        hub.send(Message::Subscribe(server.recv().unwrap()))
            .unwrap();
        let mut lines = BufReader::new(socket).lines().map(Result::unwrap);
        assert_eq!(lines.next().unwrap(), "HTTP/1.1 200 OK");
        for line in lines.by_ref() {
            if line.is_empty() {
                break;
            }
        }
        move || {
            assert_eq!(lines.next().unwrap(), "event: release");
            let data = lines.next().unwrap();
            assert_eq!(lines.next().unwrap(), "");
            data
        }
    };
    let mut first = connect();
    assert_eq!(first(), "data: 0.1.60");
    hub.send(Message::Published([0, 1, 60])).unwrap();
    hub.send(Message::Published([0, 1, 59])).unwrap();
    hub.send(Message::Published([0, 1, 61])).unwrap();
    assert_eq!(first(), "data: 0.1.61");
    assert_eq!(connect()(), "data: 0.1.61");
}
