//! The videos of a `.pinkha` file. One can be larger than memory: its bytes
//! go from file to file, a chunk at a time, on the way out and on the way in.
//!
//! ```json
//! { "format": …, "leaves": […], "videos": { "clip-1f3a9c02.mp4": ["base 64", …] } }
//! ```
//!
//! An app that does not know them skips them, reads `version`, and says that
//! it has to be updated.

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::de::{DeserializeSeed, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserializer, Serialize};

use crate::application::error::PinkhaError;
use crate::domain::video;

/// A multiple of 3, so that only the last chunk is padded.
const CHUNK: usize = 48 * 1024;

/// What `bytes` weigh once written, a little rounded up.
pub fn written_size(bytes: u64) -> u64 {
    bytes / 3 * 4 + bytes / CHUNK as u64 * 3 + 1024
}

/// Writes `bundle` with the files of `videos`: their name, and where they are.
pub fn write<T: Serialize>(
    bundle: &T,
    videos: &[(String, PathBuf)],
    destination: &Path,
) -> Result<(), PinkhaError> {
    let mut json = serde_json::to_vec(bundle)?;
    let mut out = BufWriter::new(File::create(destination)?);
    if videos.is_empty() {
        out.write_all(&json)?;
        return Ok(out.flush()?);
    }
    json.pop();
    out.write_all(&json)?;
    out.write_all(b",\"videos\":{")?;
    for (rank, (name, path)) in videos.iter().enumerate() {
        if rank > 0 {
            out.write_all(b",")?;
        }
        serde_json::to_writer(&mut out, name)?;
        out.write_all(b":[")?;
        write_chunks(&mut File::open(path)?, &mut out)?;
        out.write_all(b"]")?;
    }
    out.write_all(b"}}")?;
    Ok(out.flush()?)
}

fn write_chunks(source: &mut File, out: &mut impl Write) -> io::Result<()> {
    let mut is_first = true;
    loop {
        let mut chunk = Vec::with_capacity(CHUNK);
        source.take(CHUNK as u64).read_to_end(&mut chunk)?;
        if chunk.is_empty() {
            return Ok(());
        }
        if !is_first {
            out.write_all(b",")?;
        }
        is_first = false;
        write!(out, "\"{}\"", STANDARD.encode(&chunk))?;
    }
}

/// Copies the videos of the file at `source` into `folder`, under new names:
/// the name each had in the bundle, and its new one.
pub fn read(source: &Path, folder: &Path) -> Result<HashMap<String, String>, PinkhaError> {
    let mut saved = HashMap::new();
    let mut json = serde_json::Deserializer::from_reader(BufReader::new(File::open(source)?));
    let read = Bundle {
        folder,
        saved: &mut saved,
    }
    .deserialize(&mut json);
    if let Err(error) = read {
        for name in saved.values() {
            let _ = std::fs::remove_file(folder.join(name));
        }
        return Err(PinkhaError::InvalidOperation(format!(
            "the videos of this file cannot be read: {error}"
        )));
    }
    Ok(saved)
}

struct Bundle<'a> {
    folder: &'a Path,
    saved: &'a mut HashMap<String, String>,
}

impl<'de> DeserializeSeed<'de> for Bundle<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Bundle<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a shared leaf")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            if key == "videos" {
                map.next_value_seed(Videos {
                    folder: self.folder,
                    saved: self.saved,
                })?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

struct Videos<'a> {
    folder: &'a Path,
    saved: &'a mut HashMap<String, String>,
}

impl<'de> DeserializeSeed<'de> for Videos<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Videos<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("videos by name")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(name) = map.next_key::<String>()? {
            let fresh = video::fresh_name(&name);
            let file = File::create(self.folder.join(&fresh)).map_err(A::Error::custom)?;
            self.saved.insert(name, fresh);
            map.next_value_seed(Chunks(BufWriter::new(file)))?;
        }
        Ok(())
    }
}

struct Chunks(BufWriter<File>);

impl<'de> DeserializeSeed<'de> for Chunks {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Chunks {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a video in chunks")
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut chunks: A) -> Result<(), A::Error> {
        while let Some(chunk) = chunks.next_element::<String>()? {
            let bytes = STANDARD.decode(chunk).map_err(A::Error::custom)?;
            self.0.write_all(&bytes).map_err(A::Error::custom)?;
        }
        self.0.flush().map_err(A::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn folder() -> Result<PathBuf, PinkhaError> {
        let folder = std::env::temp_dir().join(format!("pinkha-videos-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    #[test]
    fn videos_come_back_byte_for_byte_whatever_their_size() -> Result<(), PinkhaError> {
        let folder = folder()?;
        let bundle = serde_json::json!({ "version": 12, "leaves": ["\"videos\":{"] });
        for size in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK + 7] {
            let bytes: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
            let (first, second) = (folder.join("a.mp4"), folder.join("b.mov"));
            std::fs::write(&first, &bytes)?;
            std::fs::write(&second, b"other")?;
            let file = folder.join("leaf.pinkha");
            let videos = [("a.mp4".into(), first), ("b.mov".into(), second)];
            write(&bundle, &videos, &file)?;
            assert!(std::fs::metadata(&file)?.len() <= written_size(size as u64) + 2048);
            let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&file)?)?;
            assert_eq!(json["version"], 12);

            let saved = read(&file, &folder)?;
            assert_eq!(saved.len(), 2);
            assert_ne!(saved["a.mp4"], "a.mp4");
            assert_eq!(std::fs::read(folder.join(&saved["a.mp4"]))?, bytes);
            assert_eq!(std::fs::read(folder.join(&saved["b.mov"]))?, b"other");
        }
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn a_damaged_file_leaves_nothing_behind() -> Result<(), PinkhaError> {
        let folder = folder()?;
        let file = folder.join("leaf.pinkha");
        std::fs::write(&file, r#"{"videos":{"a.mp4":["AAAA","not base 64"]}}"#)?;
        assert!(read(&file, &folder).is_err());
        assert_eq!(std::fs::read_dir(&folder)?.count(), 1);
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
