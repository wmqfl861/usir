// SPDX-License-Identifier: AGPL-3.0-only

//! What programs write into a profile besides the colours says `hidden` here.

use usir_media::profile::bare;

/// What stands in a profile under a name.
pub type Thing = (&'static [u8; 4], Vec<u8>);

/// A value of this kind.
pub fn value(kind: &[u8; 4], says: &[u8]) -> Vec<u8> {
    [&kind[..], &[0; 4], says].concat()
}

/// A colour, or the numbers of a curve.
fn numbers(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_be_bytes()).collect()
}

/// A profile of the version `major` with `things` in it, for `space`.
pub fn profile(major: u8, space: &[u8; 4], things: &[Thing]) -> Vec<u8> {
    let mut header = [*b"hidd"; 32].concat();
    header[8..10].copy_from_slice(&[major, 0x20]);
    header[12..16].copy_from_slice(b"mntr");
    header[16..20].copy_from_slice(space);
    header[20..24].copy_from_slice(b"XYZ ");
    // Christmas Eve of 2026, a quarter to ten.
    header[24..36].copy_from_slice(&[7, 234, 0, 12, 0, 24, 0, 21, 0, 45, 0, 7]);
    header[36..40].copy_from_slice(b"acsp");
    header[64..68].copy_from_slice(&[0, 0, 0, 1]);
    let mut table = numbers(&[things.len() as u32]);
    let mut values = Vec::new();
    let first = header.len() + 4 + 12 * things.len();
    for (name, value) in things {
        table.extend_from_slice(*name);
        table.extend(numbers(&[(first + values.len()) as u32, value.len() as u32]));
        values.extend_from_slice(value);
        values.resize(values.len().next_multiple_of(4), 0);
    }
    let mut profile = [header, table, values].concat();
    let length = profile.len() as u32;
    profile[..4].copy_from_slice(&length.to_be_bytes());
    profile
}

/// What it takes to show the colours of `space`, with a curve of so many
/// `steps`.
pub fn needed(space: &[u8; 4], steps: usize) -> Vec<Thing> {
    let color = |number| value(b"XYZ ", &numbers(&[number, 0x10000, 0xd32d]));
    let curve = [numbers(&[steps as u32]), [1, 2].repeat(steps)].concat();
    let curve = value(b"curv", &curve);
    let mut things = vec![(b"wtpt", color(0xf6d6))];
    match space {
        b"GRAY" => things.push((b"kTRC", curve)),
        b"CMYK" => things.extend([
            (b"A2B0", table(b"mft1", [4, 3, 2], [256, 256])),
            (b"A2B1", table(b"mft2", [4, 3, 2], [2, 3])),
            (b"A2B2", table(b"mft2", [4, 3, 1], [2, 2])),
            (b"B2A0", table(b"mft2", [3, 4, 2], [2, 2])),
            (b"B2A1", table(b"mft2", [3, 4, 2], [3, 2])),
            (b"B2A2", table(b"mft2", [3, 4, 2], [2, 2])),
            (b"gamt", table(b"mft2", [3, 1, 2], [2, 2])),
        ]),
        _ => things.extend([
            (b"chad", value(b"sf32", &[5; 36])),
            (b"rXYZ", color(0x6fa0)),
            (b"gXYZ", color(0x6297)),
            (b"bXYZ", color(0x249f)),
            (b"rTRC", curve.clone()),
            (b"gTRC", curve.clone()),
            (b"bTRC", curve),
            (b"cicp", value(b"cicp", &[12, 13, 0, 1])),
        ]),
    }
    things
}

/// Which colours are meant by which of so many `[colours, results, steps]`,
/// with so many `steps` before and after.
fn table(kind: &[u8; 4], [colors, results, grid]: [u8; 3], steps: [u16; 2]) -> Vec<u8> {
    let size = if kind == b"mft1" { 1 } else { 2 };
    let [colors_, results_, grid_] = [colors, results, grid].map(usize::from);
    let count =
        usize::from(steps[0]) * colors_ + grid_.pow(colors.into()) * results_ + usize::from(steps[1]) * results_;
    let mut says = [&[colors, results, grid, 0][..], &[3; 36]].concat();
    if size == 2 {
        says.extend(steps.map(u16::to_be_bytes).concat());
    }
    says.extend(vec![4; size * count]);
    value(kind, &says)
}

/// The same as programs write it: with words, and with what is only about the
/// device.
pub fn written(major: u8, space: &[u8; 4], steps: usize) -> Vec<u8> {
    let mut things = vec![
        (b"desc", value(b"desc", b"\0\0\0\x07hidden\0")),
        (b"cprt", value(b"text", b"hidden\0")),
        (b"dmnd", value(b"desc", b"\0\0\0\x07hidden\0")),
    ];
    let needed = needed(space, steps).into_iter();
    things.extend(needed.map(|(name, value)| (name, [&value[..], b"hidden"].concat())));
    things.extend([
        (b"mmod", value(b"mmod", b"hidden")),
        (b"vcgt", value(b"vcgt", b"hidden")),
        (b"targ", value(b"text", b"hidden\0")),
    ]);
    profile(major, space, &things)
}

/// The names in a profile, and what stands there.
fn things(profile: &[u8]) -> Vec<(String, Vec<u8>)> {
    let number = |at: usize| u32::from_be_bytes(profile[at..at + 4].try_into().unwrap()) as usize;
    assert_eq!(number(0), profile.len());
    let table = (0..number(128)).map(|number| 132 + 12 * number);
    let thing = |at: usize| {
        let name = String::from_utf8(profile[at..at + 4].to_vec()).unwrap();
        assert!(number(at + 4).is_multiple_of(4));
        (name, profile[number(at + 4)..][..number(at + 8)].to_vec())
    };
    table.map(thing).collect()
}

fn has(profile: &[u8], part: &[u8]) -> bool {
    profile.windows(part.len()).any(|window| window == part)
}

#[test]
fn a_profile_has_only_what_its_colors_mean() {
    for (space, name) in [(b"RGB ", "RGB"), (b"GRAY", "GRAY"), (b"CMYK", "CMYK")] {
        for major in [2, 4] {
            let old = written(major, space, 5);
            let new = bare(&[&old[..], b"hidden"].concat(), space).unwrap();
            assert!(!has(&new, b"hidd"));
            // What it is about, and nothing of when it was made.
            let mut header = [0; 128];
            header[..4].copy_from_slice(&(new.len() as u32).to_be_bytes());
            header[8..10].copy_from_slice(&[major, 0x20]);
            header[12..24].copy_from_slice(&old[12..24]);
            header[24..36].copy_from_slice(&[7, 208, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
            header[36..40].copy_from_slice(b"acsp");
            header[67] = 1;
            header[68..80].copy_from_slice(&numbers(&[0xf6d6, 0x10000, 0xd32d]));
            assert_eq!(new[..128], header);

            let mut new = things(&new).into_iter();
            let texts = [new.next().unwrap(), new.next().unwrap()];
            assert_eq!(texts, texts_of(major, name));
            let needed = needed(space, 5);
            let needed = needed
                .into_iter()
                .map(|(name, value)| (str::from_utf8(name).unwrap().to_owned(), value));
            assert_eq!(new.collect::<Vec<_>>(), needed.collect::<Vec<_>>());
        }
    }
}

/// The two that each profile has to have. Before the fourth version they were
/// of other kinds.
fn texts_of(major: u8, name: &str) -> [(String, Vec<u8>); 2] {
    let texts = match major {
        4 => ["", name].map(|words| {
            let words = words.bytes().flat_map(|letter| [0, letter]).collect::<Vec<_>>();
            let head = [numbers(&[1, 12]), b"enUS".to_vec(), numbers(&[words.len() as u32, 28])];
            value(b"mluc", &[head.concat(), words].concat())
        }),
        _ => {
            let name = [numbers(&[name.len() as u32 + 1]), name.into(), vec![0; 1 + 78]].concat();
            [value(b"text", b"\0"), value(b"desc", &name)]
        }
    };
    let [rights, name] = texts;
    [("desc".to_owned(), name), ("cprt".to_owned(), rights)]
}

/// The curve of the grey ones, when it is `old`.
fn curve(old: &[u8]) -> Option<Vec<u8>> {
    let new = bare(&profile(4, b"GRAY", &[(b"kTRC", old.to_vec())]), b"GRAY")?;
    let (name, value) = things(&new).pop().unwrap();
    assert_eq!(name, "kTRC");
    Some(value)
}

#[test]
fn a_value_goes_no_further_than_it_says() {
    let mut whole = vec![
        value(b"curv", &numbers(&[0])),
        value(b"curv", &[&numbers(&[1])[..], &[2, 0]].concat()),
        value(b"curv", &[&numbers(&[3])[..], &[1, 2, 3, 4, 5, 6]].concat()),
    ];
    for (function, count) in [(0, 1), (1, 3), (2, 4), (3, 5), (4, 7)] {
        whole.push(value(
            b"para",
            &[&[0, function, 0, 0][..], &vec![9; 4 * count]].concat(),
        ));
    }
    for value in whole {
        assert_eq!(curve(&value).as_ref(), Some(&value));
        assert_eq!(curve(&[&value[..], b"hidden"].concat()).as_ref(), Some(&value));
        assert_eq!(curve(&value[..value.len() - 1]), None);
        // The four bytes behind its kind mean nothing.
        let mut other = value.clone();
        other[4..8].copy_from_slice(b"hidd");
        assert_eq!(curve(&other).as_ref(), Some(&value));
    }
    for other in [
        value(b"para", &[[0, 5, 0, 0].as_slice(), &[9; 64]].concat()),
        value(b"curv", &numbers(&[u32::MAX])),
        value(b"curv", &[]),
        value(b"para", &[0]),
        value(b"text", b"hidden\0"),
        value(b"XYZ ", &[1; 12]),
        b"curv".to_vec(),
        Vec::new(),
    ] {
        assert_eq!(curve(&other), None, "{other:x?}");
    }

    // The tables, too, of which the last kind says only itself where it ends.
    let of = |table: &[u8]| {
        let new = bare(&profile(2, b"CMYK", &[(b"A2B1", table.to_vec())]), b"CMYK")?;
        Some(things(&new).pop().unwrap().1)
    };
    for table in [
        table(b"mft1", [4, 3, 3], [256, 256]),
        table(b"mft1", [1, 1, 0], [256, 256]),
        table(b"mft2", [4, 3, 3], [2, 5]),
        table(b"mft2", [3, 4, 2], [4096, 7]),
    ] {
        assert_eq!(of(&table).as_ref(), Some(&table));
        assert_eq!(of(&[&table[..], b"hidden"].concat()).as_ref(), Some(&table));
        assert_eq!(of(&table[..table.len() - 1]), None);
    }
    for kind in [b"mAB ", b"mBA "] {
        let table = value(kind, &[7; 50]);
        assert_eq!(of(&table), Some(table));
    }
    for other in [
        // More numbers than anybody can count.
        value(b"mft1", &[&[255, 255, 255, 0][..], &[0; 80]].concat()),
        value(b"mft2", &[&[15, 255, 255, 0][..], &[255; 80]].concat()),
        value(b"mft2", &[&[1, 1, 1, 0][..], &[0; 38]].concat()),
        value(b"mft1", &[1, 1]),
        value(b"curv", &numbers(&[0])),
    ] {
        assert_eq!(of(&other), None, "{other:x?}");
    }
}

#[test]
fn a_profile_that_explains_nothing_is_none() {
    // It has to be enough to know what the numbers mean.
    let colors = needed(b"RGB ", 5);
    assert!(bare(&profile(4, b"RGB ", &colors), b"RGB ").is_some());
    for (at, (name, _)) in colors.iter().enumerate() {
        let mut fewer = colors.clone();
        fewer.remove(at);
        let is_enough = matches!(*name, b"wtpt" | b"chad" | b"cicp");
        assert_eq!(bare(&profile(4, b"RGB ", &fewer), b"RGB ").is_some(), is_enough);
        // What is no colour, or no curve, is as good as nothing.
        let mut other = colors.clone();
        other[at].1 = value(b"text", &[b'x'; 40]);
        assert_eq!(bare(&profile(4, b"RGB ", &other), b"RGB ").is_some(), is_enough);
    }
    let table = table(b"mft2", [3, 3, 2], [2, 2]);
    for (name, is_enough) in [
        (b"A2B0", true),
        (b"A2B1", true),
        (b"A2B2", true),
        (b"B2A0", false),
        (b"gamt", false),
    ] {
        let only = profile(4, b"RGB ", &[(name, table.clone())]);
        assert_eq!(bare(&only, b"RGB ").is_some(), is_enough);
    }

    let whole = profile(4, b"RGB ", &colors);
    for space in [b"GRAY", b"CMYK"] {
        assert_eq!(bare(&whole, space), None);
    }
    for length in 0..whole.len() {
        assert_eq!(bare(&whole[..length], b"RGB "), None);
    }
    // It ends where it says, whatever follows.
    let mut gray = profile(4, b"GRAY", &needed(b"GRAY", 6));
    let length = gray.len() as u32;
    for (length, is_enough) in [(length, true), (length - 1, false), (0, false)] {
        gray[..4].copy_from_slice(&length.to_be_bytes());
        assert_eq!(bare(&gray, b"GRAY").is_some(), is_enough);
    }
    // Its version, what kind of device it is for, and how it writes colours.
    for (at, others) in [
        (8, [&b"\x05"[..], b"\xff"]),
        (12, [b"link", b"nmcl"]),
        (20, [b"RGB ", b"xyz "]),
        (36, [b"ACSP", b"\0"]),
    ] {
        for other in others {
            let mut changed = whole.clone();
            changed[at..at + other.len()].copy_from_slice(other);
            assert_eq!(bare(&changed, b"RGB "), None);
        }
    }
    for class in [b"scnr", b"prtr", b"spac"] {
        let mut changed = whole.clone();
        changed[12..16].copy_from_slice(class);
        assert_eq!(bare(&changed, b"RGB ").unwrap()[12..16], *class);
    }
    // More things than there is place for.
    let mut changed = whole;
    changed[128..132].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(bare(&changed, b"RGB "), None);
}

#[test]
fn a_profile_is_no_longer_than_it_has_to_be() {
    // The curve is the same for all three colours, and there once.
    let new = bare(&written(2, b"RGB ", 1000), b"RGB ").unwrap();
    assert!((2000..2700).contains(&new.len()), "{}", new.len());
    // Nor does it get any shorter.
    assert_eq!(bare(&new, b"RGB "), Some(new));

    // Up to four megabytes.
    let as_long_as = |length: usize| {
        let mut old = written(4, b"GRAY", 5);
        old.resize(length, b'x');
        old[..4].copy_from_slice(&(length as u32).to_be_bytes());
        bare(&old, b"GRAY")
    };
    assert!(as_long_as(4 << 20).is_some());
    assert_eq!(as_long_as((4 << 20) + 1), None);

    // Neither does it get longer when everything in it is about the same bytes.
    let table = value(b"mAB ", &vec![7; 3 << 20]);
    let mut same = profile(4, b"RGB ", &[(b"A2B0", table.clone()), (b"A2B1", Vec::new())]);
    let second = 132 + 12;
    let place = same[136..144].to_vec();
    same[second + 4..second + 12].copy_from_slice(&place);
    let new = bare(&same, b"RGB ").unwrap();
    assert!(new.len() < same.len() + 200);
    same[second + 8..second + 12].copy_from_slice(&(table.len() as u32 - 4).to_be_bytes());
    assert_eq!(bare(&same, b"RGB "), None);
}

#[test]
fn a_broken_profile_does_no_harm() {
    for space in [b"RGB ", b"CMYK"] {
        let whole = written(4, space, 3);
        for at in 0..whole.len() {
            for other in [0, 1, 0x7f, 0xff] {
                let mut broken = whole.clone();
                broken[at] = other;
                if let Some(new) = bare(&broken, space) {
                    assert_eq!(bare(&new, space).as_ref(), Some(&new));
                }
            }
        }
    }
}
