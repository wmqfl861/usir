// SPDX-License-Identifier: AGPL-3.0-only

//! Reading the C7 test vectors of `contracts/testvectors/`.

use std::path::PathBuf;

use serde_json::Value as Json;

/// A file of `contracts/testvectors/`.
pub fn load(rel: &str) -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/testvectors")
        .join(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let data: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(data["format"], "usir-testvectors-v1", "{rel}");
    data
}

/// The cases of a section.
pub fn cases<'a>(data: &'a Json, section: &str) -> &'a [Json] {
    data[section]
        .as_array()
        .unwrap_or_else(|| panic!("no section {section}"))
}

/// A field of a case that is a string.
pub fn text<'a>(case: &'a Json, field: &str) -> &'a str {
    case[field]
        .as_str()
        .unwrap_or_else(|| panic!("{}: no {field}", case["id"]))
}

/// The name of a case.
pub fn id(case: &Json) -> &str {
    text(case, "id")
}

/// Bytes from hexadecimal digits.
pub fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// Bytes as hexadecimal digits.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
