use argon2::{
    Argon2,
    password_hash::{PasswordHasher, SaltString},
};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, Generate, KeyInit},
};
use thiserror::Error;
use zeroize::Zeroizing;

#[allow(
    clippy::disallowed_methods,
    reason = "crypto module owns randomness for key material generation"
)]
pub fn generate_random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    rand::fill(&mut bytes);
    bytes
}

/// Derives a 32-byte symmetric key from a password and salt using Argon2.
///
/// # Panics
///
/// Panics if the underlying Argon2 library encounters an error (in practice,
/// in-memory hashing with valid parameters is infallible).
#[allow(
    clippy::expect_used,
    reason = "in-memory Argon2 hashing with valid parameters is infallible"
)]
pub fn derive_key_from_password(password: &str, salt: &[u8; 32]) -> Zeroizing<[u8; 32]> {
    let argon2 = Argon2::default();
    let salt_string = SaltString::encode_b64(salt).expect("Failed to encode salt");

    let password_hash = argon2
        .hash_password(password.as_bytes(), &salt_string)
        .expect("Failed to hash password");

    // Use the raw Argon2 hash *output* — the actual derived key material, which
    // depends on the password. (Reading bytes off the PHC *string* instead would
    // capture only its parameter/salt prefix, making the key independent of the
    // password.) The default Argon2 output is exactly 32 bytes.
    let hash = password_hash
        .hash
        .expect("Argon2 password hash always carries an output");
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(hash.as_bytes());
    key
}

#[derive(Debug, Error)]
pub enum PrivateKeyError {
    #[error("invalid encrypted private key")]
    Malformed,
    #[error("failed to decrypt the private key (wrong password?)")]
    Decryption,
    #[error("failed to initialise cipher")]
    CipherInit,
}

/// The password-encrypted private key as stored on disk: `salt || nonce || ciphertext`.
pub struct CipherPrivateKey {
    pub salt: [u8; 32],
    pub nonce: XNonce,
    pub ciphertext: Vec<u8>,
}

impl CipherPrivateKey {
    pub fn serialize(&self) -> Vec<u8> {
        let mut result = Vec::with_capacity(32 + 24 + self.ciphertext.len());
        result.extend_from_slice(&self.salt);
        result.extend_from_slice(&self.nonce);
        result.extend_from_slice(&self.ciphertext);
        result
    }
}

impl TryFrom<&[u8]> for CipherPrivateKey {
    type Error = PrivateKeyError;

    fn try_from(data: &[u8]) -> Result<Self, Self::Error> {
        let salt = data.get(..32).ok_or(PrivateKeyError::Malformed)?;
        let nonce_bytes = data.get(32..56).ok_or(PrivateKeyError::Malformed)?;
        let ciphertext = data.get(56..).ok_or(PrivateKeyError::Malformed)?;
        let mut salt_array = [0u8; 32];
        salt_array.copy_from_slice(salt);
        let mut nonce_array = [0u8; 24];
        nonce_array.copy_from_slice(nonce_bytes);
        Ok(Self {
            salt: salt_array,
            nonce: XNonce::from(nonce_array),
            ciphertext: ciphertext.to_vec(),
        })
    }
}

#[allow(
    clippy::expect_used,
    reason = "AEAD cipher construction and encryption are infallible for valid key and nonce sizes"
)]
pub fn encrypt_private_key(password: &str, private_key: &[u8]) -> CipherPrivateKey {
    let salt = generate_random_bytes::<32>();
    let encryption_key = derive_key_from_password(password, &salt);
    let cipher =
        XChaCha20Poly1305::new_from_slice(&*encryption_key).expect("Failed to create cipher");
    let nonce = XNonce::generate();
    let ciphertext = cipher
        .encrypt(&nonce, private_key)
        .expect("Failed to encrypt private key");
    CipherPrivateKey {
        salt,
        nonce,
        ciphertext,
    }
}

pub fn decrypt_private_key(
    password: &str,
    data: &[u8],
) -> Result<Zeroizing<Vec<u8>>, PrivateKeyError> {
    let cipher_key = CipherPrivateKey::try_from(data)?;
    let encryption_key = derive_key_from_password(password, &cipher_key.salt);
    let cipher = XChaCha20Poly1305::new_from_slice(&*encryption_key)
        .map_err(|_| PrivateKeyError::CipherInit)?;
    let decrypted = cipher
        .decrypt(&cipher_key.nonce, cipher_key.ciphertext.as_slice())
        .map_err(|_| PrivateKeyError::Decryption)?;
    Ok(Zeroizing::new(decrypted))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]

    use super::*;

    #[test]
    fn private_key_round_trips() {
        let encrypted = encrypt_private_key("pw", b"secret key material");
        let decrypted = decrypt_private_key("pw", &encrypted.serialize()).expect("decrypt");
        assert_eq!(decrypted.as_slice(), b"secret key material");
    }

    #[test]
    fn truncated_private_key_is_an_error() {
        let err = decrypt_private_key("pw", &[0u8; 16]).expect_err("truncated key rejected");
        assert!(matches!(err, PrivateKeyError::Malformed));
    }

    #[test]
    fn wrong_password_is_a_decryption_error() {
        let encrypted = encrypt_private_key("pw", b"secret key material");
        let err = decrypt_private_key("wrong", &encrypted.serialize())
            .expect_err("wrong password rejected");
        assert!(matches!(err, PrivateKeyError::Decryption));
    }
}
