// SPDX-License-Identifier: AGPL-3.0-only

//! What the names of files say about them, and the names of pictures.

use crate::picture::Kind;

/// What names of pictures end in.
const PICTURES: [&str; 14] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "dng",
];

/// The media type of the files whose names end so. Not here are those that a
/// browser would run, such as web pages: for the server they are only bytes.
const MEDIA_TYPES: [(&str, &str); 45] = [
    ("3gp", "video/3gpp"),
    ("7z", "application/x-7z-compressed"),
    ("aac", "audio/aac"),
    ("amr", "audio/amr"),
    ("apk", "application/vnd.android.package-archive"),
    ("avi", "video/x-msvideo"),
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("csv", "text/csv"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("epub", "application/epub+zip"),
    ("flac", "audio/flac"),
    ("gif", "image/gif"),
    ("gz", "application/gzip"),
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    ("ics", "text/calendar"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("json", "application/json"),
    ("m4a", "audio/mp4"),
    ("m4v", "video/mp4"),
    ("md", "text/markdown"),
    ("mkv", "video/matroska"),
    ("mov", "video/quicktime"),
    ("mp3", "audio/mpeg"),
    ("mp4", "video/mp4"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/ogg"),
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("ppt", "application/vnd.ms-powerpoint"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("rar", "application/vnd.rar"),
    ("rtf", "application/rtf"),
    ("tar", "application/x-tar"),
    ("txt", "text/plain"),
    ("vcf", "text/vcard"),
    ("wav", "audio/wav"),
    ("webm", "video/webm"),
    ("webp", "image/webp"),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("zip", "application/zip"),
];

/// Bytes of which nobody says what they are.
pub(crate) const ANYTHING: &str = "application/octet-stream";

/// The media type of a file with this name.
pub(crate) fn media_type(name: &str) -> &'static str {
    let ending = ending(name).map(|(_, ending)| ending);
    let known = ending.and_then(|ending| MEDIA_TYPES.iter().find(|(known, _)| *known == ending));
    known.map_or(ANYTHING, |(_, media_type)| media_type)
}

/// Whether a file with this name is a picture of a kind that this can read, as
/// far as the name tells.
pub(crate) fn is_picture(name: &str) -> bool {
    let media_type = media_type(name);
    Kind::ALL.iter().any(|kind| kind.media_type() == media_type)
}

/// The name of a picture that is of this `kind` now, and had the name `name`
/// before.
pub(crate) fn of_picture(name: &str, kind: Kind) -> String {
    let now = kind.ending();
    match ending(name) {
        Some((_, before)) if is_of(&before, kind) => name.to_owned(),
        Some((rest, before)) if PICTURES.contains(&before.as_str()) => format!("{rest}.{now}"),
        _ => format!("{name}.{now}"),
    }
}

fn is_of(ending: &str, kind: Kind) -> bool {
    let media_type = media_type(&format!(".{ending}"));
    media_type == kind.media_type()
}

/// What `name` ends in, in small letters, and what comes before the dot.
fn ending(name: &str) -> Option<(&str, String)> {
    let (rest, ending) = name.rsplit_once('.')?;
    Some((rest, ending.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_says_what_a_file_is() {
        for (name, expected) in [
            ("report.pdf", "application/pdf"),
            ("报告.最终版.PDF", "application/pdf"),
            (".zip", "application/zip"),
            ("a.docx", MEDIA_TYPES[10].1),
            // A browser would run these.
            ("page.html", ANYTHING),
            ("drawing.svg", ANYTHING),
            ("pdf", ANYTHING),
            ("report.pdf ", ANYTHING),
            ("report.", ANYTHING),
            ("", ANYTHING),
        ] {
            assert_eq!(media_type(name), expected, "{name}");
            assert!(!is_picture(name), "{name}");
        }
        assert!(MEDIA_TYPES.is_sorted_by_key(|(ending, _)| ending));
        for kind in [Kind::Jpeg, Kind::Png, Kind::Gif, Kind::WebP] {
            let name = format!("a.{}", kind.ending());
            assert_eq!(media_type(&name), kind.media_type());
            assert!(is_picture(&name), "{name}");
        }
    }

    #[test]
    fn a_picture_is_called_what_it_is_now() {
        for (name, kind, expected) in [
            ("IMG_1.HEIC", Kind::Jpeg, "IMG_1.jpg"),
            ("a.b.png", Kind::Jpeg, "a.b.jpg"),
            ("a.JPEG", Kind::Jpeg, "a.JPEG"),
            ("a.jpg", Kind::Png, "a.png"),
            // What comes after the dot is part of the name.
            ("Dr. No", Kind::Jpeg, "Dr. No.jpg"),
            ("v1.2", Kind::Png, "v1.2.png"),
            ("image", Kind::WebP, "image.webp"),
            ("", Kind::Gif, ".gif"),
        ] {
            assert_eq!(of_picture(name, kind), expected, "{name}");
        }
    }
}
