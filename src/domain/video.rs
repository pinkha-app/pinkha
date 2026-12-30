//! The files of a video block.

use super::named_file;

/// What both iOS plays and Obsidian shows.
const EXTENSIONS: [&str; 3] = ["mp4", "mov", "m4v"];

pub fn is_video(path: &str) -> bool {
    named_file::extension(path, &EXTENSIONS).is_some()
}

/// The name to show.
pub fn title(file: &str) -> &str {
    named_file::title(file, &EXTENSIONS)
}

/// A name no other file has, from the one the video came with. Its extension
/// stays: the player goes by it.
pub fn fresh_name(original: &str) -> String {
    let extension = named_file::extension(original, &EXTENSIONS).unwrap_or(EXTENSIONS[0]);
    named_file::fresh(title(original), extension, "Video")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_keeps_its_name_and_its_kind() {
        for (original, shown, end) in [
            ("Anniversaire 2024.MOV", "Anniversaire 2024", ".mov"),
            ("Folder/IMG_0012.mp4", "IMG_0012", ".mp4"),
            ("clip", "clip", ".mp4"),
            ("", "Video", ".mp4"),
        ] {
            let fresh = fresh_name(original);
            assert_eq!(title(&fresh), shown, "{original}");
            assert!(fresh.ends_with(end), "{fresh}");
            assert!(is_video(&fresh));
        }
        assert!(!is_video("a.webm"));
        assert!(!is_video(".mp4"));
    }
}
