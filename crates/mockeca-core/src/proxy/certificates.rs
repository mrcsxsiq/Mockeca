//! The server side of the TLS connections with the app, one certificate for each host.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use hudsucker::{
    certificate_authority::CertificateAuthority as Issuer,
    hyper::http::uri::Authority,
    rustls::{ServerConfig, crypto::CryptoProvider},
};

use crate::ca::CertificateAuthority;

/// Signs a certificate for each host the first time, and keeps it. Its copies share what they
/// keep: every port the proxy listens on presents the same certificates.
#[derive(Clone)]
pub struct Certificates(Arc<Kept>);

struct Kept {
    authority: RwLock<CertificateAuthority>,
    provider: Arc<CryptoProvider>,
    cache: Mutex<HashMap<String, Arc<ServerConfig>>>,
    http2: AtomicBool,
}

impl Certificates {
    pub fn new(authority: CertificateAuthority, provider: Arc<CryptoProvider>) -> Self {
        Self(Arc::new(Kept {
            authority: RwLock::new(authority),
            provider,
            cache: Mutex::default(),
            http2: AtomicBool::new(true),
        }))
    }

    /// Signs with another authority from now on.
    pub fn set_authority(&self, authority: CertificateAuthority) {
        let mut cache = self
            .0
            .cache
            .lock()
            .expect("no panic while the cache is held");
        let kept = self.0.authority.write();
        *kept.unwrap_or_else(PoisonError::into_inner) = authority;
        cache.clear();
    }

    /// Offers HTTP/2 to the apps, or not.
    pub fn set_http2(&self, on: bool) {
        let mut cache = self
            .0
            .cache
            .lock()
            .expect("no panic while the cache is held");
        self.0.http2.store(on, Ordering::Relaxed);
        cache.clear();
    }
}

impl Issuer for Certificates {
    async fn gen_server_config(&self, authority: &Authority) -> Arc<ServerConfig> {
        let host = authority.host().to_ascii_lowercase();
        let kept = &self.0;
        let mut cache = kept.cache.lock().expect("no panic while the cache is held");
        cache
            .entry(host)
            .or_insert_with_key(|host| {
                // `hudsucker` gives no way to fail here. A host taken from a request makes a
                // certificate, and a panic would end only this connection.
                let authority = kept.authority.read();
                let leaf = authority
                    .unwrap_or_else(PoisonError::into_inner)
                    .issue(host)
                    .expect("certificate for the host");
                let mut config = ServerConfig::builder_with_provider(kept.provider.clone())
                    .with_safe_default_protocol_versions()
                    .expect("protocol versions of the provider")
                    .with_no_client_auth()
                    .with_single_cert(vec![leaf.certificate], leaf.private_key)
                    .expect("key of the certificate");
                config.alpn_protocols = vec![b"http/1.1".to_vec()];
                if kept.http2.load(Ordering::Relaxed) {
                    config.alpn_protocols.insert(0, b"h2".to_vec());
                }
                Arc::new(config)
            })
            .clone()
    }
}
