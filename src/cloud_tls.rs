//! Encryption for every connection that carries the user's words to a cloud service.
//!
//! Recorded traffic must stay unreadable even to a future quantum computer, so these connections
//! prefer the X25519MLKEM768 key exchange. It combines the classic one with a quantum-safe one and
//! holds as long as either does. A service that does not know it gets the classic one.
//! Updates and model downloads keep the classic setup on purpose: a network that rejects the larger
//! first message must not be able to block a fix.

use rustls::{
    crypto::{aws_lc_rs, ring, CryptoProvider},
    ClientConfig, RootCertStore,
};
use std::sync::{Arc, OnceLock};

/// Set this to `1` and restart Draftr if a network drops the larger first message. Draftr never
/// falls back by itself, because then anyone on the network could switch the protection off.
const CLASSIC_ENV_VAR: &str = "DRAFTR_CLASSIC_ENCRYPTION";

pub(crate) fn config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG.get_or_init(|| build(std::env::var_os(CLASSIC_ENV_VAR).is_some_and(|v| v == "1"))).clone()
}

fn build(classic: bool) -> Arc<ClientConfig> {
    use aws_lc_rs::kx_group::{SECP256R1, SECP384R1, X25519, X25519MLKEM768};
    let provider = if classic {
        ring::default_provider()
    } else {
        CryptoProvider {
            kx_groups: vec![X25519MLKEM768, X25519, SECP256R1, SECP384R1],
            ..aws_lc_rs::default_provider()
        }
    };
    let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let config = ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .expect("both providers support TLS 1.2 and 1.3")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::{io::Read, net::{SocketAddr, TcpListener}, time::Duration};

    /// Let `connect` open a TLS connection to a local listener, and check whether its first message
    /// already carries an X25519MLKEM768 key.
    pub(crate) fn offers_quantum_safe_key(connect: impl FnOnce(SocketAddr)) -> bool {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut header = [0u8; 5];
            stream.read_exact(&mut header).unwrap();
            assert_eq!(header[0], 22, "not a TLS handshake");
            let mut hello = vec![0u8; u16::from_be_bytes([header[3], header[4]]) as usize];
            stream.read_exact(&mut hello).unwrap();
            hello
        });
        connect(addr);
        // Group 0x11EC, followed by the length of its key: 1,216 bytes.
        server.join().unwrap().windows(4).any(|w| w == [0x11, 0xEC, 0x04, 0xC0])
    }
}

#[cfg(test)]
mod tests {
    use super::{test_support::offers_quantum_safe_key, *};
    use std::{net::TcpStream, path::Path, time::Duration};

    #[test]
    fn the_off_switch_returns_to_classic_encryption() {
        for classic in [false, true] {
            let agent = ureq::AgentBuilder::new().tls_config(build(classic)).build();
            let offered = offers_quantum_safe_key(|addr| {
                assert!(agent.get(&format!("https://{addr}/")).call().is_err());
            });
            assert_eq!(offered, !classic);
        }
    }

    /// New connections must use `config()`, unless they stay on this PC or are listed here.
    #[test]
    fn no_cloud_connection_bypasses_this_setup() {
        fn scan(dir: &Path, secured: &mut usize) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    scan(&path, secured);
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                let code = source.split("#[cfg(test)]\nmod ").next().unwrap();
                let name = path.file_name().unwrap().to_str().unwrap();
                for (at, _) in code.match_indices("AgentBuilder::new()") {
                    let rest = &code[at..];
                    let end = [";", ".build()"].iter().filter_map(|stop| rest.find(stop)).min().unwrap();
                    let line = code[..at].lines().count();
                    if rest[..end].contains("cloud_tls::config()") {
                        *secured += 1;
                    } else if !rest[..end].contains("try_proxy_from_env(false)") {
                        // Updates and model downloads.
                        assert!(["updater.rs", "download.rs"].contains(&name), "{name}:{line}");
                    }
                }
                for default in ["ureq::get(", "ureq::post(", "ureq::agent()", "ClientConfig::builder()", "tls_with_config(req, tcp, None, None)"] {
                    assert!(name == "cloud_tls.rs" || !code.contains(default), "{name}: {default}");
                }
            }
        }
        let mut secured = 0;
        scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut secured);
        assert_eq!(secured, 8, "update this number together with the connections");
    }

    /// Only the handshake: no key, no account and no text is sent.
    #[test]
    #[ignore = "connects to the cloud services"]
    fn live_cloud_services_agree_on_a_quantum_safe_key() {
        let hosts = ["api.anthropic.com", "api.openai.com", "generativelanguage.googleapis.com", "api.elevenlabs.io"];
        for (host, classic) in hosts.into_iter().flat_map(|host| [(host, false), (host, true)]) {
            let mut tcp = TcpStream::connect((host, 443)).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut tls = rustls::ClientConnection::new(build(classic), host.try_into().unwrap()).unwrap();
            let started = std::time::Instant::now();
            while tls.is_handshaking() {
                tls.complete_io(&mut tcp).unwrap();
            }
            let group = tls.negotiated_key_exchange_group().unwrap().name();
            println!("{host}: {group:?} in {:?}", started.elapsed());
            assert_eq!(group == rustls::NamedGroup::X25519MLKEM768, !classic, "{host}");
        }
    }
}
