//! Checks the `wss://` path against a public Nalix host named by NALIX_LIVE_URL. Without it there is nothing to test and
//! it passes. NALIX_LIVE_CA may name a PEM file with extra root certificates, for networks that intercept TLS.

#![cfg(feature = "tls")]

use std::time::Duration;

use nalix::*;

#[test]
fn handshake_ping_rekey_and_resume_over_tls() {
    let Ok(url) = std::env::var("NALIX_LIVE_URL") else { return };
    let mut options = SessionOptions::new(url);
    if let Ok(path) = std::env::var("NALIX_LIVE_CA") {
        use rustls::pki_types::{pem::PemObject, CertificateDer};
        let certificates = CertificateDer::pem_file_iter(path).unwrap();
        options.extra_root_certificates = certificates.map(|c| c.unwrap().to_vec()).collect();
    }
    let session = Session::new(options).unwrap();
    session.connect_with_resume().unwrap();
    session.ping(Duration::from_secs(5)).unwrap();
    session.sync_time(Duration::from_secs(5)).unwrap();
    session.rekey(Duration::from_secs(5)).unwrap();
    session.ping(Duration::from_secs(5)).unwrap();
    session.disconnect();
    println!("resume: {:?}", session.connect_with_resume().unwrap());
    session.ping(Duration::from_secs(5)).unwrap();
}
