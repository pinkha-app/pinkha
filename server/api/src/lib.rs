//! `pinkha-api`: the publishing API of Pinkha. Contract:
//! `utilities/docs/PUBLISH-API.md`; wire types: the `publish-api` crate.
//!
//! Hexagonal: `domain` (ids, dates) and `application` (ports, use cases) know
//! nothing of AWS; `infrastructure` holds DynamoDB, S3, App Attest and the
//! in-memory adapters; `interface` is the axum router.

pub mod application;
pub mod config;
pub mod domain;
pub mod infrastructure;
pub mod interface;
