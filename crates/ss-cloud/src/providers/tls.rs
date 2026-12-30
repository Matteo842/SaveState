//! TLS for `WebDAV`, `RomM` and FTPS: rustls with the ring crypto, certificates
//! checked by the system (Windows certificate store, or the system roots on
//! Linux), so a NAS whose certificate authority the user installed in the
//! system is trusted like in a browser.

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::error::CloudError;

/// How the server certificate is checked.
#[derive(Debug, Clone, Default)]
pub enum Trust {
    /// By the system, as a browser does.
    #[default]
    System,
    /// By the system plus these extra roots (tests with a self-signed
    /// server).
    SystemPlus(Vec<CertificateDer<'static>>),
    /// Not at all ("Verify SSL" unticked: self-signed NAS).
    Nothing,
}

/// The *ring* crypto. rustls 0.23.48 marks it deprecated because it has
/// no post-quantum key exchange; the alternative (aws-lc-rs) needs a C
/// toolchain with cmake and nasm to build on Windows. Kept on purpose:
/// see the crate README.
#[allow(deprecated)]
pub(crate) fn crypto() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// A client configuration for `trust`.
pub(crate) fn client_config(trust: &Trust) -> Result<Arc<ClientConfig>, CloudError> {
    let provider = crypto();
    let tls_error = |e: rustls::Error| CloudError::Certificate {
        target: "TLS setup".to_owned(),
        detail: e.to_string(),
    };
    let verifier: Arc<dyn ServerCertVerifier> = match trust {
        Trust::System => {
            Arc::new(rustls_platform_verifier::Verifier::new(provider.clone()).map_err(tls_error)?)
        }
        Trust::SystemPlus(roots) => Arc::new(
            rustls_platform_verifier::Verifier::new_with_extra_roots(
                roots.iter().cloned(),
                provider.clone(),
            )
            .map_err(tls_error)?,
        ),
        Trust::Nothing => Arc::new(AcceptAnyCertificate(provider.clone())),
    };
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(tls_error)?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// The same for the HTTP client (ureq).
pub(crate) fn ureq_config(trust: &Trust) -> TlsConfig {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(crypto());
    match trust {
        Trust::System => tls.root_certs(RootCerts::PlatformVerifier),
        Trust::SystemPlus(roots) => tls.root_certs(RootCerts::Specific(Arc::new(
            roots
                .iter()
                .map(|r| ureq::tls::Certificate::from_der(r.as_ref()).to_owned())
                .collect(),
        ))),
        Trust::Nothing => tls.disable_verification(true),
    }
    .build()
}

/// An HTTP request that got no answer from `target`: its certificate, or
/// the network.
pub(crate) fn transport_error(target: String, error: &ureq::Error) -> CloudError {
    let detail = error.to_string();
    if matches!(error, ureq::Error::Tls(_) | ureq::Error::Rustls(_))
        || is_certificate_error(&detail)
    {
        CloudError::Certificate { target, detail }
    } else {
        CloudError::Connect { target, detail }
    }
}

/// Accepts any certificate but still checks that the server owns it (the
/// handshake signatures), like Python's `CERT_NONE`.
#[derive(Debug)]
struct AcceptAnyCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AcceptAnyCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// True when an error text is about the certificate.
pub(crate) fn is_certificate_error(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("certificate") || text.contains("unknownissuer") || text.contains("cert")
}
