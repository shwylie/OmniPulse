// Text sealed with a short code (a plugin's OmniPulse.seal): AES-GCM, with a key made from the code. The code's
// stretched first, so text that's been caught on the way isn't tried against every code quickly. Only someone
// who has the code opens it.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use rand::Rng;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The key from a code: `salt` + the code hashed, then hashed again 200,000 times
pub fn key_of(code: &str, salt: &str) -> [u8; 32] {
    let mut h: [u8; 32] = Sha256::digest(format!("{salt}{code}").as_bytes()).into();
    for _ in 0..200_000 {
        h = Sha256::digest(h).into();
    }
    h
}

/// Sealed, as JSON text: { v, nonce, data }
pub fn seal(plain: &[u8], code: &str, salt: &str) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(&key_of(code, salt)).map_err(|e| e.to_string())?;
    let nonce_bytes: [u8; 12] = rand::thread_rng().gen();
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce_bytes), plain).map_err(|_| "couldn't seal it".to_string())?;
    let b = base64::engine::general_purpose::STANDARD;
    Ok(json!({ "v": 1, "nonce": b.encode(nonce_bytes), "data": b.encode(sealed) }).to_string())
}

/// Opened with the same code and salt
pub fn open(sealed: &str, code: &str, salt: &str) -> Result<Vec<u8>, String> {
    let bad = || "That wasn't sealed text.".to_string();
    let v: Value = serde_json::from_str(sealed).map_err(|_| bad())?;
    let b = base64::engine::general_purpose::STANDARD;
    let nonce = b.decode(v["nonce"].as_str().unwrap_or("")).map_err(|_| bad())?;
    let data = b.decode(v["data"].as_str().unwrap_or("")).map_err(|_| bad())?;
    if nonce.len() != 12 {
        return Err(bad());
    }
    let cipher = Aes256Gcm::new_from_slice(&key_of(code, salt)).map_err(|e| e.to_string())?;
    cipher.decrypt(Nonce::from_slice(&nonce), data.as_ref()).map_err(|_| "The code didn't match.".to_string())
}

/// What a file locked with a password starts with
pub const LOCKED: &[u8] = b"OMNIPULSE-LOCKED-1\n";

/// Bytes locked with a password, as a file's: LOCKED, a random salt (16 bytes), the nonce (12), then the sealed bytes
pub fn lock(plain: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let salt: [u8; 16] = rand::thread_rng().gen();
    let nonce: [u8; 12] = rand::thread_rng().gen();
    let cipher = Aes256Gcm::new_from_slice(&key_of(password, &hex(&salt))).map_err(|e| e.to_string())?;
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), plain).map_err(|_| "couldn't lock it".to_string())?;
    let mut out = Vec::with_capacity(LOCKED.len() + 28 + sealed.len());
    out.extend_from_slice(LOCKED);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Whether these bytes are a locked file
pub fn is_locked(bytes: &[u8]) -> bool {
    bytes.starts_with(LOCKED)
}

/// A locked file opened with its password
pub fn unlock(bytes: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let rest = bytes.strip_prefix(LOCKED).ok_or("That isn't locked.")?;
    if rest.len() < 28 + 16 {
        return Err("That file is damaged.".into());
    }
    let (salt, rest) = rest.split_at(16);
    let (nonce, data) = rest.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(&key_of(password, &hex(salt))).map_err(|e| e.to_string())?;
    cipher.decrypt(Nonce::from_slice(nonce), data).map_err(|_| "That password is wrong.".to_string())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<String>() + ":"
}

/// Random text of `len` characters from `chars` (a code to show)
pub fn random_text(len: usize, chars: &str) -> String {
    let c: Vec<char> = chars.chars().collect();
    if c.is_empty() {
        return String::new();
    }
    let mut r = rand::thread_rng();
    (0..len.min(256)).map(|_| c[r.gen_range(0..c.len())]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_opens_with_the_code_only() {
        let s = seal(b"hello", "ABCDEFGH", "salt:").unwrap();
        assert_eq!(open(&s, "ABCDEFGH", "salt:").unwrap(), b"hello");
        assert_eq!(open(&s, "ABCDEFGJ", "salt:").err().as_deref(), Some("The code didn't match."));
        assert!(open(&s, "ABCDEFGH", "other:").is_err());
        let l = lock(b"the whole setup", "correct horse").unwrap();
        assert!(is_locked(&l) && !l.windows(5).any(|w| w == b"whole"));
        assert_eq!(unlock(&l, "correct horse").unwrap(), b"the whole setup");
        assert_eq!(unlock(&l, "wrong horse").err().as_deref(), Some("That password is wrong."));
        assert_ne!(lock(b"x", "p").unwrap(), lock(b"x", "p").unwrap());
        let t = random_text(8, "AB");
        assert_eq!(t.len(), 8);
        assert!(t.chars().all(|c| c == 'A' || c == 'B'));
    }
}
