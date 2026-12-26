//! Fetches files from the web and sends them there.
//!
//! Whoever types an address must not reach what only the server can reach. So the name is resolved
//! by `Checked`, which refuses a name with any address that is not public, and the connection goes
//! to one of the addresses it has looked at: nobody resolves the name a second time. A redirect is a
//! new request and passes the same check. Size and time have bounds, and [`Stop`] ends a transfer at
//! once.
//!
//! Which servers may be asked at all, and who may ask, the plugin decides. Only for the native build:
//! the sandbox of WASM has no network.
//!
//! ```no_run
//! use std::fs::File;
//! use std::sync::Arc;
//! use std::time::Duration;
//!
//! use soulkit_web::{Address, Bounds, Client};
//!
//! let client = Client::new("Warps", |why| eprintln!("{why}"));
//! let from = Address::parse("https://example.com/map.png").unwrap();
//! let bounds = Bounds {
//!     bytes: 10 << 20,
//!     time: Duration::from_secs(60),
//!     goes_elsewhere: false,
//!     certificates: None,
//!     stop: Arc::default(),
//! };
//! let mut file = File::create("map.png").unwrap();
//! client.fetch(&from, &bounds, &mut file, &mut |_| {}).unwrap();
//! ```

#![forbid(unsafe_code)]

mod address;
mod resolver;
mod stop;
#[cfg(test)]
mod tests;

use std::fs::File;
use std::io::{self, ErrorKind, Read as _, Seek as _, Write as _};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::crypto::{CryptoProvider, ring};
use rustls::{ClientConfig, RootCertStore};
use ureq::config::Config;
use ureq::http::{HeaderMap, Response, header};
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig, parse_pem};
use ureq::unversioned::resolver::{DefaultResolver, Resolver};
use ureq::unversioned::transport::{Connector as _, RustlsConnector, TcpConnector};
use ureq::{Agent, Body, Error, Timeout};

pub use address::{Address, BadAddress, is_public};
pub use stop::Stop;

use resolver::Checked;

/// How often a server may send us on to another of its files.
const REDIRECTS: u32 = 5;
/// The longest that finding the addresses of a name takes.
const RESOLVING: Duration = Duration::from_secs(10);
/// The longest that a connection takes until it is safe.
const CONNECTING: Duration = Duration::from_secs(15);
/// The most bytes of the header of an answer.
const MOST_HEADER: usize = 16 << 10;
/// The most bytes of the answer to a file we send.
const MOST_ANSWER: u64 = 2 << 10;
/// How much is read at once.
const PIECE: usize = 32 << 10;

/// How far a transfer may go.
#[derive(Clone, Debug)]
pub struct Bounds {
    /// The most bytes of the file.
    pub bytes: u64,
    /// The time for everything, redirects included.
    pub time: Duration,
    /// Whether another server may send the file: the one that was asked can send us on to any that is
    /// open to everybody. Without this a redirect stays on the server.
    pub goes_elsewhere: bool,
    /// A file with certificates to trust besides those of the system.
    pub certificates: Option<PathBuf>,
    /// Ends it from outside.
    pub stop: Arc<Stop>,
}

/// Why a transfer came to nothing. What only the operator may know goes to the log of the
/// [`Client`] instead.
#[derive(Debug)]
pub enum WebError {
    /// It was ended from outside.
    Stopped,
    /// There is no such server, none that may be asked, or no connection to it.
    Unreachable,
    /// The server does not prove who it is.
    Certificate,
    /// It names another place that is not to be asked, or one after the other.
    Redirect,
    /// It answers with this number instead of a file.
    Status(u16),
    /// The file has more bytes than allowed.
    TooLarge,
    /// It takes too long.
    TimedOut,
    /// The answer ends too early or is none.
    Cut,
    /// The file cannot be written or read here.
    Disk(io::Error),
}

/// The cryptography of ring, which builds for every system we have without tools of its own.
#[allow(
    deprecated,
    reason = "it lacks key exchange that withstands quantum computers, which files for everybody \
              do not need; what has it brings a large build in C along"
)]
fn provider() -> CryptoProvider {
    ring::default_provider()
}

/// The authorities the system trusts.
#[cfg(not(target_os = "macos"))]
fn of_the_system() -> Vec<Certificate<'static>> {
    let all = rustls_native_certs::load_native_certs().certs;
    let all = all.iter().map(|one| Certificate::from_der(one).to_owned());
    all.collect()
}

/// The same from the file macOS has for programs that do not ask its keychain, which takes
/// Apple's own SDK to build.
#[cfg(target_os = "macos")]
fn of_the_system() -> Vec<Certificate<'static>> {
    in_file(Path::new("/etc/ssl/cert.pem")).unwrap_or_default()
}

/// The certificates of a PEM file.
fn in_file(path: &Path) -> io::Result<Vec<Certificate<'static>>> {
    let text = std::fs::read(path)?;
    let items = parse_pem(&text).filter_map(Result::ok);
    let all = items.filter_map(|item| match item {
        PemItem::Certificate(one) => Some(one),
        _ => None,
    });
    Ok(all.collect())
}

/// How a connection that is no transfer of a file proves who is at its other end, such as a WebSocket:
/// with the authorities the system trusts, and those of a PEM file. Reads files.
///
/// It looks at no address, so what it is used for must not come from a player.
pub fn trusting(certificates: Option<&Path>) -> io::Result<ClientConfig> {
    let mut all = of_the_system();
    if let Some(file) = certificates {
        all.extend(in_file(file)?);
    }
    let mut roots = RootCertStore::empty();
    // One the system has and rustls cannot read is missing, as in every other program.
    roots.add_parsable_certificates(all.iter().map(|one| one.der().to_vec().into()));
    let config = ClientConfig::builder_with_provider(Arc::new(provider()));
    let config = config
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?;
    Ok(config.with_root_certificates(roots).with_no_client_auth())
}

/// Talks to servers in the web. It waits for them, so it needs a thread of its own. It holds nothing
/// between two transfers: no connection, no certificate.
#[derive(Debug)]
pub struct Client {
    agent: &'static str,
    log: fn(&str),
    resolver: Arc<dyn Resolver>,
    is_public: fn(IpAddr) -> bool,
}

/// One transfer, with all its redirects.
struct Transfer<'a> {
    agent: Agent,
    bounds: &'a Bounds,
    end: Instant,
}

impl Client {
    /// Calls itself `agent`, which each server learns. `log` gets what is for the operator alone:
    /// why a server cannot be reached.
    pub fn new(agent: &'static str, log: fn(&str)) -> Self {
        Self {
            agent,
            log,
            resolver: Arc::new(DefaultResolver::default()),
            is_public,
        }
    }

    /// Fetches a file. `each` gets to know how many bytes are there. If it fails, a part of the file
    /// may be written.
    pub fn fetch(
        &self,
        from: &Address,
        bounds: &Bounds,
        into: &mut File,
        each: &mut dyn FnMut(u64),
    ) -> Result<(), WebError> {
        let result = self
            .begin(from, bounds)
            .and_then(|transfer| transfer.fetch(from, into, each));
        self.told(from, bounds, result)
    }

    /// Sends a file from its beginning, with these headers besides the usual ones, and answers what
    /// the server says to it, a short text. Redirects are not followed.
    pub fn send(
        &self,
        to: &Address,
        bounds: &Bounds,
        headers: &[(&str, &str)],
        file: File,
    ) -> Result<String, WebError> {
        let result = self
            .begin(to, bounds)
            .and_then(|transfer| transfer.send(to, headers, file));
        self.told(to, bounds, result)
    }
}

/// Why a transfer failed, with what only the operator may know.
struct Fault {
    told: WebError,
    /// For the log.
    why: Option<String>,
}

impl From<WebError> for Fault {
    fn from(told: WebError) -> Self {
        Self { told, why: None }
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let told = kind(&error);
        let is_told = matches!(told, WebError::TimedOut);
        Self {
            told,
            why: (!is_told).then(|| error.to_string()),
        }
    }
}

/// What whoever asks may know of an error.
fn kind(error: &Error) -> WebError {
    match error {
        // These two have times of their own, shorter than the one of the bounds.
        Error::Timeout(Timeout::Resolve | Timeout::Connect) => WebError::Unreachable,
        Error::Timeout(_) => WebError::TimedOut,
        Error::Rustls(error) => tls(error),
        Error::Io(error) => match error.get_ref().and_then(|error| error.downcast_ref()) {
            Some(error) => tls(error),
            None => match error.kind() {
                ErrorKind::UnexpectedEof
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::InvalidData => WebError::Cut,
                _ => WebError::Unreachable,
            },
        },
        Error::Http(_)
        | Error::Protocol(_)
        | Error::LargeResponseHeader(..)
        | Error::BodyStalled => WebError::Cut,
        _ => WebError::Unreachable,
    }
}

fn tls(error: &rustls::Error) -> WebError {
    match error {
        rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented => {
            WebError::Certificate
        }
        _ => WebError::Unreachable,
    }
}

impl Client {
    /// Gets everything ready for the first request, without one.
    fn begin<'a>(&self, server: &Address, bounds: &'a Bounds) -> Result<Transfer<'a>, Fault> {
        let end = Instant::now() + bounds.time;
        let trusted = self.trusted(server, bounds.certificates.as_deref());
        if trusted.is_empty() {
            return Err(Fault {
                told: WebError::Unreachable,
                why: Some("the system has no certificates to check it with".to_owned()),
            });
        }
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::from(trusted))
            .unversioned_rustls_crypto_provider(Arc::new(provider()))
            .build();
        let config = Config::builder()
            .https_only(true)
            // A proxy would resolve the name again, out of our sight.
            .proxy(None)
            // We follow them ourselves.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .max_response_header_size(MOST_HEADER)
            .max_idle_connections(0)
            .timeout_resolve(Some(RESOLVING))
            .timeout_connect(Some(CONNECTING))
            .user_agent(self.agent)
            // What is unpacked on the way would escape the bound for the size.
            .accept_encoding("identity")
            .tls_config(tls)
            .build();
        let connector = ().chain(TcpConnector::default()).chain(RustlsConnector::default());
        let resolver = Checked {
            inner: Arc::clone(&self.resolver),
            is_public: self.is_public,
        };
        let agent = Agent::with_parts(config, connector, resolver);
        let ended = agent.clone();
        bounds.stop.wake_with(move || ended.shutdown());
        Ok(Transfer { agent, bounds, end })
    }

    /// The certificates of the authorities that the system and the operator trust.
    fn trusted(&self, server: &Address, more: Option<&Path>) -> Vec<Certificate<'static>> {
        let mut all = of_the_system();
        if let Some(path) = more {
            match in_file(path) {
                Ok(own) => all.extend(own),
                Err(e) => self.log(server, &format!("{} cannot be read: {e}", path.display())),
            }
        }
        all
    }

    /// Never names the path, which may hold a secret.
    fn log(&self, server: &Address, why: &str) {
        (self.log)(&format!("{} on the web: {why}", server.host()));
    }

    /// Keeps to itself what whoever asks is not to know.
    fn told<T>(
        &self,
        server: &Address,
        bounds: &Bounds,
        result: Result<T, Fault>,
    ) -> Result<T, WebError> {
        // An end from outside can look like any other, even like the end of the file.
        if bounds.stop.is_stopped() {
            return Err(WebError::Stopped);
        }
        result.map_err(|fault| {
            if let Some(why) = fault.why {
                // Certificates and answers have texts of others in them.
                self.log(server, &harmless(&why));
            }
            fault.told
        })
    }
}

impl Transfer<'_> {
    /// The time that is left, for one request.
    fn left(&self) -> Result<Duration, WebError> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(WebError::TimedOut);
        }
        Ok(left)
    }

    fn fetch(
        &self,
        from: &Address,
        into: &mut File,
        each: &mut dyn FnMut(u64),
    ) -> Result<(), Fault> {
        let mut from = from.clone();
        for _ in 0..=REDIRECTS {
            let request = self.agent.get(from.to_string());
            let request = request.config().timeout_global(Some(self.left()?)).build();
            let answer = request.call()?;
            if answer.status().is_redirection() {
                let to = answer.headers().get(header::LOCATION);
                let to = to.and_then(|to| from.redirected(to.to_str().ok()?));
                let to = to.filter(|to| self.bounds.goes_elsewhere || to.shares_server(&from));
                from = to.ok_or(WebError::Redirect)?;
                continue;
            }
            return self.save(answer, into, each);
        }
        Err(WebError::Redirect.into())
    }

    fn save(
        &self,
        answer: Response<Body>,
        into: &mut File,
        each: &mut dyn FnMut(u64),
    ) -> Result<(), Fault> {
        if answer.status() != 200 {
            return Err(WebError::Status(answer.status().as_u16()).into());
        }
        check_packing(answer.headers())?;
        let most = self.bounds.bytes;
        let named = answer.body().content_length();
        if named.is_some_and(|bytes| bytes > most) {
            return Err(WebError::TooLarge.into());
        }
        let mut from = answer.into_body().into_reader();
        let mut piece = vec![0; PIECE];
        let mut bytes = 0;
        loop {
            let read = match from.read(&mut piece) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(Error::from(error).into()),
            };
            bytes += read as u64;
            if bytes > most {
                return Err(WebError::TooLarge.into());
            }
            into.write_all(&piece[..read]).map_err(WebError::Disk)?;
            each(bytes);
            self.left()?;
        }
        if named.is_some_and(|named| named != bytes) {
            return Err(WebError::Cut.into());
        }
        Ok(())
    }

    fn send(
        &self,
        to: &Address,
        headers: &[(&str, &str)],
        mut file: File,
    ) -> Result<String, Fault> {
        file.rewind().map_err(WebError::Disk)?;
        let mut request = self
            .agent
            .post(to.to_string())
            .header(header::CONTENT_TYPE, "application/octet-stream");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.config().timeout_global(Some(self.left()?)).build();
        let answer = request.send(file)?;
        if !matches!(answer.status().as_u16(), 200 | 201) {
            return Err(WebError::Status(answer.status().as_u16()).into());
        }
        check_packing(answer.headers())?;
        let mut text = String::new();
        let body = answer.into_body().into_reader();
        let read = body.take(MOST_ANSWER + 1).read_to_string(&mut text);
        read.map_err(Error::from)?;
        if text.len() as u64 > MOST_ANSWER {
            return Err(WebError::Cut.into());
        }
        Ok(text)
    }
}

/// Nothing is unpacked here, so nothing packed is taken: we have asked for none.
fn check_packing(headers: &HeaderMap) -> Result<(), WebError> {
    let packing = headers.get(header::CONTENT_ENCODING);
    match packing {
        Some(packing) if !packing.as_bytes().eq_ignore_ascii_case(b"identity") => {
            Err(WebError::Cut)
        }
        _ => Ok(()),
    }
}

/// The text of others without what could look like a line of our own.
fn harmless(text: &str) -> String {
    let shown = |c: char| {
        if c == ' ' || c.is_ascii_graphic() {
            c
        } else {
            '?'
        }
    };
    text.chars().map(shown).collect()
}
