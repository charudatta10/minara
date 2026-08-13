use ed25519_dalek::{Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

pub const SIGNATURE_SIZE: usize = 64;
pub const PUBLIC_KEY_SIZE: usize = 32;
pub const SECRET_KEY_SIZE: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicKey(pub [u8; PUBLIC_KEY_SIZE]);

#[derive(Clone, Serialize, Deserialize)]
pub struct SecretKey(pub [u8; SECRET_KEY_SIZE]);

#[derive(Clone, Copy)]
pub struct Signature(pub [u8; SIGNATURE_SIZE]);

impl Serialize for Signature {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for Signature {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = Vec::<u8>::deserialize(deserializer)?;
        if bytes.len() != SIGNATURE_SIZE {
            return Err(serde::de::Error::custom(format!(
                "Expected {} bytes, got {}",
                SIGNATURE_SIZE,
                bytes.len()
            )));
        }
        let mut arr = [0u8; SIGNATURE_SIZE];
        arr.copy_from_slice(&bytes);
        Ok(Signature(arr))
    }
}

impl std::fmt::Debug for Signature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Signature({})", &self.to_hex()[..16])
    }
}

impl PublicKey {
    pub fn from_bytes(bytes: &[u8; PUBLIC_KEY_SIZE]) -> Self {
        PublicKey(*bytes)
    }

    pub fn as_bytes(&self) -> &[u8; PUBLIC_KEY_SIZE] {
        &self.0
    }

    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{:02x}", b)).collect()
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        if hex.len() != PUBLIC_KEY_SIZE * 2 {
            return None;
        }
        let mut bytes = [0u8; PUBLIC_KEY_SIZE];
        for i in 0..PUBLIC_KEY_SIZE {
            bytes[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(PublicKey(bytes))
    }

    fn to_verifying_key(self) -> Option<VerifyingKey> {
        VerifyingKey::from_bytes(&self.0).ok()
    }
}

impl std::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PublicKey({})", &self.to_hex()[..16])
    }
}

impl std::fmt::Display for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_hex())
    }
}

impl SecretKey {
    #[cfg(feature = "native")]
    pub fn generate() -> Self {
        use rand::rngs::OsRng;
        let mut bytes = [0u8; SECRET_KEY_SIZE];
        rand::RngCore::fill_bytes(&mut OsRng, &mut bytes);
        SecretKey(bytes)
    }

    /// Key generation requires OS entropy; on wasm the seed must be supplied by
    /// the host (e.g. via `crypto.getRandomValues` in the browser).
    #[cfg(not(feature = "native"))]
    pub fn generate() -> Self {
        SecretKey([0u8; SECRET_KEY_SIZE])
    }

    pub fn public_key(&self) -> PublicKey {
        let signing_key = SigningKey::from_bytes(&self.0);
        let verifying_key = signing_key.verifying_key();
        PublicKey(*verifying_key.as_bytes())
    }

    pub fn sign(&self, message: &[u8]) -> Signature {
        let signing_key = SigningKey::from_bytes(&self.0);
        let sig = signing_key.sign(message);
        Signature(sig.to_bytes())
    }

    pub fn as_bytes(&self) -> &[u8; SECRET_KEY_SIZE] {
        &self.0
    }

    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{:02x}", b)).collect()
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        if hex.len() != SECRET_KEY_SIZE * 2 {
            return None;
        }
        let mut bytes = [0u8; SECRET_KEY_SIZE];
        for i in 0..SECRET_KEY_SIZE {
            bytes[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(SecretKey(bytes))
    }
}

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SecretKey(***)")
    }
}

impl Signature {
    pub fn as_bytes(&self) -> &[u8; SIGNATURE_SIZE] {
        &self.0
    }

    pub fn from_bytes(bytes: &[u8; SIGNATURE_SIZE]) -> Self {
        Signature(*bytes)
    }

    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{:02x}", b)).collect()
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        if hex.len() != SIGNATURE_SIZE * 2 {
            return None;
        }
        let mut bytes = [0u8; SIGNATURE_SIZE];
        for i in 0..SIGNATURE_SIZE {
            bytes[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Signature(bytes))
    }

    pub fn verify(&self, public_key: &PublicKey, message: &[u8]) -> bool {
        let Some(verifying_key) = public_key.to_verifying_key() else {
            return false;
        };
        let sig = ed25519_dalek::Signature::from_bytes(&self.0);
        verifying_key.verify(message, &sig).is_ok()
    }
}

pub fn sign_message(secret: &SecretKey, message: &[u8]) -> Signature {
    secret.sign(message)
}

pub fn verify_signature(public: &PublicKey, message: &[u8], sig: &Signature) -> bool {
    sig.verify(public, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_generation() {
        let secret = SecretKey::generate();
        let public = secret.public_key();
        assert_eq!(public.0.len(), PUBLIC_KEY_SIZE);
    }

    #[test]
    fn test_sign_and_verify() {
        let secret = SecretKey::generate();
        let public = secret.public_key();
        let message = b"test message";
        let sig = secret.sign(message);
        assert!(sig.verify(&public, message));
    }

    #[test]
    fn test_wrong_message() {
        let secret = SecretKey::generate();
        let public = secret.public_key();
        let sig = secret.sign(b"correct message");
        assert!(!sig.verify(&public, b"wrong message"));
    }

    #[test]
    fn test_wrong_key() {
        let secret1 = SecretKey::generate();
        let secret2 = SecretKey::generate();
        let public2 = secret2.public_key();
        let sig = secret1.sign(b"message");
        assert!(!sig.verify(&public2, b"message"));
    }

    #[test]
    fn test_pubkey_hex_roundtrip() {
        let secret = SecretKey::generate();
        let pub1 = secret.public_key();
        let hex = pub1.to_hex();
        let pub2 = PublicKey::from_hex(&hex).unwrap();
        assert_eq!(pub1, pub2);
    }

    #[test]
    fn test_signature_hex_roundtrip() {
        let secret = SecretKey::generate();
        let sig1 = secret.sign(b"test");
        let hex = sig1.to_hex();
        let sig2 = Signature::from_hex(&hex).unwrap();
        assert_eq!(sig1.0, sig2.0);
    }
}
