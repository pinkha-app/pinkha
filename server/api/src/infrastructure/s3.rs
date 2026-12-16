//! The `Objects` port on the pages bucket: presigned PUTs, batch deletes.

use std::time::Duration;

use async_trait::async_trait;
use aws_sdk_s3::Client;
use aws_sdk_s3::presigning::PresigningConfig;
use aws_sdk_s3::types::{Delete, ObjectIdentifier};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use publish_api::Upload;

use crate::application::ports::{ObjectSpec, Objects, StoreError};
use crate::domain::ids::unhex;

pub struct S3Objects {
    client: Client,
    bucket: String,
}

fn store_error(error: impl std::fmt::Debug) -> StoreError {
    StoreError(format!("{error:?}"))
}

impl S3Objects {
    pub fn new(client: Client, bucket: impl Into<String>) -> Self {
        Self {
            client,
            bucket: bucket.into(),
        }
    }
}

#[async_trait]
impl Objects for S3Objects {
    /// Content type, length, cache policy and SHA-256 are all part of the
    /// signature: S3 refuses an upload that differs in any of them, and checks
    /// the bytes against the checksum. Whatever headers the SDK signed are
    /// handed back as they are, for the app to send unchanged.
    async fn presign_put(
        &self,
        key: &str,
        spec: &ObjectSpec,
        expires_in: u32,
    ) -> Result<Upload, StoreError> {
        let digest = unhex(&spec.sha256_hex).ok_or_else(|| StoreError("bad sha256".into()))?;
        let length = i64::try_from(spec.size).map_err(store_error)?;
        let config = PresigningConfig::expires_in(Duration::from_secs(u64::from(expires_in)))
            .map_err(store_error)?;
        let request = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(key)
            .content_type(spec.content_type)
            .content_length(length)
            .cache_control(spec.cache_control)
            .checksum_sha256(STANDARD.encode(digest))
            .presigned(config)
            .await
            .map_err(store_error)?;
        Ok(Upload {
            key: key.to_string(),
            url: request.uri().to_string(),
            headers: request
                .headers()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        })
    }

    async fn delete(&self, keys: &[String]) -> Result<(), StoreError> {
        // DeleteObjects takes at most 1 000 keys; a page holds at most 101.
        for chunk in keys.chunks(1_000) {
            let objects = chunk
                .iter()
                .map(|key| {
                    ObjectIdentifier::builder()
                        .key(key)
                        .build()
                        .map_err(store_error)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let delete = Delete::builder()
                .set_objects(Some(objects))
                .quiet(true)
                .build()
                .map_err(store_error)?;
            let output = self
                .client
                .delete_objects()
                .bucket(&self.bucket)
                .delete(delete)
                .send()
                .await
                .map_err(store_error)?;
            if let Some(failed) = output.errors().first() {
                return Err(StoreError(format!("delete failed: {:?}", failed.code())));
            }
        }
        Ok(())
    }
}
