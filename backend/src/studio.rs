use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

pub fn sign_file_url(
    base_url: &str,
    file_id: &str,
    filename: &str,
    secret: &[u8],
    ttl_secs: i64,
) -> (String, i64) {
    let exp = Utc::now().timestamp() + ttl_secs;
    let sig = compute_signature(file_id, filename, exp, secret);
    let encoded_name = encode_path_segment(filename);
    let url = format!(
        "{}/api/public/files/{}/{}?exp={}&sig={}",
        base_url.trim_end_matches('/'),
        file_id,
        encoded_name,
        exp,
        sig
    );
    (url, exp)
}

pub fn build_bambu_studio_url(target_url: &str) -> String {
    let encoded = url::form_urlencoded::byte_serialize(target_url.as_bytes()).collect::<String>();
    format!("bambustudio://open?file={encoded}")
}

/// Builds the macOS Bambu Studio custom-scheme handoff URL.
///
/// Bambu Studio on macOS strips `bambustudioopen://` and runs `curl_easy_unescape`
/// (which decodes `%XX` sequences but leaves `+` literal), so we strictly percent-encode
/// everything outside the RFC 3986 unreserved set for lossless round-tripping.
pub fn build_bambu_studio_macos_url(target_url: &str) -> String {
    let encoded = encode_uri_component(target_url);
    format!("bambustudioopen://{encoded}")
}

pub fn compute_signature(file_id: &str, filename: &str, exp: i64, secret: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(format!("{file_id}:{filename}:{exp}").as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn sign_upload_url(
    base_url: &str,
    item_id: &str,
    filename: &str,
    secret: &[u8],
    ttl_secs: i64,
) -> (String, i64) {
    let exp = Utc::now().timestamp() + ttl_secs;
    let sig = compute_upload_signature(item_id, filename, exp, secret);
    let encoded_item_id = encode_path_segment(item_id);
    let encoded_name = encode_path_segment(filename);
    let url = format!(
        "{}/api/public/uploads/{}/{}?exp={}&sig={}",
        base_url.trim_end_matches('/'),
        encoded_item_id,
        encoded_name,
        exp,
        sig
    );
    (url, exp)
}

pub fn compute_upload_signature(item_id: &str, filename: &str, exp: i64, secret: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(format!("upload:{item_id}:{filename}:{exp}").as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn verify_upload_signature(
    item_id: &str,
    filename: &str,
    exp: i64,
    sig_hex: &str,
    secret: &[u8],
) -> bool {
    let now = Utc::now().timestamp();
    if exp < now {
        return false;
    }
    let Ok(provided) = hex::decode(sig_hex) else {
        return false;
    };
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(format!("upload:{item_id}:{filename}:{exp}").as_bytes());
    mac.verify_slice(&provided).is_ok()
}

pub fn verify_signature(
    file_id: &str,
    filename: &str,
    exp: i64,
    sig_hex: &str,
    secret: &[u8],
) -> bool {
    let now = Utc::now().timestamp();
    if exp < now {
        return false;
    }
    let Ok(provided) = hex::decode(sig_hex) else {
        return false;
    };
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(format!("{file_id}:{filename}:{exp}").as_bytes());
    mac.verify_slice(&provided).is_ok()
}

fn encode_path_segment(segment: &str) -> String {
    percent_encode_with(segment, |b| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')
    })
}

fn encode_uri_component(input: &str) -> String {
    percent_encode_with(input, |b| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
    })
}

fn percent_encode_with(input: &str, is_safe: impl Fn(u8) -> bool) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if is_safe(byte) {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_and_verify_valid_url() {
        let secret = b"test-secret-key-1234";
        let (signed_url, exp) = sign_file_url(
            "https://prints.example.com",
            "file-1",
            "my part.3mf",
            secret,
            900,
        );
        assert!(signed_url
            .starts_with("https://prints.example.com/api/public/files/file-1/my%20part.3mf?exp="));
        let sig = signed_url.split("sig=").nth(1).unwrap();
        assert!(verify_signature("file-1", "my part.3mf", exp, sig, secret));
        assert!(!verify_signature("file-2", "my part.3mf", exp, sig, secret));
        assert!(!verify_signature("file-1", "other.3mf", exp, sig, secret));
        assert!(!verify_signature(
            "file-1",
            "my part.3mf",
            exp + 1,
            sig,
            secret
        ));
        assert!(!verify_signature(
            "file-1",
            "my part.3mf",
            exp,
            "deadbeef",
            secret
        ));
    }

    #[test]
    fn expired_signature_is_rejected() {
        let secret = b"test-secret";
        let exp = Utc::now().timestamp() - 10;
        let sig = compute_signature("f1", "part.3mf", exp, secret);
        assert!(!verify_signature("f1", "part.3mf", exp, &sig, secret));
    }

    #[test]
    fn builds_bambu_studio_uri() {
        let uri = build_bambu_studio_url(
            "https://prints.example.com/api/public/files/f1/part.3mf?exp=1&sig=abc",
        );
        assert!(uri.starts_with("bambustudio://open?file=https%3A%2F%2Fprints.example.com"));
    }

    fn decode_percent(input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                        out.push(val);
                        i += 3;
                        continue;
                    }
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8(out).expect("decoded percent string should be valid utf-8")
    }

    #[test]
    fn builds_bambu_studio_macos_uri_for_signed_download() {
        let target = "https://prints.example.com/api/public/files/f1/my%20part.3mf?exp=1700000900&sig=deadbeef";
        let uri = build_bambu_studio_macos_url(target);
        assert!(uri.starts_with("bambustudioopen://https%3A%2F%2Fprints.example.com"));
        let encoded = uri.strip_prefix("bambustudioopen://").unwrap();
        assert!(encoded.contains("%2520"));
        assert!(encoded.contains("%3Fexp%3D1700000900%26sig%3Ddeadbeef"));
        assert_eq!(decode_percent(encoded), target);
    }

    #[test]
    fn builds_bambu_studio_macos_uri_with_spaces_and_plus() {
        let target = "https://prints.example.com/models/part v1+final~test.3mf?q=a b+c";
        let uri = build_bambu_studio_macos_url(target);
        let encoded = uri.strip_prefix("bambustudioopen://").unwrap();
        assert!(encoded.contains("part%20v1%2Bfinal~test.3mf"));
        assert!(encoded.contains("q%3Da%20b%2Bc"));
        assert!(!encoded.contains('+'));
        assert_eq!(decode_percent(encoded), target);
    }

    #[test]
    fn sign_and_verify_valid_upload_url() {
        let secret = b"test-secret-key-1234";
        let (signed_url, exp) = sign_upload_url(
            "https://prints.internal.example.com/",
            "item-1",
            "my part.3mf",
            secret,
            900,
        );
        assert!(signed_url.starts_with(
            "https://prints.internal.example.com/api/public/uploads/item-1/my%20part.3mf?exp="
        ));
        let sig = signed_url.split("sig=").nth(1).unwrap();
        assert!(verify_upload_signature(
            "item-1",
            "my part.3mf",
            exp,
            sig,
            secret
        ));
        assert!(!verify_upload_signature(
            "item-2",
            "my part.3mf",
            exp,
            sig,
            secret
        ));
        assert!(!verify_upload_signature(
            "item-1",
            "other.3mf",
            exp,
            sig,
            secret
        ));
        assert!(!verify_upload_signature(
            "item-1",
            "my part.3mf",
            exp + 1,
            sig,
            secret
        ));
        assert!(!verify_upload_signature(
            "item-1",
            "my part.3mf",
            exp,
            "deadbeef",
            secret
        ));
    }

    #[test]
    fn expired_upload_signature_is_rejected() {
        let secret = b"test-secret";
        let exp = Utc::now().timestamp() - 10;
        let sig = compute_upload_signature("item-1", "part.3mf", exp, secret);
        assert!(!verify_upload_signature(
            "item-1", "part.3mf", exp, &sig, secret
        ));
    }

    #[test]
    fn download_and_upload_signatures_are_domain_separated() {
        let secret = b"test-secret";
        let exp = Utc::now().timestamp() + 900;
        let download_sig = compute_signature("id-1", "part.3mf", exp, secret);
        let upload_sig = compute_upload_signature("id-1", "part.3mf", exp, secret);
        assert_ne!(download_sig, upload_sig);
        assert!(!verify_upload_signature(
            "id-1",
            "part.3mf",
            exp,
            &download_sig,
            secret
        ));
        assert!(!verify_signature(
            "id-1",
            "part.3mf",
            exp,
            &upload_sig,
            secret
        ));
    }
}
