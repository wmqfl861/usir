// SPDX-License-Identifier: AGPL-3.0-only

//! What changed in a list that the app shows, by the rules of lists in
//! [`crate::api`]. The bindings have no generic types, so each list of C1 has
//! its own enum of changes, made of a [`ListChange`].

use std::collections::HashSet;
use std::future::ready;

use futures::{Stream, StreamExt};

/// A change to a list. The positions count in the list as it is after the
/// changes before this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ListChange<T> {
    /// This is the whole list.
    Reset { items: Vec<T> },
    /// `item` goes in at `index`.
    Insert { index: u32, item: T },
    /// The one at `index` becomes `item`.
    Update { index: u32, item: T },
    /// The one at `index` goes away.
    Remove { index: u32 },
}

/// The changes that make `new` of `old`. `key` tells the items of a list
/// apart. One that has moved goes away and comes in again.
pub(crate) fn changes<T: Clone + PartialEq>(old: &[T], new: &[T], key: impl Fn(&T) -> &str) -> Vec<ListChange<T>> {
    let stays: HashSet<_> = new.iter().map(&key).collect();
    let mut changes = Vec::new();
    // The list after the changes so far.
    let mut now: Vec<_> = old.iter().collect();
    for index in (0..now.len()).rev() {
        if !stays.contains(key(now[index])) {
            now.remove(index);
            changes.push(ListChange::Remove { index: at(index) });
        }
    }
    for (index, item) in new.iter().enumerate() {
        let is_it = |other: &&T| key(other) == key(item);
        // The one here has moved down when the next one belongs here. It comes
        // in again further on.
        if now.get(index + 1).is_some_and(is_it) {
            now.remove(index);
            changes.push(ListChange::Remove { index: at(index) });
        }
        let index_now = now[index..].iter().position(is_it).map(|further| index + further);
        if index_now == Some(index) {
            if now[index] != item {
                now[index] = item;
                changes.push(ListChange::Update {
                    index: at(index),
                    item: item.clone(),
                });
            }
            continue;
        }
        if let Some(from) = index_now {
            now.remove(from);
            changes.push(ListChange::Remove { index: at(from) });
        }
        now.insert(index, item);
        changes.push(ListChange::Insert {
            index: at(index),
            item: item.clone(),
        });
    }
    changes
}

/// What the app gets of a list that is one of `lists` after the other: the
/// first of them whole, then what changes, all at once each time.
pub(crate) fn batches<T, C>(lists: impl Stream<Item = Vec<T>>, key: impl Fn(&T) -> &str) -> impl Stream<Item = Vec<C>>
where
    T: Clone + PartialEq,
    C: From<ListChange<T>>,
{
    let news = move |shown: &mut Option<Vec<T>>, list: Vec<T>| {
        let batch = match shown {
            None => vec![ListChange::Reset { items: list.clone() }],
            Some(shown) => changes(shown, &list, &key),
        };
        *shown = Some(list);
        ready(Some(batch))
    };
    let batches = lists.scan(None, news).filter(|batch| ready(!batch.is_empty()));
    batches.map(|batch| batch.into_iter().map(C::from).collect())
}

fn at(index: usize) -> u32 {
    u32::try_from(index).expect("a list on a screen is shorter")
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;
    use futures::stream::iter;
    use usir_testkit::platform::SeededRng;
    use usir_types::Rng;

    use super::ListChange::{Insert, Remove, Reset, Update};
    use super::*;

    /// An item: its key, and what else it says.
    type Item = (String, u32);

    fn items(keys: &str) -> Vec<Item> {
        keys.chars().map(|key| (key.to_string(), 0)).collect()
    }

    fn item(key: char) -> Item {
        (key.to_string(), 0)
    }

    fn between(old: &str, new: &str) -> Vec<ListChange<Item>> {
        changes(&items(old), &items(new), |item| &item.0)
    }

    /// As the app does it.
    fn apply(list: &mut Vec<Item>, change: ListChange<Item>) {
        match change {
            Reset { items } => *list = items,
            Insert { index, item } => list.insert(index as usize, item),
            Update { index, item } => {
                let before = std::mem::replace(&mut list[index as usize], item.clone());
                assert_eq!(before.0, item.0);
                assert_ne!(before, item);
            }
            Remove { index } => drop(list.remove(index as usize)),
        }
    }

    #[test]
    fn only_what_moved_goes_away_and_comes_in() {
        let insert = |index, key| Insert { index, item: item(key) };
        assert_eq!(between("abc", "abc"), []);
        assert_eq!(between("abc", "cab"), [Remove { index: 2 }, insert(0, 'c')]);
        assert_eq!(between("abc", "bca"), [Remove { index: 0 }, insert(2, 'a')]);
        assert_eq!(between("abc", "bac"), [Remove { index: 0 }, insert(1, 'a')]);
        assert_eq!(between("abc", "ac"), [Remove { index: 1 }]);
        assert_eq!(between("ac", "abc"), [insert(1, 'b')]);
        assert_eq!(between("ab", ""), [Remove { index: 1 }, Remove { index: 0 }]);
        let mut other = items("ab");
        other[1].1 = 7;
        let update = Update {
            index: 1,
            item: other[1].clone(),
        };
        assert_eq!(changes(&items("ab"), &other, |item| &item.0), [update]);
    }

    #[test]
    fn the_changes_make_the_new_list_of_the_old_one() {
        let rng = SeededRng::new(5);
        let below = |n: u32| {
            let mut bytes = [0; 4];
            rng.fill_bytes(&mut bytes);
            u32::from_le_bytes(bytes) % n
        };
        // A list of some of the first few letters, in any order.
        let any = || {
            let mut list = Vec::new();
            for key in 'a'..='h' {
                if below(3) > 0 {
                    let place = below(list.len() as u32 + 1);
                    list.insert(place as usize, (key.to_string(), below(2)));
                }
            }
            list
        };
        let mut shown = any();
        for _ in 0..5000 {
            let next = any();
            for change in changes(&shown.clone(), &next, |item| &item.0) {
                apply(&mut shown, change);
            }
            assert_eq!(shown, next);
        }
    }

    #[test]
    fn the_app_gets_the_whole_list_and_then_what_changes() {
        let lists = iter([items("ab"), items("ab"), items("b"), items("")]);
        let batches = batches::<_, ListChange<Item>>(lists, |item| &item.0);
        let all = batches.collect::<Vec<_>>().now_or_never().unwrap();
        let whole = Reset { items: items("ab") };
        assert_eq!(all, [vec![whole], vec![Remove { index: 0 }], vec![Remove { index: 0 }]]);
        // An empty list is a list, too.
        let batches = super::batches::<Item, ListChange<Item>>(iter([vec![]]), |item| &item.0);
        let all = batches.collect::<Vec<_>>().now_or_never().unwrap();
        assert_eq!(all, [vec![Reset { items: vec![] }]]);
    }
}
