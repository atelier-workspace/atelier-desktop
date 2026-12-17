//! A tiny HTTP server on `127.0.0.1` for the tests of the network client
//! and of the updater: it answers fixed paths with fixed bodies, records
//! the requests it got, and can cut an answer short like a dropped
//! connection.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

/// What the server answers for one path.
#[derive(Clone, Debug)]
pub struct TestResponse {
    status: u16,
    body: Vec<u8>,
    /// How many bytes of the body are sent before the connection is
    /// closed; the announced length stays the full body's.
    bytes_sent: usize,
    /// Where a redirection sends the client (`Location`), if it is one.
    location: Option<String>,
}

impl TestResponse {
    /// A `200 OK` with `body`.
    pub fn ok(body: Vec<u8>) -> Self {
        let bytes_sent = body.len();
        Self {
            status: 200,
            body,
            bytes_sent,
            location: None,
        }
    }

    /// A `302 Found` sending the client to `location`.
    pub fn redirect(location: &str) -> Self {
        Self {
            status: 302,
            body: Vec::new(),
            bytes_sent: 0,
            location: Some(location.to_string()),
        }
    }

    /// A `200 OK` announcing `body` whole, but closed after `bytes_sent`.
    pub fn cut_short(body: Vec<u8>, bytes_sent: usize) -> Self {
        Self {
            status: 200,
            body,
            bytes_sent,
            location: None,
        }
    }
}

/// A server running on its own thread until the test ends.
pub struct TestServer {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
}

impl TestServer {
    /// Starts a server answering `routes` (path, answer); every other path
    /// gets a `404`.
    pub fn start(routes: Vec<(&str, TestResponse)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free local port");
        let port = listener.local_addr().unwrap().port();
        let routes: Vec<(String, TestResponse)> = routes
            .into_iter()
            .map(|(path, response)| (path.to_string(), response))
            .collect();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        // The thread ends with the test process; it never blocks a test.
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                answer(stream, &routes, &recorded);
            }
        });
        Self { port, requests }
    }

    /// The full address of `path` on this server.
    pub fn address(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// The requests received so far, each as its head (request line and
    /// headers).
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    /// An address where no server listens.
    pub fn closed_address() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        format!("http://127.0.0.1:{port}/")
    }
}

fn answer(stream: TcpStream, routes: &[(String, TestResponse)], requests: &Mutex<Vec<String>>) {
    let mut reader = BufReader::new(&stream);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let end_of_head = line == "\r\n";
        head.push_str(&line);
        if end_of_head {
            break;
        }
    }
    let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
    requests.lock().unwrap().push(head);

    let not_found = TestResponse {
        status: 404,
        body: b"not found".to_vec(),
        bytes_sent: 9,
        location: None,
    };
    let response = routes
        .iter()
        .find(|(route, _)| *route == path)
        .map(|(_, response)| response)
        .unwrap_or(&not_found);
    let reason = if response.status == 200 {
        "OK"
    } else {
        "Error"
    };
    let location = response
        .location
        .as_ref()
        .map(|location| format!("Location: {location}\r\n"))
        .unwrap_or_default();
    let mut stream = stream;
    let _ = write!(
        stream,
        "HTTP/1.1 {} {reason}\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n",
        response.status,
        response.body.len()
    );
    let _ = stream.write_all(&response.body[..response.bytes_sent]);
    let _ = stream.flush();
}
