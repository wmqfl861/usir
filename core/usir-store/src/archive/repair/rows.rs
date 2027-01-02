// SPDX-License-Identifier: AGPL-3.0-only

//! Reads the rows that stand in a page:
//! <https://www.sqlite.org/fileformat2.html#b_tree_pages>.
//!
//! What SQLite wrote reads well. Whatever does not is left out.

use std::io;

use rusqlite::types::Value;

use super::pages::{PAGE, Pages, USABLE, word};

/// The kinds of pages that have rows in them, by their first byte. One that
/// only leads on to the pages of a table has none.
const TABLE: u8 = 0x0d;
const INDEX: u8 = 0x0a;
const INDEX_LEADING_ON: u8 = 0x02;

/// How long the header of the file is, before that of the first page.
const FILE_HEADER: usize = 100;

/// The page that begins 1 GiB into the file.
const LOCK: u32 = 0x4000_0000 / PAGE as u32 + 1;

/// A row of a table, or an entry of an index. A table without row IDs looks
/// like an index.
pub(super) struct Row {
    /// `None` in an index.
    pub(super) id: Option<i64>,
    pub(super) columns: Vec<Value>,
}

/// The rows in the page `number`. `None` when the page is lost; a row that goes
/// on in a lost one is missing.
pub(super) fn rows(pages: &Pages, number: u32) -> io::Result<Option<Vec<Row>>> {
    let mut rows = Vec::new();
    // SQLite never writes the page with the bytes by which it locks the file.
    if number == LOCK {
        return Ok(Some(rows));
    }
    let Some(page) = pages.read(number)? else {
        return Ok(None);
    };
    if is_map(number) {
        return Ok(Some(rows));
    }
    let start = if number == 1 { FILE_HEADER } else { 0 };
    let kind = page[start];
    let (cells, leads_on) = match kind {
        TABLE | INDEX => (start + 8, 0),
        INDEX_LEADING_ON => (start + 12, 4),
        _ => return Ok(Some(rows)),
    };
    let usable = &page[..USABLE];
    let count = short(usable, start + 3).unwrap_or(0);
    for cell in 0..count {
        let Some(mut at) = short(usable, cells + 2 * cell) else {
            break;
        };
        at += leads_on;
        let Some(size) = varint(usable, &mut at) else { continue };
        let id = match kind {
            // A negative one is written as if it were a very large one.
            TABLE => match varint(usable, &mut at) {
                Some(id) => Some(id.cast_signed()),
                None => continue,
            },
            _ => None,
        };
        let Some(record) = record(pages, usable, at, size, kind == TABLE)? else {
            continue;
        };
        rows.extend(columns(&record).map(|columns| Row { id, columns }));
    }
    Ok(Some(rows))
}

/// How many pages there are from one that only says of others where they belong
/// to the next. It comes before those others, and has five bytes for each.
const MAPPED: u32 = USABLE as u32 / 5 + 1;

/// Whether the page `number` only says of others where they belong.
fn is_map(number: u32) -> bool {
    number >= 2 && (number - 2).is_multiple_of(MAPPED)
}

/// Whether no page is missing at the end of the file, for one that has lost the
/// first page, which would say so: the page that says where the last ones
/// belong would know of more. `false` when that does not know either.
pub(super) fn has_its_end(pages: &Pages) -> io::Result<bool> {
    let last = pages.count();
    let nth = last.saturating_sub(2) % MAPPED;
    // Such a page is not the last one, and one that is full has seen no end.
    if last <= 2 || nth == 0 || nth == MAPPED - 1 {
        return Ok(false);
    }
    let map = pages.read(last - nth)?;
    let after = 5 * nth as usize..5 * (MAPPED as usize - 1);
    Ok(map.is_some_and(|map| map[after].iter().all(|byte| *byte == 0)))
}

/// Whether the page `number` had other ones of its table or index below it. In
/// a table with row IDs it had no rows then.
pub(super) fn leads_on(pages: &Pages, number: u32) -> io::Result<bool> {
    for map in (2..=pages.count()).step_by(MAPPED as usize) {
        let Some(says) = pages.read(map)? else { continue };
        let entries = says[..5 * (MAPPED as usize - 1)].chunks(5);
        // What it says of pages after the end can be from earlier.
        let mut entries = entries.take((pages.count() - map) as usize);
        if entries.any(|entry| entry[0] == 5 && word(entry, 1) == number) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Where a page belongs.
pub(super) enum Place {
    /// Nothing is there that anybody needs, or only SQLite.
    Free,
    /// To the table or the index that has its root on this page.
    Tree(u32),
    /// What would say so is lost, too.
    Unknown,
}

/// Where the page `number` belongs, whether it can be read or not.
pub(super) fn place(pages: &Pages, mut number: u32) -> io::Result<Place> {
    // Every step leads to another page.
    for _ in 0..pages.count() {
        // The first page is the root of SQLite's list of the tables.
        if number <= 1 || number == LOCK || is_map(number) {
            return Ok(Place::Free);
        }
        let nth = (number - 2) % MAPPED;
        let Some(map) = pages.read(number - nth)? else { break };
        let at = 5 * (nth as usize - 1);
        // The first: a root; free; and those that belong to another page.
        match map[at] {
            1 => return Ok(Place::Tree(number)),
            2 => return Ok(Place::Free),
            3..=5 => number = word(&map, at + 1),
            _ => break,
        }
    }
    Ok(Place::Unknown)
}

/// A record of `size` bytes that begins at `at`. What the cell has no room for
/// is on pages that only it has, each of which begins with the number of the
/// next.
fn record(pages: &Pages, page: &[u8], at: usize, size: u64, is_table: bool) -> io::Result<Option<Vec<u8>>> {
    // More than the file has it cannot be.
    if size > u64::from(pages.count()) * PAGE as u64 {
        return Ok(None);
    }
    let size = usize::try_from(size).unwrap_or(usize::MAX);
    let here = in_the_cell(size, is_table);
    let Some(begin) = page.get(at..at + here) else {
        return Ok(None);
    };
    let mut record = begin.to_vec();
    let mut next = page.get(at + here..at + here + 4).map_or(0, |next| word(next, 0));
    while record.len() < size {
        let more = match next {
            0 => None,
            next => pages.read(next)?,
        };
        let Some(more) = more else { return Ok(None) };
        next = word(&more, 0);
        let rest = (size - record.len()).min(USABLE - 4);
        record.extend_from_slice(&more[4..4 + rest]);
    }
    Ok(Some(record))
}

/// How many of the `size` bytes of a record are in the cell.
fn in_the_cell(size: usize, is_table: bool) -> usize {
    let most = if is_table {
        USABLE - 35
    } else {
        (USABLE - 12) * 64 / 255 - 23
    };
    if size <= most {
        return size;
    }
    let least = (USABLE - 12) * 32 / 255 - 23;
    let some = least + (size - least) % (USABLE - 4);
    if some <= most { some } else { least }
}

/// The columns of a record: first the kind of each, then what is in them.
fn columns(record: &[u8]) -> Option<Vec<Value>> {
    let mut at = 0;
    let mut content = usize::try_from(varint(record, &mut at)?).ok()?;
    let kinds = record.get(..content)?;
    let mut columns = Vec::new();
    while at < kinds.len() {
        let kind = varint(kinds, &mut at)?;
        let size = match kind {
            0 | 8 | 9 => 0,
            1..=4 => usize::try_from(kind).ok()?,
            5 => 6,
            6 | 7 => 8,
            10 | 11 => return None,
            _ => usize::try_from((kind - 12) / 2).ok()?,
        };
        let bytes = record.get(content..content.checked_add(size)?)?;
        content += size;
        columns.push(match kind {
            0 => Value::Null,
            8 => Value::Integer(0),
            9 => Value::Integer(1),
            1..=6 => Value::Integer(integer(bytes)),
            7 => Value::Real(f64::from_bits(integer(bytes).cast_unsigned())),
            _ if kind.is_multiple_of(2) => Value::Blob(bytes.to_vec()),
            _ => Value::Text(String::from_utf8(bytes.to_vec()).ok()?),
        });
    }
    Some(columns)
}

/// A number of up to eight bytes, the highest first.
fn integer(bytes: &[u8]) -> i64 {
    let is_negative = bytes.first().is_some_and(|first| first & 0x80 != 0);
    let start = if is_negative { -1 } else { 0 };
    bytes.iter().fold(start, |number, byte| number << 8 | i64::from(*byte))
}

fn short(bytes: &[u8], at: usize) -> Option<usize> {
    let both = bytes.get(at..at + 2)?;
    Some(usize::from(both[0]) << 8 | usize::from(both[1]))
}

/// A number of SQLite's own kind, of up to nine bytes. `at` moves behind it.
fn varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut number = 0;
    for count in 1..=9 {
        let byte = *bytes.get(*at)?;
        *at += 1;
        if count == 9 {
            return Some(number << 8 | u64::from(byte));
        }
        number = number << 7 | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            break;
        }
    }
    Some(number)
}
