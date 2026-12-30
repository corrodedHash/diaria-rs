use std::io::Read;

use thiserror::Error;
use zeroize::Zeroizing;

pub type SymmetricKey = [u8; 32];

#[derive(Debug, Error)]
pub enum PayloadError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("UTF-8 error: {0}")]
    Utf8(#[from] std::str::Utf8Error),
}

pub fn encode(plaintext: &str) -> Result<Zeroizing<Vec<u8>>, PayloadError> {
    let compress_reader = brotli::CompressorReader::new(plaintext.as_bytes(), 4096, 11, 22);
    let mut compressed = Zeroizing::new(Vec::new());
    std::io::BufReader::new(compress_reader).read_to_end(&mut compressed)?;
    Ok(compressed)
}

pub fn decode(compressed: &[u8]) -> Result<Zeroizing<String>, PayloadError> {
    let mut decoder = brotli::Decompressor::new(compressed, 4096);
    let mut decompressed = Zeroizing::new(Vec::new());
    decoder.read_to_end(&mut decompressed)?;
    let text = std::str::from_utf8(&decompressed)?;
    Ok(Zeroizing::new(text.to_owned()))
}
