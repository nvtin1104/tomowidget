//! Khóa riêng của máy này và đường mã hóa giữa hai máy cài TomoWidget.
//!
//! Không có bên thứ ba chứng thực. Mỗi máy tự ký một chứng chỉ và giữ mãi; hai máy nhận ra nhau
//! bằng dấu của chứng chỉ đó, sau khi người dùng đã so số trên hai màn hình một lần.

use super::server::{Line, Plain, Stream};
use ring::digest::{Context, SHA256, digest};
use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring as crypto, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::NoServerSessionStorage;
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::version::TLS13;
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, DistinguishedName, Error, ServerConfig,
    ServerConnection, SignatureScheme, StreamOwned,
};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::{self, ErrorKind};
use std::net::IpAddr;
use std::sync::Arc;

/// Dấu của một máy: SHA-256 của chứng chỉ.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Key([u8; 32]);

impl Key {
    fn of(cert: &[u8]) -> Self {
        Self(sha(cert))
    }

    /// Phần đầu, đủ để nhận ra máy trong lời chào. Lúc kết nối vẫn so cả dấu.
    pub fn short(&self) -> String {
        hex(&self.0[..16])
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.short())
    }
}

impl From<Key> for String {
    fn from(key: Key) -> Self {
        hex(&key.0)
    }
}

impl TryFrom<String> for Key {
    type Error = &'static str;
    fn try_from(text: String) -> Result<Self, Self::Error> {
        let bytes = unhex(&text).and_then(|bytes| bytes.try_into().ok());
        bytes.map(Self).ok_or("không phải dấu của một máy")
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

pub fn sha(bytes: &[u8]) -> [u8; 32] {
    digest(&SHA256, bytes).as_ref().try_into().expect("SHA-256 dài 32 byte")
}

/// Số bí mật dùng một lần khi hai máy làm quen.
pub fn nonce() -> [u8; 32] {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("hệ thống không có nguồn số ngẫu nhiên");
    bytes
}

/// Sáu chữ số hiện trên cả hai màn hình. Có máy đứng giữa thì mỗi bên thấy một dấu khác nên ra số
/// khác. Bên gọi đã nộp SHA-256 của `caller` trước khi biết `host`, nên không bên nào dò được số
/// theo ý mình.
pub fn code(calling: Key, hosting: Key, caller: &[u8; 32], host: &[u8; 32]) -> String {
    let mut all = Context::new(&SHA256);
    all.update(b"tomowidget meet 1");
    [&calling.0, &hosting.0, caller, host].into_iter().for_each(|part| all.update(part));
    let first = all.finish().as_ref()[..8].try_into().map(u64::from_be_bytes).unwrap_or_default();
    format!("{:06}", first % 1_000_000)
}

/// Chứng chỉ và khóa của máy này, dạng cất trong file.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Papers {
    cert: String,
    secret: String,
}

pub struct Own {
    pub key: Key,
    pub papers: Papers,
    server: Arc<ServerConfig>,
    client: Arc<ClientConfig>,
}

impl Own {
    pub fn new() -> Self {
        let pair = rcgen::KeyPair::generate().expect("tạo được khóa");
        let params = rcgen::CertificateParams::new(vec!["tomowidget".to_owned()]);
        let cert = params.and_then(|p| p.self_signed(&pair)).expect("tự ký được chứng chỉ");
        let papers = Papers { cert: hex(cert.der()), secret: hex(&pair.serialize_der()) };
        Self::load(papers).expect("dùng được khóa vừa tạo")
    }

    pub fn load(papers: Papers) -> Option<Self> {
        let (cert, secret) = (unhex(&papers.cert)?, unhex(&papers.secret)?);
        let key = Key::of(&cert);
        let chain = vec![CertificateDer::from(cert)];
        let secret = || PrivatePkcs8KeyDer::from(secret.clone()).into();
        #[expect(deprecated, reason = "chỉ thiếu thuật toán chống máy tính lượng tử")]
        let provider = Arc::new(crypto::default_provider());
        let anyone = Arc::new(Anyone(provider.clone()));

        let server = ServerConfig::builder_with_provider(provider.clone());
        let server = server.with_protocol_versions(&[&TLS13]).ok()?;
        let server = server.with_client_cert_verifier(anyone.clone());
        let mut server = server.with_single_cert(chain.clone(), secret()).ok()?;
        // Mỗi kết nối bắt tay lại từ đầu, để lúc nào cũng biết chắc ai ở đầu kia.
        server.session_storage = Arc::new(NoServerSessionStorage {});
        server.send_tls13_tickets = 0;

        let client = ClientConfig::builder_with_provider(provider);
        let client = client.with_protocol_versions(&[&TLS13]).ok()?;
        let client = client.dangerous().with_custom_certificate_verifier(anyone);
        let mut client = client.with_client_auth_cert(chain, secret()).ok()?;
        client.resumption = Resumption::disabled();
        client.enable_sni = false;
        Some(Self { key, papers, server: Arc::new(server), client: Arc::new(client) })
    }

    /// Bắt tay với máy vừa gọi tới. Trả về đường mã hóa và dấu của máy đó.
    pub fn greet(&self, line: Line) -> io::Result<(Box<dyn Stream>, Key)> {
        let mut plain = Plain(line);
        let mut secure = ServerConnection::new(self.server.clone()).map_err(broken)?;
        secure.complete_io(&mut plain)?;
        let key = key_of(secure.peer_certificates())?;
        Ok((Box::new(StreamOwned::new(secure, plain)), key))
    }

    /// Bắt tay với máy mình vừa gọi.
    pub fn call(&self, line: Line, at: IpAddr) -> io::Result<(Box<dyn Stream>, Key)> {
        let mut plain = Plain(line);
        let name = ServerName::IpAddress(at.into());
        let mut secure = ClientConnection::new(self.client.clone(), name).map_err(broken)?;
        secure.complete_io(&mut plain)?;
        let key = key_of(secure.peer_certificates())?;
        Ok((Box::new(StreamOwned::new(secure, plain)), key))
    }
}

fn broken(error: Error) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, error)
}

fn key_of(certs: Option<&[CertificateDer<'_>]>) -> io::Result<Key> {
    let first = certs.and_then(<[_]>::first).ok_or(ErrorKind::InvalidData)?;
    Ok(Key::of(first))
}

/// Nhận mọi chứng chỉ, nhưng máy kia phải chứng minh nó giữ khóa của chứng chỉ đó. Có tin máy ấy
/// hay không thì nơi gọi quyết định, theo dấu.
#[derive(Debug)]
struct Anyone(Arc<CryptoProvider>);

impl Anyone {
    fn check(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, signed, &self.0.signature_verification_algorithms)
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// TLS 1.2 không được bật nên phần này không bao giờ chạy tới.
fn too_old() -> Result<HandshakeSignatureValid, Error> {
    Err(Error::General("chỉ dùng TLS 1.3".into()))
}

impl ServerCertVerifier for Anyone {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        too_old()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.check(message, cert, signed)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

impl ClientCertVerifier for Anyone {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        too_old()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.check(message, cert, signed)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_survives_being_saved() {
        let own = Own::new();
        let text = serde_json::to_string(&own.papers).unwrap();
        let again = Own::load(serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(again.key, own.key);
        let key = serde_json::to_string(&own.key).unwrap();
        assert_eq!(serde_json::from_str::<Key>(&key).unwrap(), own.key);
        assert!(key.contains(&own.key.short()));
        for bad in ["\"\"", "\"xyz\"", "\"aé\"", "\"00\""] {
            assert!(serde_json::from_str::<Key>(bad).is_err());
        }
        assert!(Own::load(Papers { cert: "00".into(), secret: "11".into() }).is_none());
    }

    #[test]
    fn a_machine_in_the_middle_changes_the_number() {
        let [a, b, middle] = [1, 2, 3].map(|n| Key([n; 32]));
        let (x, y) = ([7; 32], [9; 32]);
        let right = code(a, b, &x, &y);
        assert!(right.len() == 6 && right.bytes().all(|c| c.is_ascii_digit()));
        assert_eq!(right, code(a, b, &x, &y));
        for other in [
            code(a, middle, &x, &y),
            code(middle, b, &x, &y),
            code(b, a, &x, &y),
            code(a, b, &y, &x),
        ] {
            assert_ne!(other, right);
        }
    }
}
