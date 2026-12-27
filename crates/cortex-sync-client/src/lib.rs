// `SyncTransport` over the server's `/api/v1/vaults/{vault_id}/sync` routes (docs/02 §4).
// Its own crate, so `vault-core` and the server never build an HTTP client.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Once;
use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use url::Host;
use vault_core::{
    BASE_HASH_HEADER, Base, CONTENT_SHA256_HEADER, ErrorCode, Manifest, MoveRequest, PushReply,
    Pushed, RemoteError, RemoteFile, RevHash, SEQ_HEADER, SyncTransport, VaultPath,
};

// Long enough for a 110 MB upload on a slow link.
const TIMEOUT: Duration = Duration::from_secs(600);
// For requests with no file body either way, so a stalled server fails the round sooner.
const SMALL_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

pub struct HttpTransport {
    client: Client,
    // `<server>/api/v1/vaults/<vault_id>/sync/`.
    base: Url,
    token: String,
    small_timeout: Duration,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: ErrorCode,
    message: Option<String>,
    current_hash: Option<String>,
}

impl HttpTransport {
    // Plain HTTP only to this machine or a private network; anything else needs HTTPS.
    pub fn new(server: &str, vault_id: &str, token: &str) -> Result<Self, RemoteError> {
        let server = Url::parse(server).map_err(unreachable)?;
        let tunnel = server.host().is_some_and(|host| is_private_tunnel(&host));
        if server.scheme() != "https" && !(server.scheme() == "http" && tunnel) {
            return Err(RemoteError::Unreachable(
                "the server address must use https".to_owned(),
            ));
        }
        let mut base = server;
        base.path_segments_mut()
            .map_err(|()| {
                RemoteError::Unreachable("the server address can't hold a path".to_owned())
            })?
            .pop_if_empty()
            .extend(["api", "v1", "vaults", vault_id, "sync", ""]);
        install_tls();
        let client = Client::builder()
            .timeout(TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(unreachable)?;
        Ok(Self {
            client,
            base,
            token: token.to_owned(),
            small_timeout: SMALL_TIMEOUT,
        })
    }

    fn url(&self, route: &str) -> Result<Url, RemoteError> {
        self.base.join(route).map_err(unreachable)
    }

    fn file_url(&self, path: &VaultPath) -> Result<Url, RemoteError> {
        let mut url = self.url("file")?;
        url.query_pairs_mut().append_pair("path", path.as_str());
        Ok(url)
    }

    // Sends with the device token; an error status becomes the server's code.
    fn send(&self, request: RequestBuilder) -> Result<Response, RemoteError> {
        let response = request
            .bearer_auth(&self.token)
            .send()
            .map_err(unreachable)?;
        if response.status().is_success() {
            return Ok(response);
        }
        Err(refusal(response))
    }

    // A push answer as the engine takes it, fetching a merged file's bytes.
    fn pushed(&self, path: &VaultPath, response: Response) -> Result<Pushed, RemoteError> {
        let reply: PushReply = response.json().map_err(unreachable)?;
        let hash = reply.hash.as_deref().map(parse_hash).transpose()?;
        match (reply.merged, hash) {
            (true, Some(hash)) => {
                let file = self.get_file(path)?;
                if file.hash != hash {
                    // Changed again since: the next round compares it afresh.
                    return Err(RemoteError::Refused {
                        code: ErrorCode::StaleRev,
                        message: "the server's version changed again".to_owned(),
                        current: Some(file.hash),
                    });
                }
                Ok(Pushed::Merged {
                    bytes: file.bytes,
                    hash,
                    seq: file.seq,
                })
            }
            (_, hash) => Ok(Pushed::Accepted {
                hash,
                seq: reply.seq,
            }),
        }
    }
}

impl SyncTransport for HttpTransport {
    fn manifest(
        &self,
        since: i64,
        epoch: Option<&str>,
        newest: &[Base],
    ) -> Result<Manifest, RemoteError> {
        let mut url = self.url("manifest")?;
        url.query_pairs_mut()
            .append_pair("since", &since.to_string())
            // Asks for renames only in case as moves; older servers ignore it.
            .append_pair("case_moves", "1");
        if let Some(epoch) = epoch {
            url.query_pairs_mut().append_pair("epoch", epoch);
        }
        // Older servers ignore this too, and never answer that one was lost.
        if !newest.is_empty() {
            let asked = newest.iter().map(|base| {
                let hash = base.hash.as_str();
                format!("{}-{hash}", base.seq)
            });
            let asked = asked.collect::<Vec<_>>().join(".");
            url.query_pairs_mut().append_pair("newest", &asked);
        }
        let request = self.client.get(url).timeout(self.small_timeout);
        self.send(request)?.json().map_err(unreachable)
    }

    fn get_file(&self, path: &VaultPath) -> Result<RemoteFile, RemoteError> {
        let response = self.send(self.client.get(self.file_url(path)?))?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
                .ok_or_else(|| RemoteError::Unreachable(format!("{name} is missing")))
        };
        let hash = parse_hash(&header(CONTENT_SHA256_HEADER)?)?;
        let seq = header(SEQ_HEADER)?.parse().map_err(unreachable)?;
        let bytes = response.bytes().map_err(unreachable)?.to_vec();
        Ok(RemoteFile { bytes, hash, seq })
    }

    fn put_file(
        &self,
        path: &VaultPath,
        bytes: &[u8],
        base: Option<&RevHash>,
    ) -> Result<Pushed, RemoteError> {
        let mut request = self
            .client
            .put(self.file_url(path)?)
            .header(CONTENT_SHA256_HEADER, RevHash::of(bytes).as_str())
            .body(bytes.to_vec());
        if let Some(base) = base {
            request = request.header(BASE_HASH_HEADER, base.as_str());
        }
        let response = self.send(request)?;
        self.pushed(path, response)
    }

    fn delete_file(&self, path: &VaultPath, base: &RevHash) -> Result<Pushed, RemoteError> {
        let request = self
            .client
            .delete(self.file_url(path)?)
            .timeout(self.small_timeout)
            .header(BASE_HASH_HEADER, base.as_str());
        let response = self.send(request)?;
        self.pushed(path, response)
    }

    fn move_file(&self, from: &VaultPath, to: &VaultPath) -> Result<Pushed, RemoteError> {
        let body = MoveRequest {
            from: from.as_str().to_owned(),
            to: to.as_str().to_owned(),
        };
        let request = self
            .client
            .post(self.url("move")?)
            .timeout(self.small_timeout)
            .json(&body);
        let response = self.send(request)?;
        self.pushed(to, response)
    }
}

// An error answer: the server's code where it sent one. 401 means the device token was
// refused, which stops the round rather than failing one path.
fn refusal(response: Response) -> RemoteError {
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED {
        return RemoteError::Revoked;
    }
    match response.json::<ErrorBody>() {
        Ok(body) => RemoteError::Refused {
            code: body.code,
            message: body.message.unwrap_or_default(),
            current: body.current_hash.as_deref().and_then(RevHash::parse),
        },
        Err(_) => RemoteError::Unreachable(format!("the server answered {status}")),
    }
}

fn parse_hash(text: &str) -> Result<RevHash, RemoteError> {
    RevHash::parse(text).ok_or_else(|| RemoteError::Unreachable(format!("{text} isn't a SHA-256")))
}

fn unreachable(error: impl std::fmt::Display) -> RemoteError {
    RemoteError::Unreachable(error.to_string())
}

// Whether plain http may reach `host` (docs/02 §1, Transport): loopback, a private LAN
// range, Tailscale's 100.64.0.0/10, or an IPv6 unique local address (WireGuard and
// Tailscale), all reachable only through the user's own tunnel or network.
pub fn is_private_tunnel(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(name) => name.eq_ignore_ascii_case("localhost"),
        Host::Ipv4(ip) => private_v4(*ip),
        Host::Ipv6(ip) => private_v6(*ip),
    }
}

fn private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_loopback() || ip.is_private() || (a == 100 && (64..128).contains(&b))
}

fn private_v6(ip: Ipv6Addr) -> bool {
    match ip.to_ipv4_mapped() {
        Some(v4) => private_v4(v4),
        None => ip.is_loopback() || ip.segments()[0] & 0xfe00 == 0xfc00,
    }
}

static CRYPTO: Once = Once::new();

// Installs ring as rustls's process-wide provider, which reqwest takes; call before
// building any client. ring is the only one built in, as aws-lc-rs needs a C toolchain on
// Windows; rustls marks it deprecated for lacking post-quantum key exchange, which a
// personal server can do without for now.
pub fn install_tls() {
    #[allow(deprecated)]
    CRYPTO.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::time::Instant;

    use super::*;

    impl HttpTransport {
        fn with_small_timeout(mut self, timeout: Duration) -> Self {
            self.small_timeout = timeout;
            self
        }
    }

    #[test]
    fn a_stalled_manifest_gives_up_at_the_short_timeout() {
        // Accepts the connection, then never answers.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let _server = std::thread::spawn(move || {
            let held: Vec<_> = listener.incoming().collect();
            drop(held);
        });
        let transport = HttpTransport::new(&format!("http://{address}"), "v", "t")
            .unwrap()
            .with_small_timeout(Duration::from_secs(1));
        let started = Instant::now();
        let result = transport.manifest(0, None, &[]);
        let waited = started.elapsed();
        assert!(
            matches!(result, Err(RemoteError::Unreachable(_))),
            "expected Unreachable",
        );
        assert!(waited >= Duration::from_secs(1), "gave up after {waited:?}");
        assert!(waited < Duration::from_secs(10), "waited {waited:?}");
    }

    #[test]
    fn plain_http_is_only_for_this_machine_or_a_private_network() {
        for allowed in [
            "http://127.0.0.1:8080",
            "http://localhost:8080/",
            "http://192.168.1.4",
            "http://100.101.102.103",
            "http://[::1]:9000",
            "https://notes.example.com",
        ] {
            assert!(HttpTransport::new(allowed, "v", "t").is_ok(), "{allowed}");
        }
        for refused in [
            "http://notes.example.com",
            "http://8.8.8.8",
            "ftp://127.0.0.1",
        ] {
            assert!(HttpTransport::new(refused, "v", "t").is_err(), "{refused}");
        }
    }

    #[test]
    fn routes_sit_under_the_vault() {
        let transport = HttpTransport::new("https://host/base/", "abc", "t").unwrap();
        let url = transport
            .file_url(&VaultPath::parse("a b.md").unwrap())
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://host/base/api/v1/vaults/abc/sync/file?path=a+b.md",
        );
    }
}
