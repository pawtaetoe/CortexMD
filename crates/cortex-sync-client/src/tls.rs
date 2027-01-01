// The TLS every HTTPS client in the app shares: ring for the cryptography, and who is trusted.
// Android's system verifier needs setting up from Java and panics without it, so Android
// trusts Mozilla's roots, bundled; other systems trust their own.

use std::sync::Once;

static CRYPTO: Once = Once::new();

// An async client's builder; every client starts from this or `blocking_client_builder`.
pub fn client_builder() -> reqwest::ClientBuilder {
    install_tls();
    let builder = reqwest::Client::builder();
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(bundled_roots());
    builder
}

pub fn blocking_client_builder() -> reqwest::blocking::ClientBuilder {
    install_tls();
    let builder = reqwest::blocking::Client::builder();
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(bundled_roots());
    builder
}

#[cfg(any(target_os = "android", test))]
fn bundled_roots() -> Vec<reqwest::Certificate> {
    webpki_root_certs::TLS_SERVER_ROOT_CERTS
        .iter()
        .map(|root| reqwest::Certificate::from_der(root).expect("a bundled root is a certificate"))
        .collect()
}

// Installs ring as rustls's process-wide provider, which reqwest takes. ring is the only one
// built in, as aws-lc-rs needs a C toolchain on Windows; rustls marks it deprecated for
// lacking post-quantum key exchange, which a personal server can do without for now.
fn install_tls() {
    #[allow(deprecated)]
    CRYPTO.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_build_on_the_bundled_roots_alone() {
        let roots = bundled_roots();
        assert!(roots.len() > 50, "{}", roots.len());
        install_tls();
        let client = reqwest::Client::builder().tls_certs_only(roots).build();
        assert!(client.is_ok(), "{client:?}");
    }

    // Run by hand: `CORTEX_TLS_URL=https://… cargo test -p cortex-sync-client -- --ignored`.
    #[test]
    #[ignore = "needs a network"]
    fn the_bundled_roots_reach_a_real_server() {
        let url = std::env::var("CORTEX_TLS_URL").unwrap();
        install_tls();
        let client = reqwest::blocking::Client::builder()
            .tls_certs_only(bundled_roots())
            .build()
            .unwrap();
        client.get(url).send().unwrap();
    }
}
