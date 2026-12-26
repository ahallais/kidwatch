//! Request/response encryption used by the 360 Kids Watch app.
//!
//! Mirrors `r5.h#j/k/l`, `cd.a#c`, `cg.b#c` and `zg.a0#w` of Safety Watch 3.3.4
//! (see `re/NOTES.md`). AES-CBC/PKCS7 with a 32-byte key (the ASCII of an md5 hex
//! string, i.e. AES-256) and a 16-byte IV (16 ASCII hex chars).

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use base64::{engine::general_purpose::STANDARD, Engine};
use md5::{Digest, Md5};

type Enc = cbc::Encryptor<aes::Aes256>;
type Dec = cbc::Decryptor<aes::Aes256>;

/// Extra element mixed into the key for the captcha / email-code endpoints.
pub const CAPTCHA_SALT: &str = "e1da8daa1a256165e30118ea144f6795";

/// Lowercase hex md5 of a UTF-8 string (`com.bumptech.glide.d.t`).
pub fn md5_hex(s: &str) -> String {
    let d = Md5::digest(s.as_bytes());
    let mut out = String::with_capacity(32);
    for b in d {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Sort lexicographically, then concatenate (`f5.a.c`).
fn cat(mut parts: Vec<String>) -> String {
    parts.sort();
    parts.concat()
}

/// Credentials returned by login that take part in key derivation.
#[derive(Clone, Debug)]
pub struct Creds<'a> {
    pub token: &'a str,
    pub secret: &'a str,
    pub qid: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub key: String,
    pub iv: String,
}

/// Derive the per-request AES key and IV.
///
/// * `seed`: the request's `seed` param (md5 hex of random data)
/// * `ts`: the request's `ts` param (ms, as sent)
/// * `id`: `md5(devid)`, the request's `id` param
/// * `creds`: `Some` once logged in (with a non-empty token)
/// * `salted`: true for the `loginV2/captcha`-family endpoints
pub fn derive_keys(seed: &str, ts: &str, id: &str, creds: Option<&Creds>, salted: bool) -> Keys {
    let md5_ts = md5_hex(ts);
    match creds.filter(|c| !c.token.is_empty()) {
        Some(c) => Keys {
            key: md5_hex(&cat(vec![
                seed.to_string(),
                c.token.to_string(),
                c.secret.to_string(),
                md5_hex(c.qid),
                md5_ts.clone(),
            ])),
            iv: md5_hex(&cat(vec![md5_hex(seed), md5_hex(c.secret), md5_hex(c.qid), md5_ts]))[9..25]
                .to_string(),
        },
        None => {
            let mut k = vec![seed.to_string(), md5_hex(&id[9..25]), md5_ts.clone()];
            let mut v = vec![md5_hex(seed), md5_hex(&id[16..25]), md5_ts];
            if salted {
                k.push(CAPTCHA_SALT.to_string());
                v.push(CAPTCHA_SALT.to_string());
            }
            Keys { key: md5_hex(&cat(k)), iv: md5_hex(&cat(v))[9..25].to_string() }
        }
    }
}

pub fn encrypt(keys: &Keys, plain: &[u8]) -> String {
    let ct = Enc::new(keys.key.as_bytes().into(), keys.iv.as_bytes().into())
        .encrypt_padded_vec_mut::<Pkcs7>(plain);
    STANDARD.encode(ct)
}

pub fn decrypt(keys: &Keys, b64: &str) -> Option<Vec<u8>> {
    let ct = STANDARD.decode(b64.trim()).ok()?;
    Dec::new(keys.key.as_bytes().into(), keys.iv.as_bytes().into())
        .decrypt_padded_vec_mut::<Pkcs7>(&ct)
        .ok()
}

/// Voice and image uploads: the file itself, AES-CBC with the request's key and IV, not base64 (`u7.b#o`).
pub fn encrypt_bytes(keys: &Keys, plain: &[u8]) -> Vec<u8> {
    Enc::new(keys.key.as_bytes().into(), keys.iv.as_bytes().into()).encrypt_padded_vec_mut::<Pkcs7>(plain)
}

/// The reverse, for downloads (`u7.b#n`).
pub fn decrypt_bytes(keys: &Keys, ct: &[u8]) -> Option<Vec<u8>> {
    Dec::new(keys.key.as_bytes().into(), keys.iv.as_bytes().into()).decrypt_padded_vec_mut::<Pkcs7>(ct).ok()
}

/// `k=URLEncoder.encode(v,"UTF-8")` joined with `&` (`ug.l#g`).
pub fn java_url_encode(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(k, v)| format!("{k}={}", form_urlencoded::byte_serialize(v.as_bytes()).collect::<String>()))
        .collect::<Vec<_>>()
        .join("&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_known() {
        assert_eq!(md5_hex(""), "d41d8cd98f00b204e9800998ecf8427e");
    }

    #[test]
    fn roundtrip() {
        let k = derive_keys("abc", "1700000000000", &md5_hex("dev"), None, false);
        assert_eq!(k.key.len(), 32);
        assert_eq!(k.iv.len(), 16);
        let ct = encrypt(&k, b"device_id=1&x=a b");
        assert_eq!(decrypt(&k, &ct).unwrap(), b"device_id=1&x=a b");
    }

    #[test]
    fn url_encoding_matches_java() {
        let p = vec![("a".into(), "x y*~+/é".into())];
        assert_eq!(java_url_encode(&p), "a=x+y*%7E%2B%2F%C3%A9");
    }

    /// Vectors produced by `re/tools/RefCrypto.java`, a line-by-line copy of the app's Java code.
    #[test]
    fn matches_java_reference() {
        let v: serde_json::Value =
            serde_json::from_str(include_str!("../tests/java_vectors.json")).expect("run re/tools/gen_vectors.sh");
        for case in v.as_array().unwrap() {
            let s = |k: &str| case[k].as_str().unwrap().to_string();
            let (token, secret, qid) = (s("token"), s("secret"), s("qid"));
            let creds = Creds { token: &token, secret: &secret, qid: &qid };
            let keys = derive_keys(
                &s("seed"),
                &s("ts"),
                &md5_hex(&s("devid")),
                if token.is_empty() { None } else { Some(&creds) },
                case["salted"].as_bool().unwrap(),
            );
            assert_eq!(keys.key, s("key"), "key for {case}");
            assert_eq!(keys.iv, s("iv"), "iv for {case}");
            assert_eq!(encrypt(&keys, s("plain").as_bytes()), s("p"), "ciphertext for {case}");
        }
    }
}
