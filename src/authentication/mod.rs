//! Authentication module (M2).
//! Login flow, encryption handshake (RSA key exchange → AES-CFB8), compression (zlib).

use crate::error::{CryptoError, EngineError, Result};
use aes::Aes128;
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};
use rsa::{Pkcs1v15Encrypt, PrivateKey as RsaPrivateKey, PublicKey as RsaPublicKey};
use spki::EncodePublicKey;
use sha1::{Digest, Sha1};
use tracing::{info, warn};

/// Verifizierungs-Token für die RSA-Verschlüsselung (Minecraft-Standard).
pub type VerifyToken = [u8; 4];

/// Shared Secret für AES-Verschlüsselung (16 Byte).
pub type SharedSecret = [u8; 16];

/// Ergebnis des Verschlüsselungs-Handshakes.
#[derive(Debug, Clone)]
pub struct EncryptionResult {
    pub shared_secret: SharedSecret,
    pub verify_token: VerifyToken,
}

/// Verwaltet den RSA-Schlüssel und den Verschlüsselungs-Zustand einer Verbindung.
pub struct Authenticator {
    private_key: RsaPrivateKey,
    public_key: RsaPublicKey,
}

impl Authenticator {
    pub fn new() -> Result<Self> {
        let mut seed = [0u8; 32];
        rand::rng().fill_bytes(&mut seed);
        let mut rng = ChaCha20Rng::from_seed(seed);
        let bits = 1024; // Minecraft-Standard
        let private_key = RsaPrivateKey::new(&mut rng, bits)
            .map_err(|e| CryptoError::Rsa(e.to_string()))?;
        let public_key = RsaPublicKey::from(&private_key);
        info!("RSA key pair generated ({} bits)", bits);
        Ok(Self {
            private_key,
            public_key,
        })
    }

    pub fn public_key_der(&self) -> Vec<u8> {
        self.public_key
        .to_public_key_der()
        .ok()
        .map(|d| d.as_bytes().to_vec())
        .unwrap_or_default()
    }

    /// Entschlüsselt den Shared Secret und Verify Token vom Client.
    /// Validiert den Verify Token gegen den erwarteten Wert.
    pub fn decrypt_shared_secret(
        &self,
        encrypted_shared_secret: &[u8],
        encrypted_verify_token: &[u8],
        expected_token: &VerifyToken,
    ) -> Result<SharedSecret> {
        let shared_secret = self
            .private_key
            .decrypt(Pkcs1v15Encrypt, encrypted_shared_secret)
            .map_err(|e| CryptoError::Rsa(e.to_string()))?;

        if shared_secret.len() != 16 {
            return Err(CryptoError::InvalidSharedSecretLength.into());
        }

        let verify_token = self
            .private_key
            .decrypt(Pkcs1v15Encrypt, encrypted_verify_token)
            .map_err(|e| CryptoError::Rsa(e.to_string()))?;

        if verify_token.as_slice() != expected_token {
            warn!("Verify token mismatch");
            return Err(EngineError::Internal("verify token mismatch".to_string()));
        }

        let mut ss = [0u8; 16];
        ss.copy_from_slice(&shared_secret);
        Ok(ss)
    }

    pub fn generate_verify_token() -> VerifyToken {
        let mut token = [0u8; 4];
        rand::rng().fill_bytes(&mut token);
        token
    }

    pub fn public_key(&self) -> &RsaPublicKey {
        &self.public_key
    }
}

impl Default for Authenticator {
    fn default() -> Self {
        Self::new().expect("RSA key generation failed")
    }
}

/// AES-CFB8 Verschlüsselung für Minecraft-Pakete.
pub struct AesEncryption {
    encrypt_cipher: AesCfb8,
    decrypt_cipher: AesCfb8,
}

impl AesEncryption {
    pub fn new(shared_secret: &SharedSecret) -> Self {
        Self {
            encrypt_cipher: AesCfb8::new(shared_secret),
            decrypt_cipher: AesCfb8::new(shared_secret),
        }
    }

    pub fn encrypt(&mut self, data: &mut [u8]) {
        self.encrypt_cipher.encrypt(data);
    }

    pub fn decrypt(&mut self, data: &mut [u8]) {
        self.decrypt_cipher.decrypt(data);
    }
}

struct AesCfb8 {
    cipher: Aes128,
    feedback: [u8; 16],
}

impl AesCfb8 {
    fn new(shared_secret: &SharedSecret) -> Self {
        Self::with_key_iv(shared_secret, shared_secret)
    }

    fn with_key_iv(key: &SharedSecret, iv: &SharedSecret) -> Self {
        Self {
            cipher: Aes128::new_from_slice(key).expect("AES-128 key must be 16 bytes"),
            feedback: *iv,
        }
    }

    fn encrypt(&mut self, data: &mut [u8]) {
        for byte in data {
            let mut block = aes::Block::default();
            block.copy_from_slice(&self.feedback);
            self.cipher.encrypt_block(&mut block);

            let ciphertext = *byte ^ block[0];
            self.feedback.copy_within(1.., 0);
            self.feedback[15] = ciphertext;
            *byte = ciphertext;
        }
    }

    fn decrypt(&mut self, data: &mut [u8]) {
        for byte in data {
            let ciphertext = *byte;
            let mut block = aes::Block::default();
            block.copy_from_slice(&self.feedback);
            self.cipher.encrypt_block(&mut block);

            self.feedback.copy_within(1.., 0);
            self.feedback[15] = ciphertext;
            *byte ^= block[0];
        }
    }
}


/// Server-ID Hash für die Mojang-Authentifizierung (Minecraft-Format).
///
/// Berechnet SHA1(server_id || shared_secret || public_key_der) und gibt das
/// Ergebnis als signierte Hex-Zahl im Minecraft-Format zurück (Java
/// BigInteger-Semantik: Betrag als Hex, bei negativem Wert mit "-" praefixiert).
pub fn compute_server_id_hash(
    server_id: &str,
    shared_secret: &[u8],
    public_key: &[u8],
) -> String {
    let mut hasher = Sha1::new();
    hasher.update(server_id.as_bytes());
    hasher.update(shared_secret);
    hasher.update(public_key);
    let digest = hasher.finalize(); // 20 Byte
    to_signed_hex(&digest)
}

/// Wandelt einen SHA1-Digest (20 Byte, Big-Endian, Vorzeichen-komplement) in
/// die Minecraft-Server-ID-Hex-Darstellung um (entspricht
/// `new BigInteger(digest).toString(16)` in Java).
fn to_signed_hex(digest: &[u8]) -> String {
    if digest.iter().all(|&b| b == 0) {
        return "0".to_string();
    }

    let negative = digest[0] & 0x80 != 0;
    let magnitude = if negative {
        // Betrag = Zweierkomplement-Negation der Digest-Bytes.
        let mut mag: Vec<u8> = digest.iter().map(|b| !b).collect();
        let mut carry: u16 = 1;
        for b in mag.iter_mut().rev() {
            let sum = (*b as u16) + carry;
            *b = sum as u8;
            carry = sum >> 8;
            if carry == 0 {
                break;
            }
        }
        mag
    } else {
        digest.to_vec()
    };

    let trimmed: String = magnitude
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>()
        .trim_start_matches('0')
        .to_string();
    let hex = if trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed
    };
    if negative {
        format!("-{}", hex)
    } else {
        hex
    }
}

/// Zlib-Kompressions-Schwelle (Minecraft-Standard: 256 Bytes).
pub const COMPRESSION_THRESHOLD: i32 = 256;

/// Antwort des Mojang Session-Servers (hasJoined).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct MojangProfile {
    pub id: String,
    pub name: String,
    pub properties: Vec<MojangProperty>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct MojangProperty {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub signature: Option<String>,
}

/// Fragt den Mojang Session-Server ab, ob der Spieler mit dem gegebenen
/// Server-ID-Hash angemeldet ist. Gibt bei HTTP 200 das Profil zurueck.
pub async fn fetch_mojang_profile(
    username: &str,
    server_id_hash: &str,
) -> Result<MojangProfile> {
    let url = format!(
        "https://sessionserver.mojang.com/session/minecraft/hasJoined?username={}&serverId={}",
        username, server_id_hash
    );
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| EngineError::Internal(format!("reqwest client: {}", e)))?;

    let response = client.get(&url).send().await
        .map_err(|e| EngineError::Internal(format!("session request failed: {}", e)))?;

    let status = response.status();
    if status.is_success() {
        let profile: MojangProfile = response.json().await
            .map_err(|e| EngineError::Internal(format!("session response parse failed: {}", e)))?;
        Ok(profile)
    } else {
        warn!(
            "Mojang hasJoined fehlgeschlagen für {}: HTTP {} (204 = nicht bestaetigt)",
            username, status
        );
        Err(EngineError::Internal(format!(
            "session server returned {} for user {}",
            status, username
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encryption_roundtrip() {
        let token = Authenticator::generate_verify_token();
        let auth = Authenticator::new().unwrap();
        let public_key_der = auth.public_key_der();

        // Öffentlicher Schlüssel für Client-Verschlüsselung laden
        let client_rsa =
            <RsaPublicKey as spki::DecodePublicKey>::from_public_key_der(&public_key_der)
                .expect("public key from der");

        // Erstelle verschlüsselten Shared Secret und Token (simuliert Client)
        let shared_secret = [1u8; 16];
        let mut rng_enc = ChaCha20Rng::from_seed([1u8; 32]);
        let enc_ss = client_rsa
            .encrypt(&mut rng_enc, Pkcs1v15Encrypt, &shared_secret[..])
            .expect("public encrypt shared secret");

        let mut rng_enc2 = ChaCha20Rng::from_seed([2u8; 32]);
        let enc_token = client_rsa
            .encrypt(&mut rng_enc2, Pkcs1v15Encrypt, &token[..])
            .expect("public encrypt verify token");

        let decrypted = auth
            .decrypt_shared_secret(&enc_ss, &enc_token, &token)
            .unwrap();
        assert_eq!(decrypted, shared_secret);
    }

    #[test]
    fn test_aes_cfb8_roundtrip() {
        let shared_secret = [42u8; 16];
        let mut enc = AesEncryption::new(&shared_secret);
        let mut dec = AesEncryption::new(&shared_secret);

        let mut first_part = b"Hello ".to_vec();
        let mut second_part = b"Minecraft!".to_vec();

        enc.encrypt(&mut first_part);
        enc.encrypt(&mut second_part);
        assert_ne!(first_part, b"Hello ");
        assert_ne!(second_part, b"Minecraft!");

        dec.decrypt(&mut first_part);
        dec.decrypt(&mut second_part);
        assert_eq!(first_part, b"Hello ");
        assert_eq!(second_part, b"Minecraft!");
    }

    #[test]
    fn test_aes_cfb8_vector() {
        let key = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09,
            0xcf, 0x4f, 0x3c,
        ];
        let iv = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c,
            0x0d, 0x0e, 0x0f,
        ];
        let mut data = [
            0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73,
            0x93, 0x17, 0x2a,
        ];
        let expected = [
            0x3b, 0x79, 0x42, 0x4c, 0x9c, 0x0d, 0xd4, 0x36, 0xba, 0xce, 0x9e, 0x0e, 0xd4,
            0x58, 0x6a, 0x4f,
        ];

        AesCfb8::with_key_iv(&key, &iv).encrypt(&mut data);
        assert_eq!(data, expected);
    }

    #[test]
    fn test_server_id_hash() {
        // Leerer Shared Secret und leerer oeffentlicher Schlüssel -> Hash ist
        // reines SHA1(server_id). Bekannte Minecraft-Testwerte.
        let shared_secret: &[u8] = b"";
        let public_key: &[u8] = b"";

        let notch = compute_server_id_hash("Notch", shared_secret, public_key);
        assert_eq!(notch, "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48");

        let jeb = compute_server_id_hash("jeb_", shared_secret, public_key);
        assert_eq!(jeb, "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1");

        // Leere server_id bleibt deterministisch und nicht-leer.
        let empty = compute_server_id_hash("", shared_secret, public_key);
        assert!(!empty.is_empty());
    }

    #[test]
    fn test_to_signed_hex_strips_leading_zero_chars() {
        // Java BigInteger.toString(16) entfernt fuehrende Nullen als ZEICHEN,
        // nicht nur als ganze Null-Bytes. Ein fuehrendes 0x00-Byte gefolgt von
        // 0x0A muss zu "a" plus die restlichen Stellen werden (nicht "0a").
        let digest: [u8; 20] = [
            0x00, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(
            to_signed_hex(&digest),
            "a000000000000000000000000000000000000"
        );

        // Mehrere fuehrende Null-Bytes werden alle als Zeichen entfernt.
        let digest2: [u8; 20] = [
            0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(
            to_signed_hex(&digest2),
            "ff00000000000000000000000000000000"
        );

        // Wert 0 bleibt "0".
        let zero: [u8; 20] = [0; 20];
        assert_eq!(to_signed_hex(&zero), "0");
    }
}
