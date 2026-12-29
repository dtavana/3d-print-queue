use std::net::{IpAddr, ToSocketAddrs};
use std::time::Duration;

use futures_util::StreamExt;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScrapedMetadata {
    pub url: String,
    pub site: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub image_url: Option<String>,
}

pub fn detect_site(raw_url: &str) -> String {
    let Ok(parsed) = Url::parse(raw_url) else {
        return "other".to_string();
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host.contains("makerworld.com") {
        "makerworld".to_string()
    } else if host.contains("printables.com") {
        "printables".to_string()
    } else if host.contains("thingiverse.com") {
        "thingiverse".to_string()
    } else if host.contains("thangs.com") {
        "thangs".to_string()
    } else {
        "other".to_string()
    }
}

pub fn validate_public_url(raw_url: &str) -> anyhow::Result<Url> {
    let parsed = Url::parse(raw_url.trim())?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => anyhow::bail!("unsupported URL scheme: {other}"),
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("URL has no host"))?;
    let port = parsed.port_or_known_default().unwrap_or(80);

    // Reject obvious local hostnames
    let lower_host = host.to_ascii_lowercase();
    if lower_host == "localhost"
        || lower_host.ends_with(".local")
        || lower_host.ends_with(".internal")
    {
        anyhow::bail!("private/local URLs are not allowed");
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            anyhow::bail!("private/local IP addresses are not allowed");
        }
    } else {
        let addrs = (host, port).to_socket_addrs()?;
        let mut found = false;
        for addr in addrs {
            found = true;
            if is_blocked_ip(addr.ip()) {
                anyhow::bail!("URL resolves to a private/local IP address");
            }
        }
        if !found {
            anyhow::bail!("could not resolve host");
        }
    }

    Ok(parsed)
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_unspecified()
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_multicast()
                || v6.is_unspecified()
                || ((v6.segments()[0] & 0xfe00) == 0xfc00) // ULA
                || ((v6.segments()[0] & 0xffc0) == 0xfe80) // link-local
        }
    }
}

pub async fn scrape_url(raw_url: &str) -> anyhow::Result<ScrapedMetadata> {
    let parsed = validate_public_url(raw_url)?;
    let site = detect_site(parsed.as_str());

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("PrintQueue/0.1 (+self-hosted 3D print queue)")
        .build()?;

    let resp = client.get(parsed.clone()).send().await?;
    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if bytes.len() + chunk.len() > MAX_HTML_BYTES {
            break;
        }
        bytes.extend_from_slice(&chunk);
    }

    let html_str = String::from_utf8_lossy(&bytes);
    let doc = Html::parse_document(&html_str);

    let meta_content = |prop: &str, is_name: bool| -> Option<String> {
        let sel_str = if is_name {
            format!("meta[name='{prop}']")
        } else {
            format!("meta[property='{prop}']")
        };
        let sel = Selector::parse(&sel_str).ok()?;
        doc.select(&sel)
            .next()
            .and_then(|el| el.value().attr("content"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    let title = meta_content("og:title", false)
        .or_else(|| meta_content("twitter:title", true))
        .or_else(|| {
            let sel = Selector::parse("title").ok()?;
            doc.select(&sel)
                .next()
                .map(|el| el.text().collect::<String>().trim().to_string())
                .filter(|s| !s.is_empty())
        });

    let description =
        meta_content("og:description", false).or_else(|| meta_content("description", true));

    let image_url = meta_content("og:image", false)
        .or_else(|| meta_content("twitter:image", true))
        .and_then(|raw| parsed.join(&raw).ok().map(|u| u.to_string()));

    Ok(ScrapedMetadata {
        url: parsed.to_string(),
        site,
        title,
        description,
        image_url,
    })
}

pub async fn download_thumbnail(image_url: &str) -> anyhow::Result<(String, Vec<u8>)> {
    let parsed = validate_public_url(image_url)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("PrintQueue/0.1")
        .build()?;

    let resp = client.get(parsed).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("thumbnail fetch returned {}", resp.status());
    }
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let ext = if ct.contains("png") {
        "png"
    } else if ct.contains("webp") {
        "webp"
    } else if ct.contains("jpeg") || ct.contains("jpg") {
        "jpg"
    } else {
        anyhow::bail!("unsupported image content-type: {ct}");
    };

    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if bytes.len() + chunk.len() > MAX_IMAGE_BYTES {
            anyhow::bail!("thumbnail exceeds {MAX_IMAGE_BYTES} bytes");
        }
        bytes.extend_from_slice(&chunk);
    }

    let filename = format!("link_{}.{}", Uuid::new_v4(), ext);
    Ok((filename, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_known_model_sites() {
        assert_eq!(
            detect_site("https://makerworld.com/en/models/123"),
            "makerworld"
        );
        assert_eq!(
            detect_site("https://www.printables.com/model/456"),
            "printables"
        );
        assert_eq!(
            detect_site("https://www.thingiverse.com/thing:789"),
            "thingiverse"
        );
        assert_eq!(detect_site("https://thangs.com/designer/foo"), "thangs");
        assert_eq!(detect_site("https://example.com/model"), "other");
    }

    #[test]
    fn blocks_private_and_loopback_urls() {
        assert!(validate_public_url("http://127.0.0.1:8080/secret").is_err());
        assert!(validate_public_url("http://localhost/admin").is_err());
        assert!(validate_public_url("http://192.168.1.50/").is_err());
        assert!(validate_public_url("http://10.0.0.1/").is_err());
        assert!(validate_public_url("file:///etc/passwd").is_err());
    }
}
