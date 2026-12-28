//! An encrypted connection to a server, the same for PostgreSQL and for
//! MySQL and MariaDB: rustls on ring, the connection's `ssl` read into the
//! modes of the two clients (libpq's `sslmode`, MySQL's `--ssl-mode`), the
//! authority's file or else the system's own roots, a client certificate
//! and its key, and errors in words a user can act on.
//!
//! PostgreSQL's encryption is WEEP's own: the session sends the
//! `SSLRequest`, shakes hands over its own socket ([`Tls::connect`]) and
//! hands the encrypted stream to `tokio-postgres`. MySQL's is the crate's,
//! fed from here (`mysql.rs`); [`probe`] checks a MySQL server's certificate
//! first where a mode verifies it.
//!
//! - `disable`: never encrypted; `allow`: in the clear first, encrypted
//!   where the server refuses that; `prefer` (the default where a connection
//!   has no `ssl`): encrypted where the server takes it, in the clear where it
//!   does not or the handshake fails; `require`: encrypted or nothing.
//!   None of these checks the certificate, but `require` with a CA file is
//!   `verify-ca`, as both clients have it.
//! - `verify-ca`: the certificate is signed by the CA file's authority (the
//!   system's roots where none is named); `verify-full`: and names the host
//!   the connection names (also through a tunnel, whose own end is dialled).
//! - A Unix socket is never encrypted, as neither client encrypts one.

use crate::connections::{ServerTarget, SslMode};
use crate::value::Error;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::crypto::{ring, CryptoProvider};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{
    AlertDescription, CertificateError, ClientConfig, DigitallySignedStruct, RootCertStore,
    SignatureScheme,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One way of connecting, tried in the mode's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Try {
    Plain,
    Encrypted,
}

/// A connection's encryption, resolved.
#[derive(Clone, Debug)]
pub(crate) struct Tls {
    pub mode: SslMode,
    pub ca: Option<PathBuf>,
    pub cert: Option<PathBuf>,
    pub key: Option<PathBuf>,
    /// The name the certificate is checked against and sent to the server:
    /// the host the connection names.
    pub name: String,
}

/// The crypto provider: ring, as `Cargo.toml` says.
// Deprecated since rustls 0.23.48 ("no support for post-quantum algorithms");
// the other provider rustls has is aws-lc-rs', which ureq 3.6 links already.
// Changing it changes what a database connection offers its server, so ring
// stays until that is decided.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

/// Makes ring the process's default provider, which the MySQL crate's
/// `ClientConfig::builder()` takes. ureq brings a second provider
/// (aws-lc-rs), and with two and no default that call would panic.
#[allow(deprecated)] // as `provider` above
pub(crate) fn install_default_provider() {
    let _ = ring::default_provider().install_default();
}

impl Tls {
    /// What a server target asks for. A folder or a socket's path as the
    /// host is a Unix socket, never encrypted.
    pub fn of(server: &ServerTarget) -> Tls {
        let ssl = server.ssl.clone().unwrap_or_default();
        // Both clients check the authority in `require` once a CA is named;
        // a socket is never encrypted.
        let mode = server.effective_ssl_mode();
        let ca = ssl.ca.map(PathBuf::from);
        Tls {
            mode,
            ca,
            cert: ssl.cert.map(PathBuf::from),
            key: ssl.key.map(PathBuf::from),
            name: server.host.trim_matches(['[', ']']).to_string(),
        }
    }

    /// The ways to try, in order.
    pub fn tries(&self) -> &'static [Try] {
        match self.mode {
            SslMode::Disable => &[Try::Plain],
            SslMode::Allow => &[Try::Plain, Try::Encrypted],
            SslMode::Prefer => &[Try::Encrypted, Try::Plain],
            SslMode::Require | SslMode::VerifyCa | SslMode::VerifyFull => &[Try::Encrypted],
        }
    }

    /// Whether the connection may not go on in the clear.
    pub fn required(&self) -> bool {
        !matches!(
            self.mode,
            SslMode::Disable | SslMode::Allow | SslMode::Prefer
        )
    }

    pub fn server_name(&self) -> Result<ServerName<'static>, Error> {
        ServerName::try_from(self.name.clone())
            .map_err(|_| Error::new(format!("`{}` is no host name TLS can check", self.name)))
    }

    /// The roots a verifying mode checks against: the CA file's, else the
    /// system's.
    pub fn roots(&self) -> Result<RootCertStore, Error> {
        let mut roots = RootCertStore::empty();
        match &self.ca {
            Some(path) => {
                for cert in read_certs(path, "CA file")? {
                    roots.add(cert).map_err(|e| {
                        Error::new(format!(
                            "the CA file `{}` holds a certificate rustls cannot use: {e}",
                            path.display()
                        ))
                    })?;
                }
            }
            None => {
                roots.add_parsable_certificates(system_roots()?);
            }
        }
        Ok(roots)
    }

    /// The client's certificate chain and key, where the connection names
    /// them.
    pub fn identity(
        &self,
    ) -> Result<Option<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)>, Error> {
        match (&self.cert, &self.key) {
            (None, None) => Ok(None),
            (Some(_), None) => Err(Error::new(
                "a client certificate needs its key: name the key file (`ssl.key`)",
            )),
            (None, Some(_)) => Err(Error::new(
                "a client key needs its certificate: name the certificate file (`ssl.cert`)",
            )),
            (Some(cert), Some(key)) => Ok(Some((
                read_certs(cert, "client certificate")?,
                read_key(key)?,
            ))),
        }
    }

    /// The handshake's configuration for this mode.
    pub fn config(&self) -> Result<Arc<ClientConfig>, Error> {
        let provider = provider();
        let verifier: Arc<dyn ServerCertVerifier> = Arc::new(Verifier {
            mode: self.mode,
            webpki: if self.mode.verifies() {
                Some(
                    WebPkiServerVerifier::builder_with_provider(
                        Arc::new(self.roots()?),
                        provider.clone(),
                    )
                    .build()
                    .map_err(|e| Error::new(format!("TLS: {e}")))?,
                )
            } else {
                None
            },
            provider: provider.clone(),
        });
        let builder = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| Error::new(format!("TLS: {e}")))?
            .dangerous()
            .with_custom_certificate_verifier(verifier);
        let config = match self.identity()? {
            Some((chain, key)) => builder
                .with_client_auth_cert(chain, key)
                .map_err(|e| Error::new(format!("the client certificate and key: {e}")))?,
            None => builder.with_no_client_auth(),
        };
        Ok(Arc::new(config))
    }

    /// Shakes hands over `stream`, as the server's certificate is checked
    /// by the mode.
    pub async fn connect<S>(
        &self,
        config: Arc<ClientConfig>,
        stream: S,
    ) -> Result<tokio_rustls::client::TlsStream<S>, Error>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let name = self.server_name()?;
        tokio_rustls::TlsConnector::from(config)
            .connect(name, stream)
            .await
            .map_err(|e| Error::new(self.explain(&e).unwrap_or_else(|| format!("TLS: {e}"))))
    }

    /// What went wrong in words a user can act on, where a TLS error is in
    /// `error`'s chain of causes.
    pub fn explain(&self, error: &(dyn std::error::Error + 'static)) -> Option<String> {
        rustls_error(error).map(|e| self.words(e))
    }

    fn words(&self, error: &rustls::Error) -> String {
        let authority = match &self.ca {
            Some(ca) => format!("the authority of the CA file `{}`", ca.display()),
            None => "an authority the system trusts".to_string(),
        };
        let name = &self.name;
        match error {
            rustls::Error::InvalidCertificate(
                CertificateError::UnknownIssuer | CertificateError::BadSignature,
            ) => format!(
                "the server's certificate is not signed by {authority}: name the CA that \
                 signed it (`ssl.ca`), or choose `require` to encrypt without checking it"
            ),
            rustls::Error::InvalidCertificate(CertificateError::NotValidForNameContext {
                presented,
                ..
            }) => format!(
                "the server's certificate is not for `{name}`{}: connect by a name it holds, \
                 or choose `verify-ca` to check its authority alone",
                match names(presented).as_slice() {
                    [] => String::new(),
                    names => format!(" (it names {})", names.join(", ")),
                }
            ),
            rustls::Error::InvalidCertificate(CertificateError::NotValidForName) => format!(
                "the server's certificate is not for `{name}`: connect by a name it holds, or \
                 choose `verify-ca` to check its authority alone"
            ),
            rustls::Error::InvalidCertificate(
                CertificateError::Expired | CertificateError::ExpiredContext { .. },
            ) => "the server's certificate has expired: it is to be renewed on the server"
                .to_string(),
            rustls::Error::InvalidCertificate(
                CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. },
            ) => {
                "the server's certificate is not valid yet: check this machine's clock".to_string()
            }
            rustls::Error::AlertReceived(
                AlertDescription::CertificateRequired | AlertDescription::HandshakeFailure,
            ) if self.cert.is_none() => "the server asks for a client certificate: name it \
                 and its key (`ssl.cert`, `ssl.key`)"
                .to_string(),
            rustls::Error::AlertReceived(
                AlertDescription::UnknownCA
                | AlertDescription::BadCertificate
                | AlertDescription::CertificateUnknown
                | AlertDescription::DecryptError
                | AlertDescription::AccessDenied,
            ) if self.cert.is_some() => format!(
                "the server refused the client certificate `{}`: it is not signed by an \
                 authority the server trusts, or not for this user",
                self.cert.as_deref().unwrap_or(Path::new("")).display()
            ),
            other => format!("TLS: {other}"),
        }
    }
}

/// The system's own root certificates: its certificate files on Linux
/// (`SSL_CERT_FILE` and `SSL_CERT_DIR` where set), the Keychain's on macOS,
/// the system store's on Windows.
pub(crate) fn system_roots() -> Result<Vec<CertificateDer<'static>>, Error> {
    let found = rustls_native_certs::load_native_certs();
    if found.certs.is_empty() {
        return Err(Error::new(
            "the system has no root certificates WEEP could read: name the server's CA file \
             (`ssl.ca`), or choose `require` to encrypt without checking",
        ));
    }
    Ok(found.certs)
}

/// The names webpki says a certificate holds (`DnsName("db.example")`,
/// `IpAddress(10.0.0.5)`), as plain names.
pub(crate) fn names(presented: &[String]) -> Vec<String> {
    presented
        .iter()
        .filter_map(|text| {
            let inner = text
                .strip_prefix("DnsName(")
                .or_else(|| text.strip_prefix("IpAddress("))?
                .strip_suffix(')')?;
            Some(inner.trim_matches('"').to_string())
        })
        .collect()
}

/// The rustls error in an error's chain of causes (an I/O error carries it
/// as its inner error).
fn rustls_error<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a rustls::Error> {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(found) = error.downcast_ref::<rustls::Error>() {
            return Some(found);
        }
        if let Some(io) = error.downcast_ref::<std::io::Error>() {
            if let Some(found) = io.get_ref().and_then(|inner| inner.downcast_ref()) {
                return Some(found);
            }
        }
        next = error.source();
    }
    None
}

/// A file's certificates, PEM or else one in DER.
fn read_certs(path: &Path, what: &str) -> Result<Vec<CertificateDer<'static>>, Error> {
    let bytes = std::fs::read(path)
        .map_err(|e| Error::new(format!("the {what} `{}`: {e}", path.display())))?;
    let certs: Vec<_> = CertificateDer::pem_slice_iter(&bytes)
        .collect::<Result<_, _>>()
        .map_err(|e| {
            Error::new(format!(
                "the {what} `{}` is no certificate: {e}",
                path.display()
            ))
        })?;
    if !certs.is_empty() {
        return Ok(certs);
    }
    if bytes.first() == Some(&0x30) {
        return Ok(vec![CertificateDer::from(bytes)]);
    }
    Err(Error::new(format!(
        "the {what} `{}` holds no certificate",
        path.display()
    )))
}

/// The client's key file, PEM (PKCS#8, PKCS#1 or SEC1) or else DER. An
/// encrypted one is refused: its passphrase would be a secret to keep.
fn read_key(path: &Path) -> Result<PrivateKeyDer<'static>, Error> {
    let bytes = std::fs::read(path)
        .map_err(|e| Error::new(format!("the client key `{}`: {e}", path.display())))?;
    let text = String::from_utf8_lossy(&bytes);
    if text.contains("ENCRYPTED") {
        return Err(Error::new(format!(
            "the client key `{0}` is encrypted, which WEEP does not read: decrypt it \
             (`openssl pkey -in {0} -out <file>`) into a file only you can read, and name that",
            path.display()
        )));
    }
    if let Ok(key) = PrivateKeyDer::from_pem_slice(&bytes) {
        return Ok(key);
    }
    PrivateKeyDer::try_from(bytes).map_err(|_| {
        Error::new(format!(
            "the client key `{}` holds no private key",
            path.display()
        ))
    })
}

/// The server's certificate checked as the mode says. The handshake's own
/// signatures are always checked.
#[derive(Debug)]
struct Verifier {
    mode: SslMode,
    webpki: Option<Arc<WebPkiServerVerifier>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let Some(webpki) = &self.webpki else {
            return Ok(ServerCertVerified::assertion());
        };
        match webpki.verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
        {
            Err(rustls::Error::InvalidCertificate(
                CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
            )) if self.mode == SslMode::VerifyCa => Ok(ServerCertVerified::assertion()),
            other => other,
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// The protocol's version as a user reads it (`TLS 1.3`).
pub(crate) fn version_words(version: Option<rustls::ProtocolVersion>) -> String {
    match version {
        Some(rustls::ProtocolVersion::TLSv1_3) => "TLS 1.3".to_string(),
        Some(rustls::ProtocolVersion::TLSv1_2) => "TLS 1.2".to_string(),
        Some(other) => format!("{other:?}"),
        None => "TLS".to_string(),
    }
}

/// `tls-server-end-point` channel binding (RFC 5929) of a server's
/// certificate, for SCRAM's `-PLUS`: the certificate hashed by its
/// signature's hash, SHA-256 for MD5 and SHA-1. `None` for a signature
/// whose hash is not plain to see (RSA-PSS, Ed25519): SCRAM then goes
/// without binding, as libpq's `channel_binding=prefer` does.
pub(crate) fn end_point(cert: &[u8]) -> Option<Vec<u8>> {
    use sha2::Digest;
    let oid = signature_oid(cert)?;
    const RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01];
    const ECDSA: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04];
    let rsa = |last: u8| oid == [RSA, &[last]].concat();
    let ecdsa = |tail: &[u8]| oid == [ECDSA, tail].concat();
    // md5, sha1 and sha256 With RSAEncryption; ecdsa-with-SHA1, -SHA256.
    let hash = if rsa(4) || rsa(5) || rsa(11) || ecdsa(&[0x01]) || ecdsa(&[0x03, 0x02]) {
        256
    } else if rsa(12) || ecdsa(&[0x03, 0x03]) {
        384
    } else if rsa(13) || ecdsa(&[0x03, 0x04]) {
        512
    } else {
        return None;
    };
    Some(match hash {
        256 => sha2::Sha256::digest(cert).to_vec(),
        384 => sha2::Sha384::digest(cert).to_vec(),
        _ => sha2::Sha512::digest(cert).to_vec(),
    })
}

/// One DER element: its tag, its content and what follows it.
fn element(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = bytes.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = if first < 0x80 {
        (first as usize, rest)
    } else {
        let count = (first & 0x7f) as usize;
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let length = rest[..count]
            .iter()
            .fold(0usize, |length, byte| length << 8 | *byte as usize);
        (length, &rest[count..])
    };
    (rest.len() >= length).then(|| (tag, &rest[..length], &rest[length..]))
}

/// The OID of a certificate's `signatureAlgorithm`.
fn signature_oid(cert: &[u8]) -> Option<&[u8]> {
    let (0x30, certificate, _) = element(cert)? else {
        return None;
    };
    let (_, _tbs, rest) = element(certificate)?;
    let (0x30, algorithm, _) = element(rest)? else {
        return None;
    };
    let (0x06, oid, _) = element(algorithm)? else {
        return None;
    };
    Some(oid)
}

/// What a MySQL server's certificate showed in a handshake of its own
/// ([`probe`]).
pub(crate) struct Probed {
    /// The server takes no encrypted connection.
    pub refused: bool,
    /// The names its certificate holds, where they are not the
    /// connection's host (for `verify-ca`, whose MySQL connect then checks
    /// against one of them).
    pub names: Vec<String>,
}

/// MySQL's encryption begins inside its protocol, in the crate: before
/// a mode that checks the certificate, the session shakes hands once on a
/// connection of its own (the server's greeting read, an `SSLRequest` sent,
/// the handshake with this module's checks), so a refusal is said in this
/// module's words and `verify-ca` learns a name the certificate holds.
pub(crate) async fn probe(tls: &Tls, host: &str, port: u16) -> Result<Probed, Error> {
    let Some(stream) = greet(host, port).await? else {
        return Ok(Probed {
            refused: true,
            names: Vec::new(),
        });
    };
    if tls.mode != SslMode::VerifyCa {
        let mut stream = tls.connect(tls.config()?, stream).await?;
        let _ = tokio::io::AsyncWriteExt::shutdown(&mut stream).await;
        return Ok(Probed {
            refused: false,
            names: Vec::new(),
        });
    }
    // `verify-ca`: the authority checked, and the names the certificate
    // holds kept where the host is not among them.
    let names = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut config = (*tls.config()?).clone();
    config
        .dangerous()
        .set_certificate_verifier(Arc::new(Collect {
            inner: Verifier {
                mode: SslMode::VerifyCa,
                webpki: Some(
                    WebPkiServerVerifier::builder_with_provider(Arc::new(tls.roots()?), provider())
                        .build()
                        .map_err(|e| Error::new(format!("TLS: {e}")))?,
                ),
                provider: provider(),
            },
            names: names.clone(),
        }));
    let mut stream = tls.connect(Arc::new(config), stream).await?;
    let _ = tokio::io::AsyncWriteExt::shutdown(&mut stream).await;
    let names = names.lock().map(|names| names.clone()).unwrap_or_default();
    Ok(Probed {
        refused: false,
        names,
    })
}

/// A connection to a MySQL server up to the start of its encryption: its
/// greeting read and an `SSLRequest` sent. `None` where the server says it
/// takes no encrypted connection.
async fn greet(host: &str, port: u16) -> Result<Option<tokio::net::TcpStream>, Error> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let io =
        |e: std::io::Error| Error::new(format!("error connecting to server at {host}:{port}: {e}"));
    let mut stream = tokio::net::TcpStream::connect((host, port))
        .await
        .map_err(io)?;
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await.map_err(io)?;
    let length = u32::from_le_bytes([header[0], header[1], header[2], 0]) as usize;
    let mut greeting = vec![0u8; length];
    stream.read_exact(&mut greeting).await.map_err(io)?;
    // Protocol 10: its version, the server's version up to a NUL, the
    // connection's id (4), the scramble's first part (8), a filler, then
    // the low two bytes of the capabilities. An error packet is 0xff.
    if greeting.first() != Some(&10) {
        return Err(Error::new(format!(
            "the server at {host}:{port} did not greet as MySQL does"
        )));
    }
    let at = greeting
        .iter()
        .skip(1)
        .position(|b| *b == 0)
        .map(|nul| 1 + nul + 1 + 4 + 8 + 1);
    let capabilities = at
        .and_then(|at| greeting.get(at..at + 2))
        .map(|low| u16::from_le_bytes([low[0], low[1]]))
        .unwrap_or_default();
    const CLIENT_SSL: u16 = 0x0800;
    if capabilities & CLIENT_SSL == 0 {
        return Ok(None);
    }
    // SSLRequest: the client's capabilities (PROTOCOL_41, SSL,
    // SECURE_CONNECTION), the largest packet, utf8mb4, 23 zeros; the
    // packet's number 1.
    let mut request = vec![32, 0, 0, 1];
    request.extend_from_slice(&(0x0200u32 | 0x0800 | 0x8000).to_le_bytes());
    request.extend_from_slice(&(16u32 << 20).to_le_bytes());
    request.push(45);
    request.extend_from_slice(&[0; 23]);
    stream.write_all(&request).await.map_err(io)?;
    Ok(Some(stream))
}

/// A verifier that keeps the names a certificate holds when they are not
/// the host's.
#[derive(Debug)]
struct Collect {
    inner: Verifier,
    names: Arc<std::sync::Mutex<Vec<String>>>,
}

impl ServerCertVerifier for Collect {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if let Some(webpki) = &self.inner.webpki {
            if let Err(rustls::Error::InvalidCertificate(
                CertificateError::NotValidForNameContext { presented, .. },
            )) = webpki.verify_server_cert(
                end_entity,
                intermediates,
                server_name,
                ocsp_response,
                now,
            ) {
                if let Ok(mut names) = self.names.lock() {
                    *names = self::names(&presented);
                }
            }
        }
        self.inner
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::Ssl;

    fn server(ssl: Option<Ssl>) -> ServerTarget {
        ServerTarget {
            host: "db.example".to_string(),
            port: 5432,
            ssl,
            ..ServerTarget::default()
        }
    }

    /// Windows and macOS: the system's roots are read from its certificate
    /// stores (rustls-native-certs on schannel's store API) or its Keychain
    /// (on the Security framework's trust settings), read only.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_systems_roots_are_read_from_its_store() {
        let found = rustls_native_certs::load_native_certs();
        eprintln!(
            "{} roots, {} errors: {:?}",
            found.certs.len(),
            found.errors.len(),
            found.errors
        );
        let roots = system_roots().unwrap();
        assert!(roots.len() > 10, "{}", roots.len());
        let tls = Tls::of(&server(Some(Ssl {
            mode: SslMode::VerifyFull,
            ..Ssl::default()
        })));
        assert!(tls.roots().unwrap().len() > 10);
        tls.config().unwrap();
    }

    /// A `verify-full` handshake with a public host's chain against the
    /// system's roots, and the words when the name is not the
    /// certificate's: only with `WEEP_TEST_TLS_HOST` (`host:port`), as it
    /// asks the network.
    #[test]
    fn a_public_hosts_chain_is_checked_against_the_systems_roots() {
        let Some(at) = std::env::var("WEEP_TEST_TLS_HOST").ok() else {
            eprintln!("skipped: WEEP_TEST_TLS_HOST=<host:port> shakes hands with a public host");
            return;
        };
        let (host, port) = at.rsplit_once(':').unwrap();
        let port: u16 = port.parse().unwrap();
        let address = std::net::ToSocketAddrs::to_socket_addrs(&(host, port))
            .unwrap()
            .find(|address| address.is_ipv4())
            .unwrap();
        let shake = |name: &str| {
            let tls = Tls::of(&ServerTarget {
                host: name.to_string(),
                port,
                ssl: Some(Ssl {
                    mode: SslMode::VerifyFull,
                    ..Ssl::default()
                }),
                ..ServerTarget::default()
            });
            let config = tls.config().unwrap();
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let stream = tokio::net::TcpStream::connect(address).await.unwrap();
                    tls.connect(config, stream)
                        .await
                        .map(|stream| format!("{:?}", stream.get_ref().1.protocol_version()))
                })
        };
        let version = shake(host).unwrap();
        eprintln!("{at}: {version}");
        let e = shake(&address.ip().to_string()).unwrap_err();
        assert!(e.message.contains("is not for"), "{e}");
    }

    #[test]
    fn modes_are_tried_in_the_clients_order() {
        let tries = |mode| {
            Tls::of(&server(Some(Ssl {
                mode,
                ..Ssl::default()
            })))
            .tries()
        };
        assert_eq!(tries(SslMode::Disable), [Try::Plain]);
        assert_eq!(tries(SslMode::Allow), [Try::Plain, Try::Encrypted]);
        assert_eq!(tries(SslMode::Prefer), [Try::Encrypted, Try::Plain]);
        assert_eq!(tries(SslMode::VerifyFull), [Try::Encrypted]);
        // No `ssl` is `prefer`.
        assert_eq!(Tls::of(&server(None)).mode, SslMode::Prefer);
        // `require` with a CA checks the authority.
        let named = Tls::of(&server(Some(Ssl {
            ca: Some("/ca.pem".to_string()),
            ..Ssl::default()
        })));
        assert_eq!(named.mode, SslMode::VerifyCa);
        // A socket is never encrypted.
        let mut socket = server(Some(Ssl::default()));
        socket.host = "/run/postgresql".to_string();
        assert_eq!(Tls::of(&socket).mode, SslMode::Disable);
    }

    #[test]
    fn the_names_a_certificate_holds_are_read_from_webpkis_words() {
        assert_eq!(
            names(&[
                "DnsName(\"db.example\")".to_string(),
                "IpAddress(10.0.0.5)".to_string(),
                "DirectoryName".to_string(),
            ]),
            ["db.example", "10.0.0.5"]
        );
    }

    #[test]
    fn a_missing_key_or_certificate_is_said() {
        let tls = Tls::of(&server(Some(Ssl {
            cert: Some("/c.pem".to_string()),
            ..Ssl::default()
        })));
        assert!(tls.identity().unwrap_err().message.contains("`ssl.key`"));
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("k.pem");
        std::fs::write(
            &key,
            "-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n",
        )
        .unwrap();
        assert!(read_key(&key).unwrap_err().message.contains("is encrypted"));
    }

    #[test]
    fn the_signatures_algorithm_is_read_from_the_certificate() {
        // SEQUENCE { SEQUENCE {} (the tbs, empty here), SEQUENCE { OID
        // ecdsa-with-SHA384 }, BIT STRING }.
        let cert = [
            0x30, 0x10, 0x30, 0x00, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04,
            0x03, 0x03, 0x03, 0x00,
        ];
        assert_eq!(end_point(&cert).map(|hash| hash.len()), Some(48));
        let mut sha256 = cert;
        sha256[15] = 0x02;
        assert_eq!(end_point(&sha256).map(|hash| hash.len()), Some(32));
        let mut unknown = cert;
        unknown[13] = 0x05;
        assert_eq!(end_point(&unknown), None);
    }
}
