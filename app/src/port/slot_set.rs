//! A string hash set with `incl`/`excl` and slot-order iteration.
//!
//! `selected_sections` returns a `HashSet[string]` and the
//! collected envelopes print `toSeq(sections.items)`, i.e. hash order, not
//! insertion order. `initHashSet` starts at
//! `defaultInitialSize = 64` slots worth, hence the different default from
//! `SlotTable` (32).

use super::slot_table::non_zero_hash;

/// `slotsNeeded` / `mustRehash`.
const DEFAULT_INITIAL_SIZE: usize = 64;

fn next_power_of_two(value: usize) -> usize {
    let mut power = 1;
    while power < value {
        power <<= 1;
    }
    power
}

fn slots_needed(count: usize) -> usize {
    next_power_of_two(count + count / 2 + 4)
}

/// A string hash set that iterates in slot order.
pub struct SlotSet {
    data: Vec<Option<(i64, Vec<u8>)>>,
}

impl Default for SlotSet {
    fn default() -> Self {
        SlotSet::new()
    }
}

impl SlotSet {
    /// `initHashSet[string]()` — but a default set starts empty and
    /// allocates on the first `incl`, so `new` mirrors that lazily too.
    pub fn new() -> Self {
        SlotSet { data: Vec::new() }
    }

    /// `initHashSet[string](initial_size)`: the slot count is fixed up front,
    /// which is what `toHashSet` does with the key count.
    pub fn with_size(initial_size: usize) -> Self {
        SlotSet {
            data: (0..slots_needed(initial_size)).map(|_| None).collect(),
        }
    }

    fn ensure_initialized(&mut self) {
        if self.data.is_empty() {
            self.data = (0..slots_needed(DEFAULT_INITIAL_SIZE))
                .map(|_| None)
                .collect();
        }
    }

    fn must_rehash(&self) -> bool {
        let len = self.data.len();
        len < self.count() + self.count() / 2 || len - self.count() < 4
    }

    fn count(&self) -> usize {
        self.data.iter().flatten().count()
    }

    fn enlarge(&mut self) {
        let old = std::mem::take(&mut self.data);
        self.data = (0..old.len() * 2).map(|_| None).collect();
        let mask = self.data.len() - 1;
        for slot in old.into_iter().flatten() {
            let mut index = (slot.0 as u64 as usize) & mask;
            while self.data[index].is_some() {
                index = (index + 1) & mask;
            }
            self.data[index] = Some(slot);
        }
    }

    fn index_of(&self, key: &[u8]) -> Option<usize> {
        if self.data.is_empty() {
            return None;
        }
        let hcode = non_zero_hash(key);
        let mask = self.data.len() - 1;
        let mut index = (hcode as u64 as usize) & mask;
        while let Some(slot) = &self.data[index] {
            if slot.0 == hcode && slot.1 == key {
                return Some(index);
            }
            index = (index + 1) & mask;
        }
        None
    }

    pub fn contains(&self, key: &[u8]) -> bool {
        self.index_of(key).is_some()
    }

    /// `incl`: a duplicate leaves the table untouched.
    pub fn include(&mut self, key: impl Into<Vec<u8>>) {
        let key = key.into();
        self.ensure_initialized();
        if self.contains(&key) {
            return;
        }
        if self.must_rehash() {
            self.enlarge();
        }
        let hcode = non_zero_hash(&key);
        let mask = self.data.len() - 1;
        let mut index = (hcode as u64 as usize) & mask;
        while self.data[index].is_some() {
            index = (index + 1) & mask;
        }
        self.data[index] = Some((hcode, key));
    }

    /// `excl`: Knuth V3 6.4R cluster deletion, so the surviving keys
    /// keep their probe positions.
    pub fn exclude(&mut self, key: &[u8]) {
        let Some(index) = self.index_of(key) else {
            return;
        };
        let mask = self.data.len() - 1;
        let mut hole = index;
        self.data[hole] = None;
        loop {
            let mut cursor = hole;
            loop {
                cursor = (cursor + 1) & mask;
                let Some(slot) = self.data[cursor].clone() else {
                    return;
                };
                let home = (slot.0 as u64 as usize) & mask;
                let reachable = (cursor >= home && home > hole)
                    || (home > hole && hole > cursor)
                    || (hole > cursor && cursor >= home);
                if !reachable {
                    self.data[hole] = Some(slot);
                    self.data[cursor] = None;
                    hole = cursor;
                    break;
                }
            }
        }
    }

    pub fn len(&self) -> usize {
        self.count()
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    /// `toSeq(s.items)`: slot order.
    pub fn iter_slots(&self) -> impl Iterator<Item = &[u8]> {
        self.data.iter().flatten().map(|(_, key)| key.as_slice())
    }

    #[cfg(test)]
    pub fn to_vec(&self) -> Vec<Vec<u8>> {
        self.iter_slots().map(|key| key.to_vec()).collect()
    }
}

/// `toHashSet(@[...])`: `initHashSet(keys.len)` first, so the slot count is
/// sized to the key list rather than the default 64.
pub fn to_hash_set(keys: &[&str]) -> SlotSet {
    let mut set = SlotSet::with_size(keys.len());
    for key in keys {
        set.include(key.as_bytes().to_vec());
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(set: SlotSet) -> Vec<String> {
        set.to_vec()
            .iter()
            .map(|key| String::from_utf8(key.clone()).expect("utf8"))
            .collect()
    }

    /// `initHashSet[string]()` plus `incl`: the lazy 128-slot default.
    fn lazy_set(keys: &[&str]) -> SlotSet {
        let mut set = SlotSet::new();
        for key in keys {
            set.include(key.as_bytes().to_vec());
        }
        set
    }

    #[test]
    fn set_order_is_stable() {
        // `collect band … --albums --lyrics` prints ["lyrics", "albums"].
        assert_eq!(
            names(lazy_set(&["albums", "lyrics"])),
            vec!["lyrics", "albums"]
        );
        assert_eq!(names(lazy_set(&["members"])), vec!["members"]);
        // `--profile complete` goes through `toHashSet`, i.e. a 16-slot table
        // sized to the six keys; this is that table's slot order.
        assert_eq!(
            names(to_hash_set(&[
                "members", "albums", "reviews", "similar", "links", "lyrics"
            ])),
            vec!["members", "lyrics", "albums", "links", "reviews", "similar"]
        );
    }

    #[test]
    fn membership_and_deletion() {
        let mut set = SlotSet::new();
        assert!(set.is_empty());
        set.include("albums");
        set.include("lyrics");
        set.include("albums");
        assert_eq!(set.len(), 2);
        assert!(set.contains(b"albums"));
        set.exclude(b"albums");
        assert!(!set.contains(b"albums"));
        assert!(set.contains(b"lyrics"));
        assert_eq!(set.len(), 1);
        set.exclude(b"missing");
        assert_eq!(set.len(), 1);
    }
}
