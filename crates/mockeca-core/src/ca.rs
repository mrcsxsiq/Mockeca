//! The certificate authority of this Mac, and the certificates it issues for the hosts that
//! Mockeca reads.
//!
//! Each Mac makes its own authority the first time it needs one. The private key stays in the
//! [`SecretStore`] and is never part of what this module exports.

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, pem::PemObject};
use time::{Duration, OffsetDateTime};

use crate::secrets::{SecretError, SecretStore};

const AUTHORITY_DAYS: i64 = 5 * 365;
/// Apple platforms reject server certificates that last 398 days or more.
const LEAF_DAYS: i64 = 90;
/// A device whose clock is a little behind still accepts a certificate that was just made.
const CLOCK_SKEW: Duration = Duration::days(1);
const KEY_HEADER: &str = "-----BEGIN PRIVATE KEY-----";

#[derive(Debug, thiserror::Error)]
pub enum CertificateError {
    #[error(transparent)]
    Store(#[from] SecretError),
    #[error("could not create the certificate: {0}")]
    Create(#[from] rcgen::Error),
    /// The stored authority is damaged. It is left as it is: devices trust it, so replacing it
    /// is a decision for the user.
    #[error("the stored certificate authority cannot be read")]
    Unreadable,
}

/// A certificate for one host, with its key.
pub struct Leaf {
    pub certificate: CertificateDer<'static>,
    pub private_key: PrivateKeyDer<'static>,
}

pub struct CertificateAuthority {
    pem: String,
    certificate: CertificateDer<'static>,
    issuer: Issuer<'static, KeyPair>,
}

impl CertificateAuthority {
    /// Loads the authority kept in `store`, creating it there the first time.
    pub fn load_or_create(store: &dyn SecretStore) -> Result<Self, CertificateError> {
        match store.read()? {
            Some(stored) => Self::decode(&stored),
            None => Self::create(store),
        }
    }

    /// Makes a new authority and keeps it in `store`, in place of the one there. Devices that
    /// trust the old one have to trust this one.
    pub fn replace(store: &dyn SecretStore) -> Result<Self, CertificateError> {
        Self::create(store)
    }

    /// The certificate that devices must trust, as PEM.
    pub fn certificate_pem(&self) -> &str {
        &self.pem
    }

    /// The certificate that devices must trust, as DER.
    pub fn certificate_der(&self) -> &CertificateDer<'static> {
        &self.certificate
    }

    /// A certificate for `host`, a name or an IP address, signed by this authority.
    pub fn issue(&self, host: &str) -> Result<Leaf, CertificateError> {
        // An IPv6 address comes between brackets in a URL.
        let host = host.trim_start_matches('[').trim_end_matches(']');
        // A key for each certificate. The serial number comes from it, so no two share one.
        let key = KeyPair::generate()?;

        let mut params = CertificateParams::new(vec![host.to_owned()])?;
        // The host goes in the alternative names. The common name only holds 64 characters.
        params.distinguished_name = named(&host.chars().take(64).collect::<String>());
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        set_validity(&mut params, LEAF_DAYS);

        let certificate = params.signed_by(&key, &self.issuer)?;
        Ok(Leaf {
            certificate: certificate.der().clone(),
            private_key: PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        })
    }

    fn create(store: &dyn SecretStore) -> Result<Self, CertificateError> {
        let key = KeyPair::generate()?;

        let mut params = CertificateParams::default();
        // It signs server certificates only, never another authority.
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        // Tells the authorities of two Macs apart without saying anything about either.
        let id: String = key.public_key_raw()[1..5]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        params.distinguished_name = named(&format!("Mockeca CA {id}"));
        set_validity(&mut params, AUTHORITY_DAYS);

        let certificate = params.self_signed(&key)?;
        let pem = certificate.pem();
        store.write(format!("{pem}{}", key.serialize_pem()).as_bytes())?;

        Ok(Self {
            pem,
            certificate: certificate.der().clone(),
            issuer: Issuer::new(params, key),
        })
    }

    fn decode(stored: &[u8]) -> Result<Self, CertificateError> {
        let unreadable = |_| CertificateError::Unreadable;
        let text = std::str::from_utf8(stored).map_err(|_| CertificateError::Unreadable)?;
        let split = text.find(KEY_HEADER).ok_or(CertificateError::Unreadable)?;
        let (pem, key) = text.split_at(split);

        let certificate = CertificateDer::from_pem_slice(pem.as_bytes())
            .map_err(|_| CertificateError::Unreadable)?;
        let key = KeyPair::from_pem(key).map_err(unreadable)?;
        let issuer = Issuer::from_ca_cert_der(&certificate, key).map_err(unreadable)?;

        Ok(Self {
            pem: pem.to_owned(),
            certificate,
            issuer,
        })
    }
}

fn named(common_name: &str) -> DistinguishedName {
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, common_name);
    name
}

fn set_validity(params: &mut CertificateParams, days: i64) {
    let now = OffsetDateTime::now_utc();
    params.not_before = now - CLOCK_SKEW;
    params.not_after = now + Duration::days(days);
}
