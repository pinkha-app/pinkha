//! Sending one leaf to someone else: a `.pinkha` file, or its text.
//!
//! The use cases live in `application::use_cases::share`; this layer owns
//! the files — reading and writing the bundle, and moving cover images in
//! and out of the covers directory the app passes in.

use std::collections::HashMap;
use std::fs;
use std::io::BufReader;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use uuid::Uuid;

use super::validation::{parse_uuid, validate_string};
use super::{PinkhaApi, PinkhaError};
use crate::application::error::PinkhaError as CoreError;
use crate::application::use_cases::{self, LeafBundle, is_local_cover};
use crate::domain::{pdf, video};
use crate::infrastructure::bundle_videos;

/// A shared leaf carries its images as originals (author's choice): a few
/// phone photos weigh tens of MB once in base 64. Above this, the file is
/// refused before it is read into memory.
const MAX_BUNDLE_BYTES: u64 = 256 * 1024 * 1024;

/// Of a shared file, for the leaves themselves.
const ROOM_FOR_TEXT: u64 = 8 * 1024 * 1024;

/// The extension a received cover keeps, if it looks like one.
fn cover_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((_, ext))
            if (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            ext
        }
        _ => "jpg",
    }
}

impl PinkhaApi {
    /// Writes `leaf_id`, its sub-pages and their cover images to
    /// `dest_path` as a `.pinkha` file. Covers are read from `covers_dir`;
    /// one that is missing on disk is left out, not an error.
    ///
    /// A video that would make the file larger than a Pinkha opens stays
    /// behind: its block travels without it. Returns the titles of those.
    pub fn export_leaf_bundle(
        &self,
        leaf_id: String,
        dest_path: String,
        covers_dir: String,
        images_dir: String,
    ) -> Result<Vec<String>, PinkhaError> {
        validate_string(&dest_path, "dest_path")?;
        validate_string(&covers_dir, "covers_dir")?;
        validate_string(&images_dir, "images_dir")?;
        let id = parse_uuid(&leaf_id)?;
        let mut bundle = use_cases::collect_bundle(&self.uow(), id).map_err(PinkhaError::from)?;
        for leaf in &bundle.leaves {
            if let Some(cover) = leaf.cover.as_deref().filter(|c| is_local_cover(c))
                && let Ok(bytes) = fs::read(Path::new(&covers_dir).join(cover))
            {
                bundle
                    .covers
                    .insert(cover.to_string(), STANDARD.encode(bytes));
            }
        }
        for file in use_cases::image_files(&bundle) {
            if is_local_cover(&file)
                && let Ok(bytes) = fs::read(Path::new(&images_dir).join(&file))
            {
                bundle.images.insert(file, STANDARD.encode(bytes));
            }
        }
        let carried: usize = bundle
            .covers
            .values()
            .chain(bundle.images.values())
            .map(String::len)
            .sum();
        let mut room = MAX_BUNDLE_BYTES.saturating_sub(carried as u64 + ROOM_FOR_TEXT);
        let (mut videos, mut left_out) = (Vec::new(), Vec::new());
        for file in use_cases::video_files(&bundle) {
            let path = Path::new(&images_dir).join(&file);
            let Some(size) = fs::metadata(&path).ok().filter(|_| is_local_cover(&file)) else {
                continue;
            };
            let size = bundle_videos::written_size(size.len());
            if size > room {
                left_out.push(video::title(&file).to_string());
                continue;
            }
            room -= size;
            videos.push((file, path));
        }
        bundle_videos::write(&bundle, &videos, Path::new(&dest_path))?;
        Ok(left_out)
    }

    /// Imports a `.pinkha` file as a fresh copy and returns the id of its
    /// root leaf. Its covers are saved in `covers_dir` under new names, so a
    /// received file can never overwrite an image the library already uses.
    pub fn import_leaf_bundle(
        &self,
        source_path: String,
        covers_dir: String,
        images_dir: String,
    ) -> Result<String, PinkhaError> {
        validate_string(&source_path, "source_path")?;
        validate_string(&covers_dir, "covers_dir")?;
        validate_string(&images_dir, "images_dir")?;
        let size = fs::metadata(&source_path).map_err(CoreError::from)?.len();
        if size > MAX_BUNDLE_BYTES {
            return Err(CoreError::InvalidOperation(format!(
                "this file is too large to be a shared leaf ({size} bytes)"
            ))
            .into());
        }
        // Not read whole: most of it can be videos, which are skipped here.
        let file = fs::File::open(&source_path).map_err(CoreError::from)?;
        let bundle: LeafBundle = serde_json::from_reader(BufReader::new(file)).map_err(|e| {
            CoreError::InvalidOperation(format!("not a readable Pinkha leaf file: {e}"))
        })?;
        use_cases::check_bundle(&bundle).map_err(PinkhaError::from)?;

        let mut saved = HashMap::new();
        if !bundle.covers.is_empty() {
            fs::create_dir_all(&covers_dir).map_err(CoreError::from)?;
        }
        for (name, data) in &bundle.covers {
            // A cover that does not decode is dropped; the leaf still arrives.
            let Ok(image) = STANDARD.decode(data) else {
                continue;
            };
            let fresh = format!("{}.{}", Uuid::new_v4(), cover_extension(name));
            fs::write(Path::new(&covers_dir).join(&fresh), image).map_err(CoreError::from)?;
            saved.insert(name.clone(), fresh);
        }
        let mut saved_images = HashMap::new();
        if !bundle.images.is_empty() {
            fs::create_dir_all(&images_dir).map_err(CoreError::from)?;
        }
        for (name, data) in &bundle.images {
            let Ok(image) = STANDARD.decode(data) else {
                continue;
            };
            let extension = cover_extension(name);
            let fresh = if extension.eq_ignore_ascii_case("pdf") {
                pdf::fresh_name(name)
            } else {
                format!("{}.{extension}", Uuid::new_v4())
            };
            fs::write(Path::new(&images_dir).join(&fresh), image).map_err(CoreError::from)?;
            saved_images.insert(name.clone(), fresh);
        }
        if !use_cases::video_files(&bundle).is_empty() {
            fs::create_dir_all(&images_dir).map_err(CoreError::from)?;
            saved_images.extend(bundle_videos::read(
                Path::new(&source_path),
                Path::new(&images_dir),
            )?);
        }
        let root = use_cases::import_bundle(&self.uow(), bundle, &saved, &saved_images)
            .map_err(PinkhaError::from)?;
        Ok(root.to_string())
    }

    /// The leaf as Markdown, for apps that are not Pinkha.
    pub fn export_leaf_markdown(&self, leaf_id: String) -> Result<String, PinkhaError> {
        let id = parse_uuid(&leaf_id)?;
        use_cases::export_leaf_markdown(&self.uow(), id).map_err(PinkhaError::from)
    }
}
