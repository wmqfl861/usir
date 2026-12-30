// SPDX-License-Identifier: AGPL-3.0-only

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value, json};
use usir_media::content::{
    MAX_IMAGE_PIXELS, MAX_SHOWN_BYTES, SaidFile, file_of, files_of, is_image, is_voice, role_of, small_of,
};
use usir_types::archive::FileRole;
use usir_types::content::{has_place, without_places};

const FILE: &str = "mxc://hs2.usir.test/file";
const SMALL: &str = "mxc://hs2.usir.test/small";

/// `content` with a few of its fields changed.
fn with(mut content: Value, fields: &[(&str, Value)]) -> Value {
    for (pointer, value) in fields {
        let (parent, name) = pointer.rsplit_once('/').unwrap();
        content.pointer_mut(parent).unwrap()[name] = value.clone();
    }
    content
}

fn image() -> Value {
    json!({
        "msgtype": "m.image",
        "body": "北线.jpg",
        "url": FILE,
        "info": {
            "mimetype": "image/jpeg", "w": 1600, "h": 1200, "size": 300_000,
            "thumbnail_url": SMALL,
            "thumbnail_info": { "mimetype": "image/jpeg", "w": 800, "h": 600, "size": 40_000 },
        },
    })
}

/// An `EncryptedFile` at `uri`.
fn encrypted(uri: &str) -> Value {
    json!({
        "v": "v2",
        "url": uri,
        "key": {
            "kty": "oct", "alg": "A256CTR", "ext": true, "key_ops": ["encrypt", "decrypt"],
            "k": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
        },
        "iv": "obLD1OX2BxgAAAAAAAAAAA",
        "hashes": { "sha256": "7GkmIqWHabsMF42o/GPmNyjdNFfgE/qZBNky3rphONM" },
    })
}

#[test]
fn a_file_is_what_its_message_makes_of_it() {
    let voice = json!({ "msgtype": "m.audio", "org.matrix.msc3245.voice": {}, "info": { "size": 9_000 } });
    for (content, role) in [
        (image(), Some(FileRole::Picture)),
        (json!({ "msgtype": "m.video" }), Some(FileRole::Picture)),
        (voice.clone(), Some(FileRole::Voice)),
        // The app has a voice message in memory, but not any file.
        (
            with(voice, &[("/info/size", json!(MAX_SHOWN_BYTES + 1))]),
            Some(FileRole::Document),
        ),
        (json!({ "msgtype": "m.audio" }), Some(FileRole::Document)),
        (json!({ "msgtype": "m.file" }), Some(FileRole::Document)),
        (json!({ "msgtype": "m.text", "url": FILE }), None),
        (json!({ "msgtype": 1, "url": FILE }), None),
        (json!({ "url": FILE }), None),
        (json!("m.image"), None),
    ] {
        assert_eq!(role_of(&content), role, "{content}");
    }
}

#[test]
fn a_message_says_where_its_file_is() {
    let file = file_of(&image()).unwrap();
    assert_eq!((file.uri.as_str(), file.size), (FILE, Some(300_000)));
    assert_eq!(file.secret, None);

    // Of what is encrypted nothing else counts.
    let hidden = with(image(), &[("/file", encrypted("mxc://hs2.usir.test/hidden"))]);
    let file = file_of(&hidden).unwrap();
    assert_eq!(file.uri.as_str(), "mxc://hs2.usir.test/hidden");
    assert!(file.secret.is_some());

    let no_size = with(image(), &[("/info", json!("small"))]);
    assert_eq!(file_of(&no_size).unwrap().size, None);

    for (pointer, value) in [
        ("/msgtype", json!("m.text")),
        ("/url", json!(null)),
        ("/url", json!("https://usir.example/file")),
        ("/url", json!("mxc://hs2.usir.test/../keys")),
        // Without the key it is of no use, also when it says another address.
        ("/file", json!({ "url": FILE })),
        ("/file", with(encrypted(FILE), &[("/key", json!(null))])),
        ("/file", with(encrypted(FILE), &[("/url", json!("file"))])),
    ] {
        let content = with(image(), &[(pointer, value)]);
        assert_eq!(file_of(&content), None, "{content}");
    }
}

/// Whether it is any use to look there is another question.
#[test]
fn a_message_says_whether_an_encrypted_file_is_anywhere() {
    let hidden = |file: Value| with(image(), &[("/url", json!(null)), ("/file", file)]);
    let there = hidden(encrypted(FILE));
    assert!(has_place(&there));
    assert!(has_place(&hidden(json!({ "url": "file" }))));

    let small = with(
        image(),
        &[("/url", json!(null)), ("/info/thumbnail_file", encrypted(SMALL))],
    );
    let without = without_places(there.as_object().unwrap().clone());
    for content in [
        image(),
        small,
        without.into(),
        hidden(json!({ "url": 1 })),
        json!("text"),
    ] {
        assert!(!has_place(&content), "{content}");
    }
}

#[test]
fn only_images_have_a_small_version() {
    let small = small_of(&image()).unwrap();
    assert_eq!((small.uri.as_str(), small.size), (SMALL, Some(40_000)));

    let hidden = with(image(), &[("/info/thumbnail_file", encrypted(SMALL))]);
    assert!(small_of(&hidden).unwrap().secret.is_some());

    for (pointer, value) in [
        ("/msgtype", json!("m.video")),
        ("/msgtype", json!("m.file")),
        ("/info/thumbnail_url", json!(null)),
        ("/info/thumbnail_file", json!({})),
        // The app shows it as a file, not as an image.
        ("/info/mimetype", json!("image/svg+xml")),
    ] {
        let content = with(image(), &[(pointer, value)]);
        assert_eq!(small_of(&content), None, "{content}");
    }
}

#[test]
fn the_app_shows_what_fits_into_the_memory() {
    let size = |bytes: u64| ("/info/size", json!(bytes));
    let sides = |w: Value, h: Value| vec![("/info/w", w), ("/info/h", h)];
    for (fields, is_shown) in [
        (vec![], true),
        (vec![("/info", json!(null))], true),
        (vec![("/info/mimetype", json!("image/png"))], true),
        (vec![("/info/mimetype", json!("image/webp"))], true),
        (vec![("/info/mimetype", json!("image/gif"))], true),
        (vec![("/info/mimetype", json!("image/heic"))], false),
        (vec![("/info/mimetype", json!("text/html"))], false),
        (vec![size(MAX_SHOWN_BYTES)], true),
        (vec![size(MAX_SHOWN_BYTES + 1)], false),
        (sides(json!(MAX_IMAGE_PIXELS / 10_000), json!(10_000)), true),
        (sides(json!(MAX_IMAGE_PIXELS / 10_000 + 1), json!(10_000)), false),
        (sides(json!(u64::MAX), json!(2)), false),
        // Nobody knows.
        (sides(json!(u64::MAX), json!("2")), true),
    ] {
        let content = with(image(), &fields);
        assert_eq!(is_image(&content), is_shown, "{content}");
    }

    let voice = json!({ "msgtype": "m.audio", "org.matrix.msc3245.voice": {}, "info": { "size": MAX_SHOWN_BYTES } });
    assert!(is_voice(&voice));
    assert!(!is_voice(&with(voice, &[size(MAX_SHOWN_BYTES + 1)])));
    assert!(!is_voice(&json!({ "msgtype": "m.audio" })));
}

/// The other phone gives them itself.
#[test]
fn a_message_says_what_files_it_has() {
    let hash = |byte: u8| json!(STANDARD_NO_PAD.encode([byte; 32]));
    let said = |role, size, byte| SaidFile {
        role,
        size,
        sha256: [byte; 32],
    };
    let image = with(
        image(),
        &[
            ("/info/org.usir.sha256", hash(1)),
            ("/info/thumbnail_info/org.usir.sha256", hash(2)),
        ],
    );
    let own = said(FileRole::Picture, 300_000, 1);
    let small = said(FileRole::Small, 40_000, 2);
    let none = Value::Null;
    assert_eq!(files_of(&image), [own, small]);
    for (field, value, files) in [
        ("/url", none.clone(), vec![own, small]),
        ("/info/thumbnail_url", none.clone(), vec![own, small]),
        ("/info/size", none.clone(), vec![small]),
        ("/info/org.usir.sha256", none.clone(), vec![small]),
        ("/info/org.usir.sha256", json!("AAAA"), vec![small]),
        ("/info/thumbnail_info/size", none.clone(), vec![own]),
        ("/info/thumbnail_info/org.usir.sha256", none.clone(), vec![own]),
        ("/info/thumbnail_info", none, vec![own]),
        // Nobody has asked for that one.
        (
            "/info/thumbnail_info/size",
            json!(3 << 20),
            vec![own, said(FileRole::Small, 3 << 20, 2)],
        ),
        ("/info/thumbnail_info/size", json!((3 << 20) + 1), vec![own]),
        // The app does not show these.
        ("/info/mimetype", json!("image/tiff"), vec![own]),
        ("/msgtype", json!("m.video"), vec![own]),
        ("/msgtype", json!("m.file"), vec![said(FileRole::Document, 300_000, 1)]),
        ("/msgtype", json!("m.text"), vec![]),
    ] {
        assert_eq!(
            files_of(&with(image.clone(), &[(field, value.clone())])),
            files,
            "{field}: {value}"
        );
    }
}
