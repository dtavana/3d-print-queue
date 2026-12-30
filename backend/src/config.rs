use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024;
pub const DEFAULT_ARCHIVE_AFTER_DAYS: u32 = 30;
pub const DEFAULT_RETENTION_SWEEP_INTERVAL_SECS: u64 = 3600;
pub const MIN_RETENTION_SWEEP_INTERVAL_SECS: u64 = 60;

#[derive(Debug, Clone)]
pub struct S3Config {
    pub endpoint: Option<String>,
    pub bucket: String,
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub force_path_style: bool,
    pub allow_http: bool,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub port: u16,
    pub database_url: String,
    pub data_dir: PathBuf,
    pub frontend_dir: PathBuf,
    pub public_base_url: Option<String>,
    pub s3: Option<S3Config>,
    pub signing_secret: Vec<u8>,
    pub mcp_api_token: Option<String>,
    pub max_upload_bytes: usize,
    pub demo_mode: bool,
    pub archive_after_days: Option<u32>,
    pub prune_blobs_after_days: Option<u32>,
    pub retention_sweep_interval_secs: u64,
}

impl AppConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let port = env::var("PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8080);

        let database_url = env::var("DATABASE_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow::anyhow!("DATABASE_URL environment variable is required (PostgreSQL / CloudNativePG URI)"))?;

        let data_dir = PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "./data".to_string()));
        let frontend_dir = PathBuf::from(
            env::var("FRONTEND_DIR").unwrap_or_else(|_| "../frontend/dist".to_string()),
        );
        let public_base_url = env::var("PUBLIC_BASE_URL")
            .ok()
            .map(|s| s.trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty());

        let s3 = load_s3_config()?;
        let signing_secret = load_or_create_secret(&data_dir, s3.is_some())?;
        let mcp_api_token = env::var("MCP_API_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let max_upload_bytes = env::var("MAX_UPLOAD_BYTES")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(DEFAULT_MAX_UPLOAD_BYTES);
        let demo_mode = parse_bool_env("DEMO_MODE", false);
        let archive_after_days =
            parse_optional_days_env("ARCHIVE_AFTER_DAYS", Some(DEFAULT_ARCHIVE_AFTER_DAYS));
        let prune_blobs_after_days = parse_optional_days_env("PRUNE_BLOBS_AFTER_DAYS", None);
        let retention_sweep_interval_secs = parse_retention_interval_env(
            "RETENTION_SWEEP_INTERVAL_SECS",
            DEFAULT_RETENTION_SWEEP_INTERVAL_SECS,
        );

        Ok(Self {
            port,
            database_url,
            data_dir,
            frontend_dir,
            public_base_url,
            s3,
            signing_secret,
            mcp_api_token,
            max_upload_bytes,
            demo_mode,
            archive_after_days,
            prune_blobs_after_days,
            retention_sweep_interval_secs,
        })
    }
}

fn load_s3_config() -> anyhow::Result<Option<S3Config>> {
    let bucket = env::var("S3_BUCKET")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let endpoint = env::var("S3_ENDPOINT")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let region_env = env::var("S3_REGION")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let Some(bucket) = bucket else {
        return Ok(None);
    };
    if endpoint.is_none() && region_env.is_none() {
        return Ok(None);
    }

    let access_key_id = env::var("S3_ACCESS_KEY_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("S3_ACCESS_KEY_ID is required when S3_BUCKET is set"))?;
    let secret_access_key = env::var("S3_SECRET_ACCESS_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("S3_SECRET_ACCESS_KEY is required when S3_BUCKET is set"))?;

    let force_path_style = parse_bool_env("S3_FORCE_PATH_STYLE", true);
    let allow_http = parse_bool_env("S3_ALLOW_HTTP", true);

    Ok(Some(S3Config {
        endpoint,
        bucket,
        region: region_env.unwrap_or_else(|| "auto".to_string()),
        access_key_id,
        secret_access_key,
        force_path_style,
        allow_http,
    }))
}

fn parse_bool_env(name: &str, default: bool) -> bool {
    match env::var(name) {
        Ok(val) => match val.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => true,
            "false" | "0" | "no" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

fn load_or_create_secret(data_dir: &Path, stateless_s3: bool) -> anyhow::Result<Vec<u8>> {
    if let Ok(secret) = env::var("SIGNING_SECRET") {
        let trimmed = secret.trim();
        if !trimmed.is_empty() {
            return Ok(hex::decode(trimmed).unwrap_or_else(|_| trimmed.as_bytes().to_vec()));
        }
    }

    if stateless_s3 {
        tracing::warn!(
            "SIGNING_SECRET is not set while running in stateless S3 mode; generating an ephemeral secret (signed Bambu Studio links will invalidate on restart)"
        );
        let mut bytes = [0u8; 32];
        rand::fill(&mut bytes);
        return Ok(bytes.to_vec());
    }

    fs::create_dir_all(data_dir)?;
    let secret_path = data_dir.join(".signing_secret");
    if secret_path.exists() {
        let contents = fs::read_to_string(&secret_path)?;
        let trimmed = contents.trim();
        if !trimmed.is_empty() {
            return Ok(hex::decode(trimmed).unwrap_or_else(|_| trimmed.as_bytes().to_vec()));
        }
    }

    let mut bytes = [0u8; 32];
    rand::fill(&mut bytes);
    let encoded = hex::encode(bytes);
    fs::write(&secret_path, &encoded)?;
    Ok(bytes.to_vec())
}

fn parse_optional_days_env(name: &str, default: Option<u32>) -> Option<u32> {
    parse_optional_days_value(env::var(name).ok().as_deref(), name, default)
}

fn parse_optional_days_value(raw: Option<&str>, name: &str, default: Option<u32>) -> Option<u32> {
    let Some(raw) = raw else {
        return default;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return default;
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "0" | "false" | "none" => return None,
        _ => {}
    }
    match trimmed.parse::<u32>() {
        Ok(days) if days > 0 => Some(days),
        _ => {
            tracing::warn!(
                env = name,
                value = %trimmed,
                default = ?default,
                "Invalid retention days value; falling back to default"
            );
            default
        }
    }
}

fn parse_retention_interval_env(name: &str, default: u64) -> u64 {
    parse_retention_interval_value(env::var(name).ok().as_deref(), name, default)
}

fn parse_retention_interval_value(raw: Option<&str>, name: &str, default: u64) -> u64 {
    let Some(raw) = raw else {
        return default.max(MIN_RETENTION_SWEEP_INTERVAL_SECS);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return default.max(MIN_RETENTION_SWEEP_INTERVAL_SECS);
    }
    match trimmed.parse::<u64>() {
        Ok(secs) => secs.max(MIN_RETENTION_SWEEP_INTERVAL_SECS),
        Err(_) => {
            tracing::warn!(
                env = name,
                value = %trimmed,
                default = default,
                "Invalid retention sweep interval; falling back to default"
            );
            default.max(MIN_RETENTION_SWEEP_INTERVAL_SECS)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_optional_days_handles_defaults_disable_and_invalid() {
        assert_eq!(
            parse_optional_days_value(None, "ARCHIVE_AFTER_DAYS", Some(30)),
            Some(30)
        );
        assert_eq!(
            parse_optional_days_value(Some("  "), "ARCHIVE_AFTER_DAYS", Some(30)),
            Some(30)
        );
        assert_eq!(
            parse_optional_days_value(Some("14"), "ARCHIVE_AFTER_DAYS", Some(30)),
            Some(14)
        );
        assert_eq!(
            parse_optional_days_value(Some("0"), "ARCHIVE_AFTER_DAYS", Some(30)),
            None
        );
        assert_eq!(
            parse_optional_days_value(Some("FALSE"), "ARCHIVE_AFTER_DAYS", Some(30)),
            None
        );
        assert_eq!(
            parse_optional_days_value(Some("none"), "ARCHIVE_AFTER_DAYS", Some(30)),
            None
        );
        assert_eq!(
            parse_optional_days_value(Some("-5"), "ARCHIVE_AFTER_DAYS", Some(30)),
            Some(30)
        );
        assert_eq!(
            parse_optional_days_value(Some("abc"), "ARCHIVE_AFTER_DAYS", Some(30)),
            Some(30)
        );

        assert_eq!(
            parse_optional_days_value(None, "PRUNE_BLOBS_AFTER_DAYS", None),
            None
        );
        assert_eq!(
            parse_optional_days_value(Some("90"), "PRUNE_BLOBS_AFTER_DAYS", None),
            Some(90)
        );
        assert_eq!(
            parse_optional_days_value(Some("0"), "PRUNE_BLOBS_AFTER_DAYS", None),
            None
        );
        assert_eq!(
            parse_optional_days_value(Some("invalid"), "PRUNE_BLOBS_AFTER_DAYS", None),
            None
        );
    }

    #[test]
    fn parse_retention_interval_clamps_and_defaults() {
        assert_eq!(
            parse_retention_interval_value(None, "RETENTION_SWEEP_INTERVAL_SECS", 3600),
            3600
        );
        assert_eq!(
            parse_retention_interval_value(Some(""), "RETENTION_SWEEP_INTERVAL_SECS", 3600),
            3600
        );
        assert_eq!(
            parse_retention_interval_value(Some("10"), "RETENTION_SWEEP_INTERVAL_SECS", 3600),
            60
        );
        assert_eq!(
            parse_retention_interval_value(Some("7200"), "RETENTION_SWEEP_INTERVAL_SECS", 3600),
            7200
        );
        assert_eq!(
            parse_retention_interval_value(Some("bad"), "RETENTION_SWEEP_INTERVAL_SECS", 3600),
            3600
        );
    }
}
