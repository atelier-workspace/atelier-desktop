//! The app's only HTTP client (ADR 0038 in the docs repository).
//!
//! Everything Atelier fetches from the network goes through
//! [`NetworkClient`]: the update feed and the updates themselves, and the
//! images of web addresses ([`NetworkClient::fetch_image`], ADR 0079);
//! link previews later. One place holds the
//! timeouts, the proxy (read from `HTTPS_PROXY`/`ALL_PROXY`, like most
//! tools), the certificates and the user agent (`Atelier/0.2.0`).
//!
//! Views never call it: they ask the module that needs the network (the
//! updater), which calls it on a background thread. Every call blocks the
//! thread it runs on.

#[cfg(test)]
pub(crate) mod test_server;

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{IpAddr, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long connecting to a server may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a server may take to start answering once asked.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a whole body may take to arrive: generous, for a big update on
/// a slow connection.
const BODY_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How many redirections an image's address may go through.
const MAX_IMAGE_REDIRECTS: usize = 5;
/// How many bytes are read at once while downloading to a file.
const DOWNLOAD_CHUNK_SIZE: usize = 64 * 1024;

/// What went wrong while fetching something.
#[derive(Debug)]
pub enum NetworkError {
    /// The server couldn't be reached: no connection, an unknown name, a
    /// refused connection or a timeout.
    Unreachable(String),
    /// The server answered with an error status (404, 500…).
    Status(u16),
    /// The answer was bigger than allowed.
    TooBig {
        /// The most bytes that were allowed.
        limit: u64,
    },
    /// A download stopped short of, or went past, the size it should have.
    WrongSize {
        /// The size that was announced.
        expected: u64,
        /// The bytes that arrived.
        received: u64,
    },
    /// The address isn't one the client may fetch (not HTTPS, or invalid).
    BadAddress(String),
    /// The download was stopped on purpose.
    Cancelled,
    /// The downloaded file couldn't be written.
    File(io::Error),
    /// Anything else the HTTP library reported.
    Other(String),
}

impl fmt::Display for NetworkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) => {
                write!(formatter, "the server can't be reached ({reason})")
            }
            Self::Status(status) => write!(formatter, "the server answered with error {status}"),
            Self::TooBig { limit } => write!(formatter, "the answer is bigger than {limit} bytes"),
            Self::WrongSize { expected, received } => write!(
                formatter,
                "the download has {received} bytes instead of {expected}"
            ),
            Self::BadAddress(address) => write!(formatter, "the address {address} can't be used"),
            Self::Cancelled => write!(formatter, "the download was stopped"),
            Self::File(error) => write!(formatter, "the download can't be saved ({error})"),
            Self::Other(reason) => write!(formatter, "{reason}"),
        }
    }
}

impl std::error::Error for NetworkError {}

impl From<ureq::Error> for NetworkError {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::StatusCode(status) => Self::Status(status),
            ureq::Error::BodyExceedsLimit(limit) => Self::TooBig { limit },
            ureq::Error::BadUri(address) => Self::BadAddress(address),
            ureq::Error::RequireHttpsOnly(address) => Self::BadAddress(address),
            ureq::Error::Timeout(_) => Self::Unreachable("it took too long".into()),
            ureq::Error::HostNotFound => Self::Unreachable("unknown server name".into()),
            ureq::Error::ConnectionFailed => Self::Unreachable("connection failed".into()),
            ureq::Error::Io(error) => Self::Unreachable(error.to_string()),
            other => Self::Other(other.to_string()),
        }
    }
}

/// The app's HTTP client. Cheap to clone: clones share their connections.
#[derive(Clone, Debug)]
pub struct NetworkClient {
    agent: ureq::Agent,
    /// The same client, but one that doesn't follow redirections: images
    /// follow them by hand, checking each server (see
    /// [`NetworkClient::fetch_image`]).
    by_hand: ureq::Agent,
    /// Whether images may only come from servers of the public internet:
    /// true except in the tests, whose server is local.
    public_servers_only: bool,
}

impl NetworkClient {
    /// The client of the app: HTTPS only.
    pub fn new() -> Self {
        Self::with_https_only(true)
    }

    /// A client that also fetches plain `http://` addresses: only for the
    /// tests' local server and the `--update-feed` option of development
    /// builds.
    pub fn allowing_plain_http() -> Self {
        Self::with_https_only(false)
    }

    fn with_https_only(https_only: bool) -> Self {
        let builder = || {
            ureq::Agent::config_builder()
                .https_only(https_only)
                .user_agent(user_agent())
                .timeout_connect(Some(CONNECT_TIMEOUT))
                .timeout_recv_response(Some(RESPONSE_TIMEOUT))
                .timeout_recv_body(Some(BODY_TIMEOUT))
        };
        Self {
            agent: builder().build().into(),
            by_hand: builder()
                .max_redirects(0)
                .max_redirects_will_error(false)
                .build()
                .into(),
            public_servers_only: https_only,
        }
    }

    /// Fetches the image at `address` (ADR 0079), refusing an answer over
    /// `limit` bytes. Unlike [`NetworkClient::get_bytes`], it never lets a
    /// page make the app talk to this computer or a private network: the
    /// address is checked by the core's rule, the server's real network
    /// addresses must all be public, and the same is checked again at each
    /// redirection (at most [`MAX_IMAGE_REDIRECTS`]).
    ///
    /// One gap remains: a server name can answer with a public address to
    /// this check and a private one when the connection is made a moment
    /// later. Closing it needs a resolver of our own in the HTTP client.
    pub fn fetch_image(&self, address: &str, limit: u64) -> Result<Vec<u8>, NetworkError> {
        let mut current = address.to_string();
        for _ in 0..=MAX_IMAGE_REDIRECTS {
            if self.public_servers_only {
                check_public_server(&current)?;
            }
            let mut response = self.by_hand.get(&current).call()?;
            let status = response.status().as_u16();
            if (300..400).contains(&status) {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|location| location.to_str().ok())
                    .ok_or_else(|| NetworkError::Other("a redirection without a place".into()))?;
                current = resolve_location(&current, location);
                continue;
            }
            if !(200..300).contains(&status) {
                return Err(NetworkError::Status(status));
            }
            return Ok(response
                .body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()?);
        }
        Err(NetworkError::Other("too many redirections".into()))
    }

    /// Fetches `address` whole, refusing an answer over `limit` bytes (the
    /// update feed is a few kilobytes: a huge answer is never right).
    pub fn get_bytes(&self, address: &str, limit: u64) -> Result<Vec<u8>, NetworkError> {
        let mut response = self.agent.get(address).call()?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()?;
        Ok(bytes)
    }

    /// Downloads `address` into the file `destination` (created or
    /// replaced), checking that exactly `expected_size` bytes arrive.
    ///
    /// `progress` is called with the bytes received so far after each
    /// chunk. Setting `cancelled` stops the download at the next chunk.
    /// On any failure the file is removed, so a half-written download is
    /// never left behind.
    pub fn download_to_file(
        &self,
        address: &str,
        expected_size: u64,
        destination: &Path,
        mut progress: impl FnMut(u64),
        cancelled: &AtomicBool,
    ) -> Result<(), NetworkError> {
        let result = self.download_into(
            address,
            expected_size,
            destination,
            &mut progress,
            cancelled,
        );
        if result.is_err() {
            let _ = std::fs::remove_file(destination);
        }
        result
    }

    fn download_into(
        &self,
        address: &str,
        expected_size: u64,
        destination: &Path,
        progress: &mut dyn FnMut(u64),
        cancelled: &AtomicBool,
    ) -> Result<(), NetworkError> {
        let mut response = self.agent.get(address).call()?;
        if let Some(announced) = response.body().content_length()
            && announced != expected_size
        {
            return Err(NetworkError::WrongSize {
                expected: expected_size,
                received: announced,
            });
        }
        let mut reader = response.body_mut().as_reader();
        let mut file = File::create(destination).map_err(NetworkError::File)?;
        let mut chunk = vec![0; DOWNLOAD_CHUNK_SIZE];
        let mut received: u64 = 0;
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err(NetworkError::Cancelled);
            }
            let read = reader
                .read(&mut chunk)
                .map_err(|error| NetworkError::Unreachable(error.to_string()))?;
            if read == 0 {
                break;
            }
            received += read as u64;
            if received > expected_size {
                return Err(NetworkError::WrongSize {
                    expected: expected_size,
                    received,
                });
            }
            file.write_all(&chunk[..read]).map_err(NetworkError::File)?;
            progress(received);
        }
        if received != expected_size {
            return Err(NetworkError::WrongSize {
                expected: expected_size,
                received,
            });
        }
        // On disk before anyone checks it: a crash right after must not
        // leave a file that only looks complete.
        file.sync_all().map_err(NetworkError::File)?;
        Ok(())
    }
}

/// Refuses `address` unless the core accepts it and every network address
/// its server name leads to is public.
fn check_public_server(address: &str) -> Result<(), NetworkError> {
    atelier_core::check_image_address(address)
        .map_err(|error| NetworkError::BadAddress(error.to_string()))?;
    let authority = address
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or_default();
    let target = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:443")
    };
    let addresses = target
        .to_socket_addrs()
        .map_err(|error| NetworkError::Unreachable(error.to_string()))?;
    for server in addresses {
        if !is_public_ip(server.ip()) {
            return Err(NetworkError::BadAddress(
                "the server is on a private network".into(),
            ));
        }
    }
    Ok(())
}

/// Whether `ip` is an address of the public internet: not this computer,
/// not a private, link-local or shared network.
fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || (first == 100 && (64..128).contains(&second)))
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(mapped) => is_public_ip(IpAddr::V4(mapped)),
            None => {
                let first = ip.segments()[0];
                !(ip.is_loopback()
                    || ip.is_unspecified()
                    || first & 0xfe00 == 0xfc00
                    || first & 0xffc0 == 0xfe80)
            }
        },
    }
}

/// The address a redirection from `current` leads to: `location` may be
/// complete, start with `//` or `/`, or be relative to `current`.
fn resolve_location(current: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_string();
    }
    let (scheme, rest) = current.split_once("://").unwrap_or(("https", current));
    if let Some(without_scheme) = location.strip_prefix("//") {
        return format!("{scheme}://{without_scheme}");
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(authority_end);
    if location.starts_with('/') {
        return format!("{scheme}://{authority}{location}");
    }
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let directory = &path[..path.rfind('/').map_or(0, |slash| slash + 1)];
    let directory = if directory.is_empty() { "/" } else { directory };
    format!("{scheme}://{authority}{directory}{location}")
}

impl Default for NetworkClient {
    fn default() -> Self {
        Self::new()
    }
}

/// The user agent sent with every request: the app and its version,
/// nothing that identifies the user or the device.
pub fn user_agent() -> String {
    format!("Atelier/{}", crate::build_kind::APP_VERSION)
}

#[cfg(test)]
mod tests {
    use super::test_server::{TestResponse, TestServer};
    use super::*;

    #[test]
    fn the_user_agent_names_only_the_app_and_its_version() {
        assert_eq!(
            user_agent(),
            format!("Atelier/{}", crate::build_kind::APP_VERSION)
        );
    }

    #[test]
    fn get_bytes_returns_the_body() {
        let server = TestServer::start(vec![("/feed.json", TestResponse::ok(b"{}".to_vec()))]);
        let client = NetworkClient::allowing_plain_http();
        let bytes = client
            .get_bytes(&server.address("/feed.json"), 1024)
            .unwrap();
        assert_eq!(bytes, b"{}");
    }

    #[test]
    fn an_image_follows_redirections_and_comes_back_whole() {
        let server = TestServer::start(vec![
            ("/short", TestResponse::redirect("/photos/cat.png")),
            ("/photos/cat.png", TestResponse::ok(b"pixels".to_vec())),
        ]);
        let client = NetworkClient::allowing_plain_http();
        let bytes = client.fetch_image(&server.address("/short"), 1024).unwrap();
        assert_eq!(bytes, b"pixels");
    }

    #[test]
    fn an_image_that_redirects_forever_is_given_up() {
        let server = TestServer::start(vec![("/loop", TestResponse::redirect("/loop"))]);
        let client = NetworkClient::allowing_plain_http();
        let error = client
            .fetch_image(&server.address("/loop"), 1024)
            .unwrap_err();
        assert!(error.to_string().contains("redirections"), "{error}");
        assert_eq!(server.requests().len(), MAX_IMAGE_REDIRECTS + 1);
    }

    #[test]
    fn an_image_over_the_limit_or_missing_is_refused() {
        let server = TestServer::start(vec![("/big.png", TestResponse::ok(vec![0; 100]))]);
        let client = NetworkClient::allowing_plain_http();
        assert!(matches!(
            client.fetch_image(&server.address("/big.png"), 10),
            Err(NetworkError::TooBig { .. })
        ));
        assert!(matches!(
            client.fetch_image(&server.address("/none.png"), 10),
            Err(NetworkError::Status(404))
        ));
    }

    #[test]
    fn the_app_never_fetches_an_image_from_this_computer() {
        // Refused before any connection is made.
        let client = NetworkClient::new();
        for address in [
            "https://127.0.0.1/cat.png",
            "https://localhost:8080/cat.png",
            "https://192.168.1.1/cat.png",
            "http://example.com/cat.png",
        ] {
            assert!(
                matches!(
                    client.fetch_image(address, 10),
                    Err(NetworkError::BadAddress(_))
                ),
                "{address}"
            );
        }
    }

    #[test]
    fn only_public_network_addresses_are_public() {
        for private in [
            "127.0.0.1",
            "10.0.0.5",
            "172.20.1.1",
            "192.168.0.9",
            "169.254.1.1",
            "0.0.0.0",
            "100.64.0.1",
            "::1",
            "::",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:10.0.0.1",
        ] {
            assert!(!is_public_ip(private.parse().unwrap()), "{private}");
        }
        for public in [
            "8.8.8.8",
            "93.184.216.34",
            "2606:4700::1111",
            "::ffff:8.8.8.8",
        ] {
            assert!(is_public_ip(public.parse().unwrap()), "{public}");
        }
    }

    #[test]
    fn a_redirection_is_resolved_against_the_address_it_came_from() {
        let from = "https://example.com/a/b/cat.png?x=1";
        assert_eq!(
            resolve_location(from, "https://cdn.test/c.png"),
            "https://cdn.test/c.png"
        );
        assert_eq!(
            resolve_location(from, "//cdn.test/c.png"),
            "https://cdn.test/c.png"
        );
        assert_eq!(
            resolve_location(from, "/c.png"),
            "https://example.com/c.png"
        );
        assert_eq!(
            resolve_location(from, "dog.png"),
            "https://example.com/a/b/dog.png"
        );
        assert_eq!(
            resolve_location("https://example.com", "dog.png"),
            "https://example.com/dog.png"
        );
    }

    #[test]
    fn the_user_agent_is_sent() {
        let server = TestServer::start(vec![("/feed.json", TestResponse::ok(b"{}".to_vec()))]);
        NetworkClient::allowing_plain_http()
            .get_bytes(&server.address("/feed.json"), 1024)
            .unwrap();
        let request = server.requests().pop().unwrap();
        assert!(
            request
                .to_ascii_lowercase()
                .contains(&format!("user-agent: {}", user_agent()).to_ascii_lowercase()),
            "{request}"
        );
    }

    #[test]
    fn a_missing_file_is_a_status_error() {
        let server = TestServer::start(vec![]);
        let error = NetworkClient::allowing_plain_http()
            .get_bytes(&server.address("/nothing"), 1024)
            .unwrap_err();
        assert!(matches!(error, NetworkError::Status(404)), "{error:?}");
    }

    #[test]
    fn an_answer_over_the_limit_is_refused() {
        let server = TestServer::start(vec![("/big", TestResponse::ok(vec![b'a'; 2000]))]);
        let error = NetworkClient::allowing_plain_http()
            .get_bytes(&server.address("/big"), 1000)
            .unwrap_err();
        assert!(matches!(error, NetworkError::TooBig { .. }), "{error:?}");
    }

    #[test]
    fn the_app_client_refuses_plain_http() {
        let server = TestServer::start(vec![("/feed.json", TestResponse::ok(b"{}".to_vec()))]);
        let error = NetworkClient::new()
            .get_bytes(&server.address("/feed.json"), 1024)
            .unwrap_err();
        assert!(matches!(error, NetworkError::BadAddress(_)), "{error:?}");
    }

    #[test]
    fn a_closed_port_is_unreachable() {
        let address = TestServer::closed_address();
        let error = NetworkClient::allowing_plain_http()
            .get_bytes(&address, 1024)
            .unwrap_err();
        assert!(matches!(error, NetworkError::Unreachable(_)), "{error:?}");
    }

    #[test]
    fn a_download_is_written_whole_with_its_progress() {
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let server = TestServer::start(vec![("/update.zip", TestResponse::ok(body.clone()))]);
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("update.zip");
        let mut reported = Vec::new();
        NetworkClient::allowing_plain_http()
            .download_to_file(
                &server.address("/update.zip"),
                body.len() as u64,
                &destination,
                |received| reported.push(received),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), body);
        assert_eq!(reported.last().copied(), Some(body.len() as u64));
        assert!(reported.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_download_of_another_size_is_refused_and_removed() {
        let server = TestServer::start(vec![("/update.zip", TestResponse::ok(vec![1; 100]))]);
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("update.zip");
        let error = NetworkClient::allowing_plain_http()
            .download_to_file(
                &server.address("/update.zip"),
                99,
                &destination,
                |_| {},
                &AtomicBool::new(false),
            )
            .unwrap_err();
        assert!(matches!(error, NetworkError::WrongSize { .. }), "{error:?}");
        assert!(!destination.exists());
    }

    #[test]
    fn a_download_cut_short_is_refused_and_removed() {
        let server = TestServer::start(vec![(
            "/update.zip",
            TestResponse::cut_short(vec![1; 1000], 400),
        )]);
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("update.zip");
        let error = NetworkClient::allowing_plain_http()
            .download_to_file(
                &server.address("/update.zip"),
                1000,
                &destination,
                |_| {},
                &AtomicBool::new(false),
            )
            .unwrap_err();
        assert!(
            matches!(
                error,
                NetworkError::WrongSize { .. } | NetworkError::Unreachable(_)
            ),
            "{error:?}"
        );
        assert!(!destination.exists());
    }

    #[test]
    fn a_cancelled_download_stops_and_is_removed() {
        let server = TestServer::start(vec![("/update.zip", TestResponse::ok(vec![1; 1000]))]);
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("update.zip");
        let error = NetworkClient::allowing_plain_http()
            .download_to_file(
                &server.address("/update.zip"),
                1000,
                &destination,
                |_| {},
                &AtomicBool::new(true),
            )
            .unwrap_err();
        assert!(matches!(error, NetworkError::Cancelled), "{error:?}");
        assert!(!destination.exists());
    }
}
