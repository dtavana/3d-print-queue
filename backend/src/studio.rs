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

fn encode_studio_target(target_url: &str, filename: Option<&str>) -> String {
    let encoded = url::form_urlencoded::byte_serialize(target_url.as_bytes()).collect::<String>();
    if let Some(name) = filename {
        let leaf = name.trim().rsplit(['/', '\\']).next().unwrap_or("");
        if !leaf.is_empty() {
            let encoded_name = encode_path_segment(leaf);
            return format!("{encoded}&name={encoded_name}");
        }
    }
    encoded
}

pub fn build_bambu_studio_url(target_url: &str, filename: Option<&str>) -> String {
    format!(
        "bambustudio://open?file={}",
        encode_studio_target(target_url, filename)
    )
}

pub fn build_bambu_studio_mac_url(target_url: &str, filename: Option<&str>) -> String {
    format!(
        "bambustudioopen://{}",
        encode_studio_target(target_url, filename)
    )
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
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
        if safe {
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
        let url = "https://prints.example.com/api/public/files/f1/part.3mf?exp=1&sig=abc";
        let uri = build_bambu_studio_url(url, Some("part.3mf"));
        assert!(uri.starts_with("bambustudio://open?file=https%3A%2F%2Fprints.example.com"));
        assert!(uri.ends_with("&name=part.3mf"));

        let spaced_uri = build_bambu_studio_url(url, Some("my part.3mf"));
        assert!(spaced_uri.ends_with("&name=my%20part.3mf"));

        let no_name_uri = build_bambu_studio_url(url, None);
        assert!(no_name_uri.starts_with("bambustudio://open?file=https%3A%2F%2Fprints.example.com"));
        assert!(!no_name_uri.contains("&name="));
    }

    #[test]
    fn builds_bambu_studio_mac_uri() {
        let url = "https://prints.example.com/api/public/files/f1/part.3mf?exp=1&sig=abc";
        let uri = build_bambu_studio_mac_url(url, Some("part.3mf"));
        assert!(uri.starts_with("bambustudioopen://https%3A%2F%2Fprints.example.com"));
        assert!(uri.ends_with("&name=part.3mf"));

        let spaced_uri = build_bambu_studio_mac_url(url, Some("my part.3mf"));
        assert!(spaced_uri.ends_with("&name=my%20part.3mf"));

        let no_name_uri = build_bambu_studio_mac_url(url, None);
        assert!(no_name_uri.starts_with("bambustudioopen://https%3A%2F%2Fprints.example.com"));
        assert!(!no_name_uri.contains("&name="));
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
