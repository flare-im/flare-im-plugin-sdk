//! Bounded, direct uploads to a private staging bucket. Ownership and content validation
//! belong to the caller. Storage credentials stay inside the service process.
use std::time::Duration;

use aws_sdk_s3::{
    Client,
    config::{
        BehaviorVersion, Credentials, Region, RequestChecksumCalculation, timeout::TimeoutConfig,
    },
    presigning::PresigningConfig,
};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StagingError {
    #[error("private object storage unavailable")]
    Unavailable,
    #[error("private object missing")]
    Missing,
    #[error("private object metadata does not match the upload intent")]
    Mismatch,
    #[error("private object upload expired")]
    Expired,
}

#[async_trait::async_trait]
pub trait ObjectStaging: Send + Sync {
    async fn presign(
        &self,
        key: &str,
        content_type: &str,
        size: u64,
        ttl: Duration,
    ) -> Result<String, StagingError>;

    async fn read(&self, key: &str, content_type: &str, size: u64)
    -> Result<Vec<u8>, StagingError>;
}

#[derive(Clone)]
pub struct S3ObjectStaging {
    bucket: String,
    client: Client,
    signing_client: Client,
}

impl S3ObjectStaging {
    pub fn from_env(prefix: &str) -> Result<Self, StagingError> {
        let get = |key: &str| {
            std::env::var(format!("{prefix}_{key}")).map_err(|_| StagingError::Unavailable)
        };
        Self::new(
            get("BUCKET")?,
            &get("ENDPOINT")?,
            &get("PUBLIC_ENDPOINT")?,
            std::env::var(format!("{prefix}_REGION")).unwrap_or_else(|_| "us-east-1".into()),
            get("ACCESS_KEY")?,
            get("SECRET_KEY")?,
        )
    }

    pub fn new(
        bucket: String,
        endpoint: &str,
        public_endpoint: &str,
        region: String,
        access_key: String,
        secret_key: String,
    ) -> Result<Self, StagingError> {
        let url = |value: &str| {
            let parsed = Url::parse(value).map_err(|_| StagingError::Unavailable)?;
            if parsed.host().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.path() != "/"
                || parsed.query().is_some()
                || parsed.fragment().is_some()
            {
                return Err(StagingError::Unavailable);
            }
            Ok(parsed)
        };
        let inside = url(endpoint)?;
        let outside = url(public_endpoint)?;
        let is_local = outside.host_str() == Some("localhost")
            || outside
                .host_str()
                .and_then(|host| host.parse::<std::net::IpAddr>().ok())
                .is_some_and(|ip| ip.is_loopback());
        if !matches!(inside.scheme(), "https" | "http")
            || !(outside.scheme() == "https" || outside.scheme() == "http" && is_local)
            || bucket.len() < 3
            || bucket.len() > 63
            || !bucket
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || access_key.is_empty()
            || secret_key.is_empty()
        {
            return Err(StagingError::Unavailable);
        }
        let credentials = Credentials::new(access_key, secret_key, None, None, "private-staging");
        let client_at = |url: Url| {
            Client::from_conf(
                aws_sdk_s3::config::Builder::new()
                    .behavior_version(BehaviorVersion::latest())
                    .region(Region::new(region.clone()))
                    .credentials_provider(credentials.clone())
                    .endpoint_url(url.as_str())
                    .force_path_style(true)
                    .timeout_config(
                        TimeoutConfig::builder()
                            .operation_timeout(Duration::from_secs(8))
                            .build(),
                    )
                    .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
                    .build(),
            )
        };
        Ok(Self {
            bucket,
            client: client_at(inside),
            signing_client: client_at(outside),
        })
    }
}

#[async_trait::async_trait]
impl ObjectStaging for S3ObjectStaging {
    async fn presign(
        &self,
        key: &str,
        content_type: &str,
        size: u64,
        ttl: Duration,
    ) -> Result<String, StagingError> {
        if ttl < Duration::from_secs(1) {
            return Err(StagingError::Expired);
        }
        let config = PresigningConfig::expires_in(ttl).map_err(|_| StagingError::Unavailable)?;
        let signed = self
            .signing_client
            .put_object()
            .bucket(&self.bucket)
            .key(key)
            .content_type(content_type)
            .content_length(i64::try_from(size).map_err(|_| StagingError::Mismatch)?)
            .presigned(config)
            .await
            .map_err(|_| StagingError::Unavailable)?;
        // Clients supply Content-Type and their HTTP stack supplies Content-Length.
        if signed.headers().any(|(name, _)| {
            !matches!(
                name.to_ascii_lowercase().as_str(),
                "host" | "content-type" | "content-length"
            )
        }) {
            return Err(StagingError::Unavailable);
        }
        Ok(signed.uri().to_string())
    }

    async fn read(
        &self,
        key: &str,
        content_type: &str,
        size: u64,
    ) -> Result<Vec<u8>, StagingError> {
        let object = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await
            .map_err(|err| {
                if err
                    .as_service_error()
                    .is_some_and(|err| err.is_no_such_key())
                {
                    StagingError::Missing
                } else {
                    StagingError::Unavailable
                }
            })?;
        if object.content_type() != Some(content_type)
            || object.content_length() != i64::try_from(size).ok()
        {
            return Err(StagingError::Mismatch);
        }
        let limit = usize::try_from(size).map_err(|_| StagingError::Mismatch)?;
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut output = Vec::with_capacity(limit);
            let mut stream = object.body;
            while let Some(chunk) = stream
                .try_next()
                .await
                .map_err(|_| StagingError::Unavailable)?
            {
                if chunk.len() > limit - output.len() {
                    return Err(StagingError::Mismatch);
                }
                output.extend_from_slice(&chunk);
            }
            if output.len() != limit {
                return Err(StagingError::Mismatch);
            }
            Ok(output)
        })
        .await
        .map_err(|_| StagingError::Unavailable)?
    }
}

#[cfg(feature = "testing")]
pub mod testing {
    use super::*;
    use std::{collections::HashMap, sync::Mutex};

    /// A test-only store populated by a simulated direct PUT.
    #[derive(Default)]
    pub struct MemoryObjectStaging {
        objects: Mutex<HashMap<String, (String, Vec<u8>)>>,
    }

    impl MemoryObjectStaging {
        pub fn put(&self, key: &str, content_type: &str, bytes: &[u8]) {
            self.objects
                .lock()
                .unwrap()
                .insert(key.into(), (content_type.into(), bytes.into()));
        }
    }

    #[async_trait::async_trait]
    impl ObjectStaging for MemoryObjectStaging {
        async fn presign(
            &self,
            key: &str,
            _: &str,
            _: u64,
            ttl: Duration,
        ) -> Result<String, StagingError> {
            if ttl.is_zero() {
                return Err(StagingError::Expired);
            }
            Ok(format!(
                "https://staging.example.test/private-staging/{key}"
            ))
        }

        async fn read(&self, key: &str, mime: &str, size: u64) -> Result<Vec<u8>, StagingError> {
            let guard = self.objects.lock().unwrap();
            let (content_type, bytes) = guard.get(key).ok_or(StagingError::Missing)?;
            if content_type != mime || bytes.len() as u64 != size {
                return Err(StagingError::Mismatch);
            }
            Ok(bytes.clone())
        }
    }
}
