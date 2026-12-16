//! The `Store` port on the `pinkha-pages` table (server/terraform/api.tf):
//! one table, keys prefixed by kind (PUBLISH-API.md § 9).
//!
//! Attribute names all carry an underscore (`stored_bytes`, `sign_count`,
//! `quota_day`…): DynamoDB reserves hundreds of plain words, and a name with
//! an underscore is never one of them.

use std::collections::HashMap;

use async_trait::async_trait;
use aws_sdk_dynamodb::Client;
use aws_sdk_dynamodb::error::SdkError;
use aws_sdk_dynamodb::operation::transact_write_items::TransactWriteItemsError;
use aws_sdk_dynamodb::primitives::Blob;
use aws_sdk_dynamodb::types::{
    AttributeValue, Delete, Put, ReturnValue, TransactWriteItem, Update,
};
use publish_api::AssetEntry;

use crate::application::ports::{
    Content, GlobalCaps, InsertPage, KeyRecord, PageRecord, ReplaceContent, RequestKind, Store,
    StoreError,
};

const GLOBAL: &str = "quota#global";

pub struct DynamoStore {
    client: Client,
    table: String,
}

type Item = HashMap<String, AttributeValue>;

fn s(value: impl Into<String>) -> AttributeValue {
    AttributeValue::S(value.into())
}

fn n(value: impl ToString) -> AttributeValue {
    AttributeValue::N(value.to_string())
}

fn store_error(error: impl std::fmt::Debug) -> StoreError {
    StoreError(format!("{error:?}"))
}

fn page_key(page_id: &str) -> AttributeValue {
    s(format!("page#{page_id}"))
}

fn key_key(key_id: &str) -> AttributeValue {
    s(format!("key#{key_id}"))
}

fn get_s(item: &Item, name: &str) -> Option<String> {
    item.get(name)?.as_s().ok().cloned()
}

fn get_n<T: std::str::FromStr>(item: &Item, name: &str) -> Option<T> {
    item.get(name)?.as_n().ok()?.parse().ok()
}

/// Whether a single-item call failed only on its condition.
fn is_condition_failure<E, R>(error: &SdkError<E, R>) -> bool
where
    E: aws_sdk_dynamodb::error::ProvideErrorMetadata,
{
    error.as_service_error().and_then(|e| e.code()) == Some("ConditionalCheckFailedException")
}

/// Which items of a cancelled transaction failed their condition.
fn failed_conditions<R>(error: &SdkError<TransactWriteItemsError, R>) -> Option<Vec<bool>> {
    match error.as_service_error()? {
        TransactWriteItemsError::TransactionCanceledException(cancelled) => Some(
            cancelled
                .cancellation_reasons()
                .iter()
                .map(|reason| reason.code() == Some("ConditionalCheckFailed"))
                .collect(),
        ),
        _ => None,
    }
}

impl DynamoStore {
    pub fn new(client: Client, table: impl Into<String>) -> Self {
        Self {
            client,
            table: table.into(),
        }
    }

    fn update(&self, pk: AttributeValue) -> aws_sdk_dynamodb::types::builders::UpdateBuilder {
        Update::builder().table_name(&self.table).key("pk", pk)
    }

    /// Moves the global totals by `bytes`/`objects`, refusing to grow past `caps`.
    fn global_update(
        &self,
        bytes: i128,
        objects: i128,
        caps: GlobalCaps,
    ) -> Result<Update, StoreError> {
        let mut conditions = Vec::new();
        let mut builder = self
            .update(s(GLOBAL))
            .update_expression("ADD stored_bytes :db, stored_objects :do")
            .expression_attribute_values(":db", n(bytes))
            .expression_attribute_values(":do", n(objects));
        // DynamoDB conditions cannot add; compare with the room left instead.
        if bytes > 0 {
            conditions.push("(attribute_not_exists(stored_bytes) OR stored_bytes <= :room_bytes)");
            builder = builder
                .expression_attribute_values(":room_bytes", n(i128::from(caps.max_bytes) - bytes));
        }
        if objects > 0 {
            conditions
                .push("(attribute_not_exists(stored_objects) OR stored_objects <= :room_objects)");
            builder = builder.expression_attribute_values(
                ":room_objects",
                n(i128::from(caps.max_objects) - objects),
            );
        }
        if !conditions.is_empty() {
            builder = builder.condition_expression(conditions.join(" AND "));
        }
        builder.build().map_err(store_error)
    }

    fn page_from(item: &Item) -> Option<PageRecord> {
        let assets: Vec<AssetEntry> = match get_s(item, "asset_list") {
            Some(json) => serde_json::from_str(&json).ok()?,
            None => Vec::new(),
        };
        Some(PageRecord {
            page_id: get_s(item, "pk")?.strip_prefix("page#")?.to_string(),
            token_sha256: get_s(item, "token_sha256")?,
            key_id: get_s(item, "key_id")?,
            created_at: get_n(item, "created_at")?,
            updated_at: get_n(item, "updated_at")?,
            version: get_n(item, "content_version")?,
            content: Content {
                html_sha256: get_s(item, "html_sha256"),
                assets,
                bytes: get_n(item, "stored_bytes").unwrap_or(0),
                objects: get_n(item, "stored_objects").unwrap_or(0),
            },
        })
    }
}

#[async_trait]
impl Store for DynamoStore {
    async fn put_challenge(&self, challenge: &str, expires_at: i64) -> Result<(), StoreError> {
        self.client
            .put_item()
            .table_name(&self.table)
            .item("pk", s(format!("challenge#{challenge}")))
            .item("expires_at", n(expires_at))
            .send()
            .await
            .map_err(store_error)?;
        Ok(())
    }

    async fn take_challenge(&self, challenge: &str, now: i64) -> Result<bool, StoreError> {
        let result = self
            .client
            .delete_item()
            .table_name(&self.table)
            .key("pk", s(format!("challenge#{challenge}")))
            .condition_expression("expires_at > :now")
            .expression_attribute_values(":now", n(now))
            .send()
            .await;
        match result {
            Ok(_) => Ok(true),
            Err(error) if is_condition_failure(&error) => Ok(false),
            Err(error) => Err(store_error(error)),
        }
    }

    async fn insert_key(&self, key: &KeyRecord) -> Result<bool, StoreError> {
        let result = self
            .client
            .put_item()
            .table_name(&self.table)
            .item("pk", key_key(&key.key_id))
            .item(
                "public_key",
                AttributeValue::B(Blob::new(key.public_key.clone())),
            )
            .item("sign_count", n(key.counter))
            .item("created_at", n(key.created_at))
            .item("live_pages", n(0))
            .condition_expression("attribute_not_exists(pk)")
            .send()
            .await;
        match result {
            Ok(_) => Ok(true),
            Err(error) if is_condition_failure(&error) => Ok(false),
            Err(error) => Err(store_error(error)),
        }
    }

    async fn key(&self, key_id: &str) -> Result<Option<KeyRecord>, StoreError> {
        let output = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("pk", key_key(key_id))
            .consistent_read(true)
            .send()
            .await
            .map_err(store_error)?;
        let Some(item) = output.item() else {
            return Ok(None);
        };
        let public_key = item
            .get("public_key")
            .and_then(|v| v.as_b().ok())
            .map(|blob| blob.as_ref().to_vec())
            .ok_or_else(|| StoreError("key without public key".into()))?;
        Ok(Some(KeyRecord {
            key_id: key_id.to_string(),
            public_key,
            counter: get_n(item, "sign_count").unwrap_or(0),
            created_at: get_n(item, "created_at").unwrap_or(0),
        }))
    }

    async fn advance_counter(&self, key_id: &str, counter: u32) -> Result<bool, StoreError> {
        let result = self
            .client
            .update_item()
            .table_name(&self.table)
            .key("pk", key_key(key_id))
            .update_expression("SET #c = :c")
            .condition_expression("attribute_exists(pk) AND #c < :c")
            .expression_attribute_names("#c", "sign_count")
            .expression_attribute_values(":c", n(counter))
            .send()
            .await;
        match result {
            Ok(_) => Ok(true),
            Err(error) if is_condition_failure(&error) => Ok(false),
            Err(error) => Err(store_error(error)),
        }
    }

    async fn count_request(
        &self,
        key_id: &str,
        kind: RequestKind,
        day: &str,
        max: u32,
    ) -> Result<bool, StoreError> {
        let (counted, other) = match kind {
            RequestKind::Create => ("creates_today", "puts_today"),
            RequestKind::Put => ("puts_today", "creates_today"),
        };
        // Same day: add one below the limit.
        let same_day = self
            .client
            .update_item()
            .table_name(&self.table)
            .key("pk", key_key(key_id))
            .update_expression("ADD #n :one")
            .condition_expression("#d = :day AND (attribute_not_exists(#n) OR #n < :max)")
            .expression_attribute_names("#n", counted)
            .expression_attribute_names("#d", "quota_day")
            .expression_attribute_values(":one", n(1))
            .expression_attribute_values(":day", s(day))
            .expression_attribute_values(":max", n(max))
            .send()
            .await;
        match same_day {
            Ok(_) => return Ok(true),
            Err(error) if is_condition_failure(&error) => {}
            Err(error) => return Err(store_error(error)),
        }
        if max == 0 {
            return Ok(false);
        }
        // Another day (or the first request): start the day's counts over.
        let new_day = self
            .client
            .update_item()
            .table_name(&self.table)
            .key("pk", key_key(key_id))
            .update_expression("SET #d = :day, #n = :one, #o = :zero")
            .condition_expression(
                "attribute_exists(pk) AND (attribute_not_exists(#d) OR #d <> :day)",
            )
            .expression_attribute_names("#n", counted)
            .expression_attribute_names("#o", other)
            .expression_attribute_names("#d", "quota_day")
            .expression_attribute_values(":one", n(1))
            .expression_attribute_values(":zero", n(0))
            .expression_attribute_values(":day", s(day))
            .return_values(ReturnValue::None)
            .send()
            .await;
        match new_day {
            Ok(_) => Ok(true),
            Err(error) if is_condition_failure(&error) => Ok(false),
            Err(error) => Err(store_error(error)),
        }
    }

    async fn insert_page(
        &self,
        page: &PageRecord,
        max_live_per_key: u32,
    ) -> Result<InsertPage, StoreError> {
        let put = Put::builder()
            .table_name(&self.table)
            .item("pk", page_key(&page.page_id))
            .item("token_sha256", s(&page.token_sha256))
            .item("key_id", s(&page.key_id))
            .item("created_at", n(page.created_at))
            .item("updated_at", n(page.updated_at))
            .item("content_version", n(page.version))
            .item("stored_bytes", n(0))
            .item("stored_objects", n(0))
            .condition_expression("attribute_not_exists(pk)")
            .build()
            .map_err(store_error)?;
        let count = self
            .update(key_key(&page.key_id))
            .update_expression("ADD live_pages :one")
            .condition_expression(
                "attribute_exists(pk) AND (attribute_not_exists(live_pages) OR live_pages < :max)",
            )
            .expression_attribute_values(":one", n(1))
            .expression_attribute_values(":max", n(max_live_per_key))
            .build()
            .map_err(store_error)?;
        let result = self
            .client
            .transact_write_items()
            .transact_items(TransactWriteItem::builder().put(put).build())
            .transact_items(TransactWriteItem::builder().update(count).build())
            .send()
            .await;
        match result {
            Ok(_) => Ok(InsertPage::Inserted),
            Err(error) => match failed_conditions(&error).as_deref() {
                Some([true, ..]) => Ok(InsertPage::IdTaken),
                Some([_, true]) => Ok(InsertPage::KeyFull),
                _ => Err(store_error(error)),
            },
        }
    }

    async fn page(&self, page_id: &str) -> Result<Option<PageRecord>, StoreError> {
        let output = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("pk", page_key(page_id))
            .consistent_read(true)
            .send()
            .await
            .map_err(store_error)?;
        match output.item() {
            None => Ok(None),
            Some(item) => Self::page_from(item)
                .map(Some)
                .ok_or_else(|| StoreError("unreadable page item".into())),
        }
    }

    async fn replace_content(
        &self,
        page: &PageRecord,
        new: &Content,
        now: i64,
        caps: GlobalCaps,
    ) -> Result<ReplaceContent, StoreError> {
        let assets = serde_json::to_string(&new.assets).map_err(store_error)?;
        let mut update = self
            .update(page_key(&page.page_id))
            .update_expression(
                "SET asset_list = :assets, stored_bytes = :bytes, stored_objects = :objects, \
                 updated_at = :now, content_version = :next, html_sha256 = :html",
            )
            .condition_expression("content_version = :version")
            .expression_attribute_values(":assets", s(assets))
            .expression_attribute_values(":bytes", n(new.bytes))
            .expression_attribute_values(":objects", n(new.objects))
            .expression_attribute_values(":now", n(now))
            .expression_attribute_values(":version", n(page.version))
            .expression_attribute_values(":next", n(page.version + 1));
        update = match &new.html_sha256 {
            Some(html) => update.expression_attribute_values(":html", s(html)),
            None => update.expression_attribute_values(":html", AttributeValue::Null(true)),
        };
        let update = update.build().map_err(store_error)?;
        let delta_bytes = i128::from(new.bytes) - i128::from(page.content.bytes);
        let delta_objects = i128::from(new.objects) - i128::from(page.content.objects);
        let global = self.global_update(delta_bytes, delta_objects, caps)?;
        let result = self
            .client
            .transact_write_items()
            .transact_items(TransactWriteItem::builder().update(update).build())
            .transact_items(TransactWriteItem::builder().update(global).build())
            .send()
            .await;
        match result {
            Ok(_) => Ok(ReplaceContent::Replaced),
            Err(error) => match failed_conditions(&error).as_deref() {
                Some([true, ..]) => Ok(ReplaceContent::Conflict),
                Some([_, true]) => Ok(ReplaceContent::StorageFull),
                _ => Err(store_error(error)),
            },
        }
    }

    async fn remove_page(&self, page: &PageRecord) -> Result<(), StoreError> {
        let delete = Delete::builder()
            .table_name(&self.table)
            .key("pk", page_key(&page.page_id))
            .build()
            .map_err(store_error)?;
        let release = self
            .update(key_key(&page.key_id))
            .update_expression("ADD live_pages :minus")
            .condition_expression("attribute_exists(pk)")
            .expression_attribute_values(":minus", n(-1))
            .build()
            .map_err(store_error)?;
        let global = self.global_update(
            -i128::from(page.content.bytes),
            -i128::from(page.content.objects),
            GlobalCaps {
                max_bytes: u64::MAX,
                max_objects: u64::MAX,
            },
        )?;
        self.client
            .transact_write_items()
            .transact_items(TransactWriteItem::builder().delete(delete).build())
            .transact_items(TransactWriteItem::builder().update(global).build())
            .transact_items(TransactWriteItem::builder().update(release).build())
            .send()
            .await
            .map_err(store_error)?;
        Ok(())
    }
}
