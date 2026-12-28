use anyhow::{Context, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use parking_lot::RwLock;
use rand::Rng;
use rcgen::{CertificateParams, DnType, KeyPair, SanType};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

pub const AUTH_VERSION: &str = "1";
pub const PAIR_SCHEME_VERSION: &str = "OTL-PAIR-v1";
pub const PAIRING_TTL: Duration = Duration::from_secs(300); // 5 minutes

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDevice {
    pub client_id: String,
    pub client_name: String,
    pub shared_secret: String, // Base64URL 32-byte key
    pub paired_at_unix: u64,
    pub last_connected_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedSecrets {
    pub server_id: String,
    pub cert_pem: String,
    pub key_pem: String,
    pub cert_fingerprint: String, // Base64URL SHA-256 of DER cert
    pub paired_devices: HashMap<String, PairedDevice>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingPairing {
    pub token: String,
    pub short_code: String, // e.g. K7M3-9PQ2
    pub expires_at_unix: u64,
    #[serde(skip)]
    pub expires_at: Instant,
}

pub struct SecurityManager {
    store_path: PathBuf,
    secrets: RwLock<PersistedSecrets>,
    pending: RwLock<Option<PendingPairing>>,
}

impl SecurityManager {
    pub fn load_or_init(lan_ips: &[IpAddr]) -> Result<Self> {
        let dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("OpenTabletLink");
        fs::create_dir_all(&dir).context("create OpenTabletLink config dir")?;
        let store_path = dir.join("server_secrets.json");

        let secrets = if store_path.exists() {
            match fs::read_to_string(&store_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<PersistedSecrets>(&raw).ok())
            {
                Some(s) => {
                    tracing::info!(
                        server_id = %s.server_id,
                        fingerprint = %s.cert_fingerprint,
                        paired = s.paired_devices.len(),
                        "cert: loaded existing secrets"
                    );
                    s
                }
                None => Self::generate_and_save(&store_path, lan_ips)?,
            }
        } else {
            Self::generate_and_save(&store_path, lan_ips)?
        };

        Ok(Self {
            store_path,
            secrets: RwLock::new(secrets),
            pending: RwLock::new(None),
        })
    }

    fn generate_and_save(store_path: &PathBuf, lan_ips: &[IpAddr]) -> Result<PersistedSecrets> {
        let server_id = Uuid::new_v4().to_string();
        let (cert_pem, key_pem, cert_fingerprint) = generate_self_signed_cert(&server_id, lan_ips)?;
        tracing::info!(
            server_id = %server_id,
            fingerprint = %cert_fingerprint,
            "cert: generated self-signed cert"
        );
        let secrets = PersistedSecrets {
            server_id,
            cert_pem,
            key_pem,
            cert_fingerprint,
            paired_devices: HashMap::new(),
        };
        let json = serde_json::to_string_pretty(&secrets)?;
        fs::write(store_path, json)?;
        Ok(secrets)
    }

    fn persist_locked(&self, secrets: &PersistedSecrets) -> Result<()> {
        let json = serde_json::to_string_pretty(secrets)?;
        fs::write(&self.store_path, json)?;
        Ok(())
    }

    pub fn server_id(&self) -> String {
        self.secrets.read().server_id.clone()
    }

    pub fn cert_fingerprint(&self) -> String {
        self.secrets.read().cert_fingerprint.clone()
    }

    pub fn tls_pem(&self) -> (String, String) {
        let s = self.secrets.read();
        (s.cert_pem.clone(), s.key_pem.clone())
    }

    pub fn paired_devices(&self) -> Vec<PairedDevice> {
        let mut list: Vec<_> = self.secrets.read().paired_devices.values().cloned().collect();
        list.sort_by(|a, b| b.last_connected_unix.cmp(&a.last_connected_unix));
        list
    }

    pub fn issue_pairing(&self) -> PendingPairing {
        let mut rng = rand::thread_rng();
        let mut token_bytes = [0u8; 24];
        rng.fill(&mut token_bytes);
        let token = URL_SAFE_NO_PAD.encode(token_bytes);

        const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
        let mut code_chars = [0u8; 8];
        for b in &mut code_chars {
            *b = ALPHABET[rng.gen_range(0..ALPHABET.len())];
        }
        let short_code = format!(
            "{}-{}",
            std::str::from_utf8(&code_chars[0..4]).unwrap(),
            std::str::from_utf8(&code_chars[4..8]).unwrap()
        );

        let expires_at = Instant::now() + PAIRING_TTL;
        let expires_at_unix = now_unix() + PAIRING_TTL.as_secs();
        let pending = PendingPairing {
            token,
            short_code,
            expires_at_unix,
            expires_at,
        };
        *self.pending.write() = Some(pending.clone());
        pending
    }

    pub fn current_pairing(&self) -> Option<PendingPairing> {
        let guard = self.pending.read();
        guard
            .as_ref()
            .filter(|p| p.expires_at > Instant::now())
            .cloned()
    }

    /// Build QR payload URL containing everything needed for zero-cloud local pairing.
    pub fn build_pair_url(
        &self,
        server_name: &str,
        lan_ips: &[IpAddr],
        port: u16,
        pending: &PendingPairing,
    ) -> String {
        let hosts = lan_ips
            .iter()
            .filter(|ip| ip.is_ipv4())
            .map(|ip| ip.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let encoded_name = url_encode(server_name);
        format!(
            "opentabletlink://pair?v={}&sid={}&name={}&hosts={}&port={}&fp={}&tok={}",
            PAIR_SCHEME_VERSION,
            self.server_id(),
            encoded_name,
            hosts,
            port,
            self.cert_fingerprint(),
            pending.token
        )
    }

    /// Consume a single-use pairing token (or short code) and register the paired device.
    pub fn complete_pairing(
        &self,
        client_id: &str,
        client_name: &str,
        provided_token: &str,
    ) -> Result<PairedDevice, (&'static str, String)> {
        let mut pending_guard = self.pending.write();
        let Some(active) = pending_guard.as_ref() else {
            return Err(("NO_ACTIVE_PAIRING", "No active pairing request on PC".into()));
        };
        if active.expires_at <= Instant::now() {
            *pending_guard = None;
            return Err(("TOKEN_EXPIRED", "Pairing QR/code expired (5 min limit)".into()));
        }

        let normalized = provided_token.trim().to_uppercase();
        let token_match =
            constant_time_eq(active.token.as_bytes(), provided_token.trim().as_bytes())
                || constant_time_eq(active.short_code.as_bytes(), normalized.as_bytes());
        if !token_match {
            return Err(("TOKEN_INVALID", "Pairing token or code does not match".into()));
        }

        // Single-use token: consume immediately on match
        *pending_guard = None;
        drop(pending_guard);

        let mut secret_bytes = [0u8; 32];
        rand::thread_rng().fill(&mut secret_bytes);
        let shared_secret = URL_SAFE_NO_PAD.encode(secret_bytes);
        let ts = now_unix();

        let device = PairedDevice {
            client_id: client_id.to_string(),
            client_name: if client_name.trim().is_empty() {
                "Android Tablet".to_string()
            } else {
                client_name.trim().to_string()
            },
            shared_secret,
            paired_at_unix: ts,
            last_connected_unix: ts,
        };

        let mut secrets = self.secrets.write();
        secrets
            .paired_devices
            .insert(device.client_id.clone(), device.clone());
        let _ = self.persist_locked(&secrets);

        tracing::info!(
            client_id = %device.client_id,
            client_name = %device.client_name,
            "pair: committed locally"
        );
        Ok(device)
    }

    pub fn remove_paired_device(&self, client_id: &str) -> bool {
        let mut secrets = self.secrets.write();
        let removed = secrets.paired_devices.remove(client_id).is_some();
        if removed {
            let _ = self.persist_locked(&secrets);
        }
        removed
    }

    pub fn reset_all(&self, lan_ips: &[IpAddr]) -> Result<()> {
        let fresh = Self::generate_and_save(&self.store_path, lan_ips)?;
        *self.secrets.write() = fresh;
        *self.pending.write() = None;
        Ok(())
    }

    pub fn touch_client_connected(&self, client_id: &str) {
        let mut secrets = self.secrets.write();
        if let Some(dev) = secrets.paired_devices.get_mut(client_id) {
            dev.last_connected_unix = now_unix();
            let _ = self.persist_locked(&secrets);
        }
    }

    /// Verify HMAC-SHA256 request proof from gRPC metadata headers:
    /// x-vt-auth-version, x-vt-client-id, x-vt-server-id, x-vt-connection-id, x-vt-proof
    pub fn verify_hmac_headers(
        &self,
        auth_version: &str,
        client_id: &str,
        server_id: &str,
        connection_id: &str,
        proof_b64: &str,
    ) -> Result<(), String> {
        if auth_version != AUTH_VERSION {
            return Err(format!("Unsupported auth version: {auth_version}"));
        }
        let secrets = self.secrets.read();
        if server_id != secrets.server_id {
            return Err("Server ID mismatch".into());
        }
        let Some(device) = secrets.paired_devices.get(client_id) else {
            return Err("Client is not paired".into());
        };
        let key_bytes = URL_SAFE_NO_PAD
            .decode(&device.shared_secret)
            .map_err(|_| "Corrupted shared secret".to_string())?;

        let expected = compute_hmac_proof(&key_bytes, auth_version, client_id, server_id, connection_id);
        if constant_time_eq(expected.as_bytes(), proof_b64.as_bytes()) {
            Ok(())
        } else {
            Err("Invalid HMAC proof".into())
        }
    }
}

pub fn compute_hmac_proof(
    shared_secret: &[u8],
    auth_version: &str,
    client_id: &str,
    server_id: &str,
    connection_id: &str,
) -> String {
    let mut mac = HmacSha256::new_from_slice(shared_secret).expect("HMAC accepts any key length");
    let payload = format!("{auth_version}|{client_id}|{server_id}|{connection_id}");
    mac.update(payload.as_bytes());
    let result = mac.finalize().into_bytes();
    URL_SAFE_NO_PAD.encode(result)
}

fn generate_self_signed_cert(
    server_id: &str,
    lan_ips: &[IpAddr],
) -> Result<(String, String, String)> {
    let mut params = CertificateParams::new(vec!["localhost".to_string()])?;
    params
        .distinguished_name
        .push(DnType::CommonName, format!("OpenTabletLink-{server_id}"));
    params
        .distinguished_name
        .push(DnType::OrganizationName, "OpenTabletLink");

    params
        .subject_alt_names
        .push(SanType::IpAddress(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)));
    params
        .subject_alt_names
        .push(SanType::IpAddress(IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)));
    for ip in lan_ips {
        params.subject_alt_names.push(SanType::IpAddress(*ip));
    }

    let key_pair = KeyPair::generate()?;
    let cert = params.self_signed(&key_pair)?;
    let der = cert.der();
    let digest = Sha256::digest(der.as_ref());
    let fingerprint = URL_SAFE_NO_PAD.encode(digest);

    Ok((cert.pem(), key_pair.serialize_pem(), fingerprint))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_proof_roundtrip() {
        let key = b"0123456789abcdef0123456789abcdef";
        let proof = compute_hmac_proof(key, "1", "client-a", "server-b", "conn-1");
        let proof2 = compute_hmac_proof(key, "1", "client-a", "server-b", "conn-1");
        let wrong = compute_hmac_proof(key, "1", "client-a", "server-b", "conn-2");
        assert_eq!(proof, proof2);
        assert_ne!(proof, wrong);
    }

    #[test]
    fn cert_generation_produces_fingerprint() {
        let (cert_pem, key_pem, fp) =
            generate_self_signed_cert("test-server", &[IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 10))])
                .unwrap();
        assert!(cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(key_pem.contains("BEGIN PRIVATE KEY"));
        assert_eq!(fp.len(), 43); // 32 bytes base64url unpadded
    }
}
