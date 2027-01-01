//! The server side of the TLS connections with the app, one certificate for each host.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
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
    authority: CertificateAuthority,
    provider: Arc<CryptoProvider>,
    cache: Mutex<HashMap<String, Arc<ServerConfig>>>,
}

impl Certificates {
    pub fn new(authority: CertificateAuthority, provider: Arc<CryptoProvider>) -> Self {
        Self(Arc::new(Kept {
            authority,
            provider,
            cache: Mutex::default(),
        }))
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
                let leaf = kept
                    .authority
                    .issue(host)
                    .expect("certificate for the host");
                let mut config = ServerConfig::builder_with_provider(kept.provider.clone())
                    .with_safe_default_protocol_versions()
                    .expect("protocol versions of the provider")
                    .with_no_client_auth()
                    .with_single_cert(vec![leaf.certificate], leaf.private_key)
                    .expect("key of the certificate");
                config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
                Arc::new(config)
            })
            .clone()
    }
}
