use std::path::PathBuf;

use chacha20poly1305::{ChaCha20Poly1305, aead::Aead};
use hkdf::Hkdf;
use hmac::KeyInit;
use sha2::Sha256;
use thiserror::Error;

pub struct Storage {
    pub tmp_dir: PathBuf,
    pub finish_dir: PathBuf,
}

pub async fn get_derived_key(salt: &[u8]) -> [u8; 32] {
    let ikm = std::env::var("INITIAL_MASTER_KEY")
        .expect("add the master key in the env")
        .into_bytes();
    let hk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut okm = [0u8; 32];
    hk.expand(b"chunk_data", &mut okm)
        .expect("32 is a valid length for Sha256 to output");
    okm
}

#[derive(Debug, Error)]
pub enum UtilsError {
    #[error("invalid chunk length")]
    InvalidChunkLength,
    #[error("chacha20 error")]
    ChaCha20Error,
}

const NONCE_LEN: usize = 12;

pub async fn decrypt(key: &[u8; 32], encrypted_chunk: &[u8]) -> Result<Vec<u8>, UtilsError> {
    let Some((nonce_bytes, ciphertext)) = encrypted_chunk.split_first_chunk::<NONCE_LEN>() else {
        return Err(UtilsError::InvalidChunkLength);
    };

    let cipher = ChaCha20Poly1305::new(key.into());
    let plaintext = cipher
        .decrypt(nonce_bytes.into(), ciphertext)
        .map_err(|_| UtilsError::ChaCha20Error)?;

    Ok(plaintext)
}
