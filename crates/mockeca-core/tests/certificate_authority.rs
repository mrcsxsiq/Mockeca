//! A client that trusts the authority must accept its certificates without warnings.

use std::sync::Arc;

use mockeca_core::{
    ca::{CertificateAuthority, CertificateError},
    secrets::{InMemory, SecretStore},
};
use rustls_pki_types::{CertificateDer, ServerName};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::{
    TlsAcceptor, TlsConnector,
    rustls::{ClientConfig, RootCertStore, ServerConfig, crypto::aws_lc_rs},
};
use x509_parser::prelude::{FromDer, GeneralName, X509Certificate};

fn new_authority() -> CertificateAuthority {
    CertificateAuthority::load_or_create(&InMemory::default()).unwrap()
}

#[tokio::test]
async fn a_client_that_trusts_the_authority_accepts_its_certificates() {
    let authority = new_authority();

    for host in ["api.example.com", "127.0.0.1", "[::1]"] {
        handshake(&authority, authority.certificate_der(), host)
            .await
            .unwrap_or_else(|error| panic!("{host}: {error}"));
    }
}

#[tokio::test]
async fn a_client_that_trusts_another_authority_rejects_them() {
    let other = new_authority();

    let result = handshake(&new_authority(), other.certificate_der(), "api.example.com").await;

    assert!(result.is_err());
}

#[test]
fn certificates_are_what_apple_platforms_require() {
    let authority = new_authority();
    let leaf = authority.issue("api.example.com").unwrap();

    let (_, leaf) = X509Certificate::from_der(&leaf.certificate).unwrap();
    let validity = leaf.validity();
    let days = (validity.not_after.timestamp() - validity.not_before.timestamp()) / 86_400;
    assert!(days < 398, "the certificate lasts {days} days");
    assert!(
        leaf.extended_key_usage()
            .unwrap()
            .unwrap()
            .value
            .server_auth
    );
    let names = leaf.subject_alternative_name().unwrap().unwrap();
    assert!(
        names
            .value
            .general_names
            .contains(&GeneralName::DNSName("api.example.com"))
    );

    let (_, root) = X509Certificate::from_der(authority.certificate_der()).unwrap();
    let constraints = root.basic_constraints().unwrap().unwrap().value;
    assert!(constraints.ca);
    assert_eq!(constraints.path_len_constraint, Some(0));
}

#[test]
fn two_certificates_never_share_a_serial_number() {
    let authority = new_authority();
    let serial = |host| {
        let leaf = authority.issue(host).unwrap();
        let (_, leaf) = X509Certificate::from_der(&leaf.certificate).unwrap();
        leaf.raw_serial().to_vec()
    };

    assert_ne!(serial("api.example.com"), serial("api.example.com"));
}

#[test]
fn the_authority_is_created_once_for_each_store() {
    let store = InMemory::default();

    let first = CertificateAuthority::load_or_create(&store).unwrap();
    let again = CertificateAuthority::load_or_create(&store).unwrap();

    assert_eq!(first.certificate_der(), again.certificate_der());
    assert_eq!(first.certificate_pem(), again.certificate_pem());
    assert_ne!(first.certificate_der(), new_authority().certificate_der());
}

#[tokio::test]
async fn a_loaded_authority_signs_as_the_one_that_was_created() {
    let store = InMemory::default();
    let created = CertificateAuthority::load_or_create(&store).unwrap();

    let loaded = CertificateAuthority::load_or_create(&store).unwrap();

    handshake(&loaded, created.certificate_der(), "api.example.com")
        .await
        .unwrap();
}

#[test]
fn a_replaced_authority_is_the_one_kept() {
    let store = InMemory::default();
    let first = CertificateAuthority::load_or_create(&store).unwrap();

    let second = CertificateAuthority::replace(&store).unwrap();
    let loaded = CertificateAuthority::load_or_create(&store).unwrap();

    assert_ne!(second.certificate_der(), first.certificate_der());
    assert_eq!(loaded.certificate_der(), second.certificate_der());
}

#[test]
fn what_is_exported_has_no_private_key() {
    assert!(!new_authority().certificate_pem().contains("PRIVATE"));
}

#[test]
fn a_damaged_authority_is_reported_and_kept() {
    let store = InMemory::default();
    store.write(b"not a certificate").unwrap();

    let result = CertificateAuthority::load_or_create(&store);

    assert!(matches!(result, Err(CertificateError::Unreadable)));
    assert_eq!(store.read().unwrap().unwrap(), b"not a certificate");
}

/// Asks the trust policy of macOS, which is stricter than `rustls`, without installing anything.
#[cfg(target_os = "macos")]
#[test]
fn the_macos_trust_policy_accepts_its_certificates() {
    let authority = new_authority();
    let folder = std::env::temp_dir().join(format!("mockeca-trust-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (root, leaf) = (folder.join("root.pem"), folder.join("leaf.der"));
    std::fs::write(&root, authority.certificate_pem()).unwrap();
    let verify = |host: &str, name: &str| {
        std::fs::write(&leaf, authority.issue(host).unwrap().certificate).unwrap();
        std::process::Command::new("/usr/bin/security")
            .args(["verify-cert", "-L", "-p", "ssl", "-n", name, "-c"])
            .arg(&leaf)
            .arg("-r")
            .arg(&root)
            .output()
            .unwrap()
    };

    let accepted = verify("api.example.com", "api.example.com");
    // The check means something: the wrong name is refused.
    let refused = verify("api.example.com", "other.example.com");
    std::fs::remove_dir_all(&folder).unwrap();

    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    assert!(!refused.status.success());
}

/// Uses an item of its own in the Keychain, and removes it.
#[cfg(target_os = "macos")]
#[test]
fn the_keychain_keeps_the_authority() {
    use mockeca_core::secrets::Keychain;

    struct Cleanup(Keychain);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.0.delete().unwrap();
        }
    }

    let service = format!("app.mockeca.test-{}", std::process::id());
    let item = Cleanup(Keychain::new(service, "certificate-authority"));

    assert!(item.0.read().unwrap().is_none());
    let created = CertificateAuthority::load_or_create(&item.0).unwrap();
    let loaded = CertificateAuthority::load_or_create(&item.0).unwrap();
    assert_eq!(created.certificate_der(), loaded.certificate_der());
}

/// A TLS connection in memory between a server with a certificate for `host` and a client
/// that trusts `trusted`.
async fn handshake(
    authority: &CertificateAuthority,
    trusted: &CertificateDer<'static>,
    host: &str,
) -> std::io::Result<()> {
    let provider = Arc::new(aws_lc_rs::default_provider());
    let leaf = authority.issue(host).unwrap();
    let server = ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![leaf.certificate], leaf.private_key)
        .unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(trusted.clone()).unwrap();
    let client = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();

    let host = host.trim_start_matches('[').trim_end_matches(']');
    let name = ServerName::try_from(host.to_owned()).unwrap();
    let (near, far) = tokio::io::duplex(4096);
    let accept = async {
        let mut stream = TlsAcceptor::from(Arc::new(server)).accept(far).await?;
        stream.write_all(b"ok").await?;
        stream.shutdown().await
    };
    let connect = async {
        let mut stream = TlsConnector::from(Arc::new(client))
            .connect(name, near)
            .await?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await?;
        Ok::<_, std::io::Error>(())
    };

    let (connected, accepted) = tokio::join!(connect, accept);
    connected.and(accepted)
}
