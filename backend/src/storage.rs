use std::fs;
use std::path::Path;
use std::sync::Arc;

use object_store::aws::AmazonS3Builder;
use object_store::local::LocalFileSystem;
use object_store::path::Path as ObjectPath;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};

use crate::config::AppConfig;

#[derive(Clone)]
pub struct BlobStore {
    inner: Arc<dyn ObjectStore>,
    backend: &'static str,
}

impl BlobStore {
    pub fn from_config(config: &AppConfig) -> anyhow::Result<Self> {
        if let Some(ref s3) = config.s3 {
            let mut builder = AmazonS3Builder::new()
                .with_bucket_name(&s3.bucket)
                .with_region(&s3.region)
                .with_access_key_id(&s3.access_key_id)
                .with_secret_access_key(&s3.secret_access_key)
                .with_virtual_hosted_style_request(!s3.force_path_style)
                .with_allow_http(s3.allow_http);

            if let Some(ref endpoint) = s3.endpoint {
                builder = builder.with_endpoint(endpoint);
            }

            let store = builder.build()?;
            tracing::info!(bucket = %s3.bucket, endpoint = ?s3.endpoint, "Using S3 object storage backend");
            Ok(Self {
                inner: Arc::new(store),
                backend: "s3",
            })
        } else {
            Self::local(&config.data_dir)
        }
    }

    pub fn local(dir: &Path) -> anyhow::Result<Self> {
        fs::create_dir_all(dir)?;
        let store = LocalFileSystem::new_with_prefix(dir)?;
        tracing::info!(dir = %dir.display(), "Using local filesystem blob storage backend");
        Ok(Self {
            inner: Arc::new(store),
            backend: "local",
        })
    }

    pub fn backend_name(&self) -> &'static str {
        self.backend
    }

    pub async fn put(&self, key: &str, bytes: Vec<u8>) -> anyhow::Result<()> {
        let path = ObjectPath::from(key);
        self.inner.put(&path, PutPayload::from(bytes)).await?;
        Ok(())
    }

    pub async fn get(&self, key: &str) -> anyhow::Result<Option<Vec<u8>>> {
        let path = ObjectPath::from(key);
        match self.inner.get(&path).await {
            Ok(result) => {
                let bytes = result.bytes().await?;
                Ok(Some(bytes.to_vec()))
            }
            Err(object_store::Error::NotFound { .. }) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    pub async fn delete(&self, key: &str) -> anyhow::Result<()> {
        let path = ObjectPath::from(key);
        match self.inner.delete(&path).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

/// Validates and normalizes a DB-sourced blob reference into a safe `BlobStore` key.
///
/// Skips external `http://` / `https://` URLs (`None`), rejects path traversal, backslashes,
/// leading slashes, control characters, and nested subdirectories, and accepts both bare
/// filenames (`"<leaf>"` -> `"<default_prefix>/<leaf>"`) and already-prefixed keys
/// (`"files/<leaf>"` or `"thumbnails/<leaf>"`).
pub fn safe_blob_key(raw: &str, default_prefix: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return None;
    }
    if trimmed.starts_with('/') || trimmed.contains('\\') || trimmed.chars().any(char::is_control) {
        return None;
    }

    let normalized_default = default_prefix.trim_matches('/');
    if !matches!(normalized_default, "files" | "thumbnails") {
        return None;
    }

    if let Some((prefix, leaf)) = trimmed.split_once('/') {
        if !matches!(prefix, "files" | "thumbnails")
            || leaf.is_empty()
            || leaf == "."
            || leaf == ".."
            || leaf.contains('/')
        {
            return None;
        }
        return Some(format!("{prefix}/{leaf}"));
    }

    if trimmed == "." || trimmed == ".." {
        return None;
    }
    Some(format!("{normalized_default}/{trimmed}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_blob_store_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let store = BlobStore::local(tmp.path()).unwrap();
        assert_eq!(store.backend_name(), "local");

        store
            .put("files/sample.3mf", b"hello 3mf".to_vec())
            .await
            .unwrap();
        let fetched = store.get("files/sample.3mf").await.unwrap();
        assert_eq!(fetched.as_deref(), Some(b"hello 3mf".as_slice()));

        assert!(store.get("files/missing.3mf").await.unwrap().is_none());

        store.delete("files/sample.3mf").await.unwrap();
        assert!(store.get("files/sample.3mf").await.unwrap().is_none());
    }

    #[test]
    fn safe_blob_key_validates_and_normalizes_paths() {
        assert_eq!(
            safe_blob_key("sample.3mf", "files").as_deref(),
            Some("files/sample.3mf")
        );
        assert_eq!(
            safe_blob_key("  thumb_1.png ", "thumbnails").as_deref(),
            Some("thumbnails/thumb_1.png")
        );
        assert_eq!(
            safe_blob_key("files/demo-123.3mf", "files").as_deref(),
            Some("files/demo-123.3mf")
        );
        assert_eq!(
            safe_blob_key("thumbnails/demo-123.png", "thumbnails").as_deref(),
            Some("thumbnails/demo-123.png")
        );

        assert_eq!(
            safe_blob_key("https://example.com/thumb.png", "thumbnails"),
            None
        );
        assert_eq!(
            safe_blob_key("HTTP://example.com/thumb.png", "thumbnails"),
            None
        );
        assert_eq!(safe_blob_key("", "files"), None);
        assert_eq!(safe_blob_key("   ", "files"), None);
        assert_eq!(safe_blob_key(".", "files"), None);
        assert_eq!(safe_blob_key("..", "files"), None);
        assert_eq!(safe_blob_key("../secret", "files"), None);
        assert_eq!(safe_blob_key("files/../secret", "files"), None);
        assert_eq!(safe_blob_key("files/..", "files"), None);
        assert_eq!(safe_blob_key("files/.", "files"), None);
        assert_eq!(safe_blob_key("/files/sample.3mf", "files"), None);
        assert_eq!(safe_blob_key("files\\sample.3mf", "files"), None);
        assert_eq!(safe_blob_key("other/sample.3mf", "files"), None);
        assert_eq!(safe_blob_key("files/sub/sample.3mf", "files"), None);
        assert_eq!(safe_blob_key("sample\0.3mf", "files"), None);
    }
}
