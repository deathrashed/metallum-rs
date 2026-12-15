//! A string-keyed hash table (FarmHash) with a stable slot order.
//!
//! `entityJson` iterates `ParsedEntity.fields`, a `SlotTable`, so JSON key order
//! is slot order, not insertion order. This module implements
//! the exact hash and linear-probing table so that order can be reproduced.

#![cfg_attr(
    not(test),
    expect(dead_code, reason = "some methods are only used by tests")
)]

const K0: u64 = 0xc3a5c85c97cb3127;
const K1: u64 = 0xb492b66fbe98f273;
const K2: u64 = 0x9ae16a3b2f90404f;

fn load4(bytes: &[u8], offset: usize) -> u32 {
    let mut value = [0u8; 4];
    value.copy_from_slice(&bytes[offset..offset + 4]);
    u32::from_le_bytes(value)
}

fn load8(bytes: &[u8], offset: usize) -> u64 {
    let mut value = [0u8; 8];
    value.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(value)
}

fn rot_r(value: u64, bits: u32) -> u64 {
    value.rotate_right(bits)
}

fn shift_mix(value: u64) -> u64 {
    value ^ (value >> 47)
}

fn len16(u: u64, v: u64, mul: u64) -> u64 {
    let mut a = (u ^ v).wrapping_mul(mul);
    a ^= a >> 47;
    let mut b = (v ^ a).wrapping_mul(mul);
    b ^= b >> 47;
    b.wrapping_mul(mul)
}

fn len0_16(s: &[u8]) -> u64 {
    let len = s.len() as u64;
    if s.len() >= 8 {
        let mul = K2.wrapping_add(2u64.wrapping_mul(len));
        let a = load8(s, 0).wrapping_add(K2);
        let b = load8(s, s.len() - 8);
        let c = rot_r(b, 37).wrapping_mul(mul).wrapping_add(a);
        let d = rot_r(a, 25).wrapping_add(b).wrapping_mul(mul);
        return len16(c, d, mul);
    }
    if s.len() >= 4 {
        let mul = K2.wrapping_add(2u64.wrapping_mul(len));
        let a = load4(s, 0) as u64;
        return len16(len.wrapping_add(a << 3), load4(s, s.len() - 4) as u64, mul);
    }
    if !s.is_empty() {
        let a = s[0] as u64;
        let b = s[s.len() >> 1] as u64;
        let c = s[s.len() - 1] as u64;
        let y = a.wrapping_add(b << 8);
        let z = len.wrapping_add(c << 2);
        return shift_mix(y.wrapping_mul(K2) ^ z.wrapping_mul(K0)).wrapping_mul(K2);
    }
    K2
}

fn len17_32(s: &[u8]) -> u64 {
    let len = s.len() as u64;
    let mul = K2.wrapping_add(2u64.wrapping_mul(len));
    let a = load8(s, 0).wrapping_mul(K1);
    let b = load8(s, 8);
    let c = load8(s, s.len() - 8).wrapping_mul(mul);
    let d = load8(s, s.len() - 16).wrapping_mul(K2);
    len16(
        rot_r(a.wrapping_add(b), 43)
            .wrapping_add(rot_r(c, 30))
            .wrapping_add(d),
        a.wrapping_add(rot_r(b.wrapping_add(K2), 18))
            .wrapping_add(c),
        mul,
    )
}

fn len33_64(s: &[u8]) -> u64 {
    let len = s.len() as u64;
    let mul = K2.wrapping_add(2u64.wrapping_mul(len));
    let a = load8(s, 0).wrapping_mul(K2);
    let b = load8(s, 8);
    let c = load8(s, s.len() - 8).wrapping_mul(mul);
    let d = load8(s, s.len() - 16).wrapping_mul(K2);
    let y = rot_r(a.wrapping_add(b), 43)
        .wrapping_add(rot_r(c, 30))
        .wrapping_add(d);
    let z = len16(
        y,
        a.wrapping_add(rot_r(b.wrapping_add(K2), 18))
            .wrapping_add(c),
        mul,
    );
    let e = load8(s, 16).wrapping_mul(mul);
    let f = load8(s, 24);
    let g = y.wrapping_add(load8(s, s.len() - 32)).wrapping_mul(mul);
    let h = z.wrapping_add(load8(s, s.len() - 24)).wrapping_mul(mul);
    len16(
        rot_r(e.wrapping_add(f), 43)
            .wrapping_add(rot_r(g, 30))
            .wrapping_add(h),
        e.wrapping_add(rot_r(f.wrapping_add(a), 18)).wrapping_add(g),
        mul,
    )
}

fn weak_len32_with_seeds2(w: u64, x: u64, y: u64, z: u64, a: u64, b: u64) -> (u64, u64) {
    let mut a = a.wrapping_add(w);
    let mut b = rot_r(b.wrapping_add(a).wrapping_add(z), 21);
    let c = a;
    a = a.wrapping_add(x).wrapping_add(y);
    b = b.wrapping_add(rot_r(a, 44));
    (a.wrapping_add(z), b.wrapping_add(c))
}

fn weak_len32_with_seeds(s: &[u8], offset: usize, a: u64, b: u64) -> (u64, u64) {
    weak_len32_with_seeds2(
        load8(s, offset),
        load8(s, offset + 8),
        load8(s, offset + 16),
        load8(s, offset + 24),
        a,
        b,
    )
}

fn hash_farm(s: &[u8]) -> u64 {
    if s.len() <= 16 {
        return len0_16(s);
    }
    if s.len() <= 32 {
        return len17_32(s);
    }
    if s.len() <= 64 {
        return len33_64(s);
    }
    let len = s.len() as u64;
    let seed = 81u64;
    let mut o = 0usize;
    let mut x = seed;
    let mut y = seed.wrapping_mul(K1).wrapping_add(113);
    let mut z = shift_mix(y.wrapping_mul(K2).wrapping_add(113)).wrapping_mul(K2);
    let mut v = (0u64, 0u64);
    let mut w = (0u64, 0u64);
    x = x.wrapping_mul(K2).wrapping_add(load8(s, 0));
    let eos = ((s.len() - 1) / 64) * 64;
    let last64 = eos + ((s.len() - 1) & 63) - 63;
    loop {
        x = rot_r(
            x.wrapping_add(y)
                .wrapping_add(v.0)
                .wrapping_add(load8(s, o + 8)),
            37,
        )
        .wrapping_mul(K1);
        y = rot_r(y.wrapping_add(v.1).wrapping_add(load8(s, o + 48)), 42).wrapping_mul(K1);
        x ^= w.1;
        y = y.wrapping_add(v.0).wrapping_add(load8(s, o + 40));
        z = rot_r(z.wrapping_add(w.0), 33).wrapping_mul(K1);
        v = weak_len32_with_seeds(s, o, v.1.wrapping_mul(K1), x.wrapping_add(w.0));
        w = weak_len32_with_seeds(
            s,
            o + 32,
            z.wrapping_add(w.1),
            y.wrapping_add(load8(s, o + 16)),
        );
        std::mem::swap(&mut z, &mut x);
        o += 64;
        if o == eos {
            break;
        }
    }
    let mul = K1.wrapping_add((z & 0xff) << 1);
    o = last64;
    w.0 = w.0.wrapping_add((len - 1) & 63);
    v.0 = v.0.wrapping_add(w.0);
    w.0 = w.0.wrapping_add(v.0);
    x = rot_r(
        x.wrapping_add(y)
            .wrapping_add(v.0)
            .wrapping_add(load8(s, o + 8)),
        37,
    )
    .wrapping_mul(mul);
    y = rot_r(y.wrapping_add(v.1).wrapping_add(load8(s, o + 48)), 42).wrapping_mul(mul);
    x ^= w.1.wrapping_mul(9);
    y = y
        .wrapping_add(v.0.wrapping_mul(9))
        .wrapping_add(load8(s, o + 40));
    z = rot_r(z.wrapping_add(w.0), 33).wrapping_mul(mul);
    v = weak_len32_with_seeds(s, o, v.1.wrapping_mul(mul), x.wrapping_add(w.0));
    w = weak_len32_with_seeds(
        s,
        o + 32,
        z.wrapping_add(w.1),
        y.wrapping_add(load8(s, o + 16)),
    );
    std::mem::swap(&mut z, &mut x);
    len16(
        len16(v.0, w.0, mul)
            .wrapping_add(shift_mix(y).wrapping_mul(K0))
            .wrapping_add(z),
        len16(v.1, w.1, mul).wrapping_add(x),
        mul,
    )
}

/// The 64-bit signed hash of a string.
pub fn slot_hash(value: &[u8]) -> i64 {
    hash_farm(value) as i64
}

pub(crate) fn non_zero_hash(value: &[u8]) -> i64 {
    let hash = slot_hash(value);
    if hash == 0 { 314_159_265 } else { hash }
}

fn next_power_of_two(value: usize) -> usize {
    let mut power = 1;
    while power < value {
        power <<= 1;
    }
    power
}

fn slots_needed(count: usize) -> usize {
    next_power_of_two(count / 2 + count + 4)
}

const DEFAULT_INITIAL_SIZE: usize = 32;

struct Slot<V> {
    hcode: i64,
    key: Vec<u8>,
    value: V,
}

/// A string-keyed table with insertion and iteration in slot order.
pub struct SlotTable<V> {
    data: Vec<Option<Slot<V>>>,
    counter: usize,
}

impl<V> Default for SlotTable<V> {
    fn default() -> Self {
        SlotTable {
            data: Vec::new(),
            counter: 0,
        }
    }
}

impl<V> SlotTable<V> {
    pub fn new() -> Self {
        Self::default()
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
        len < self.counter + self.counter / 2 || len - self.counter < 4
    }

    fn enlarge(&mut self) {
        let old = std::mem::take(&mut self.data);
        self.data = (0..old.len() * 2).map(|_| None).collect();
        let mask = self.data.len() - 1;
        for slot in old.into_iter().flatten() {
            let mut index = (slot.hcode as u64 as usize) & mask;
            while self.data[index].is_some() {
                index = (index + 1) & mask;
            }
            self.data[index] = Some(slot);
        }
    }

    pub fn insert(&mut self, key: impl Into<Vec<u8>>, value: V) {
        let key = key.into();
        self.ensure_initialized();
        if self.must_rehash() {
            self.enlarge();
        }
        let hcode = non_zero_hash(&key);
        let mask = self.data.len() - 1;
        let mut index = (hcode as u64 as usize) & mask;
        loop {
            match &mut self.data[index] {
                None => {
                    self.data[index] = Some(Slot { hcode, key, value });
                    self.counter += 1;
                    return;
                }
                Some(slot) => {
                    if slot.hcode == hcode && slot.key == key {
                        slot.value = value;
                        return;
                    }
                    index = (index + 1) & mask;
                }
            }
        }
    }

    pub fn get(&self, key: &[u8]) -> Option<&V> {
        if self.data.is_empty() {
            return None;
        }
        let hcode = non_zero_hash(key);
        let mask = self.data.len() - 1;
        let mut index = (hcode as u64 as usize) & mask;
        while let Some(slot) = &self.data[index] {
            if slot.hcode == hcode && slot.key == key {
                return Some(&slot.value);
            }
            index = (index + 1) & mask;
        }
        None
    }

    pub fn len(&self) -> usize {
        self.counter
    }

    /// Iterates in slot order.
    pub fn iter_slots(&self) -> impl Iterator<Item = (&[u8], &V)> {
        self.data
            .iter()
            .flatten()
            .map(|entry| (entry.key.as_slice(), &entry.value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_exact() {
        assert_eq!(slot_hash(b""), -7_286_425_919_675_154_353);
        assert_eq!(slot_hash(b"a"), -5_528_939_962_900_187_677);
        assert_eq!(slot_hash(b"name"), 407_209_193_152_762_291);
        assert_eq!(slot_hash(b"country_of_origin"), -4_586_859_090_648_569_854);
        assert_eq!(slot_hash(b"themes"), 4_720_215_119_689_885_634);
        assert_eq!(slot_hash(b"discography"), -9_065_096_534_311_202_617);
        assert_eq!(slot_hash(b"current_label"), -8_505_569_864_406_410_289);
        let long = [b'a'; 64];
        assert_eq!(slot_hash(&long), 5_893_282_057_753_879_417);
    }

    fn order(keys: &[String]) -> Vec<String> {
        let mut table: SlotTable<usize> = SlotTable::new();
        for (index, key) in keys.iter().enumerate() {
            table.insert(key.as_bytes().to_vec(), index);
        }
        table
            .iter_slots()
            .map(|(key, _)| String::from_utf8(key.to_vec()).expect("utf8"))
            .collect()
    }

    #[test]
    fn table_order_is_exact() {
        let keys: Vec<String> = [
            "name",
            "country_of_origin",
            "themes",
            "discography",
            "current_label",
            "genre",
            "status",
            "dynamic_endpoints",
            "additional_notes",
            "similar_artists",
            "photo_url",
            "reviews",
            "related_links",
            "formed_in",
            "logo_url",
            "members",
            "location",
            "formed_year",
            "years_active",
        ]
        .iter()
        .map(|key| key.to_string())
        .collect();
        assert_eq!(
            order(&keys).join(","),
            "country_of_origin,themes,discography,current_label,genre,status,dynamic_endpoints,additional_notes,similar_artists,photo_url,reviews,related_links,formed_in,logo_url,members,name,location,formed_year,years_active"
        );

        let many: Vec<String> = (0..70).map(|index| format!("key{index}")).collect();
        assert_eq!(
            order(&many).join(","),
            "key65,key19,key52,key37,key42,key40,key0,key26,key11,key46,key10,key36,key6,key43,key32,key21,key55,key2,key16,key27,key59,key67,key39,key15,key4,key17,key18,key29,key20,key61,key66,key5,key12,key38,key64,key54,key23,key58,key33,key13,key8,key28,key56,key68,key31,key25,key57,key34,key35,key51,key45,key49,key7,key53,key1,key24,key63,key62,key47,key41,key14,key30,key44,key9,key22,key3,key50,key69,key48,key60"
        );
    }

    #[test]
    fn lookup_updates_in_place() {
        let mut table: SlotTable<i32> = SlotTable::new();
        table.insert(b"key".to_vec(), 1);
        table.insert(b"other".to_vec(), 2);
        table.insert(b"key".to_vec(), 3);
        assert_eq!(table.len(), 2);
        assert_eq!(table.get(b"key"), Some(&3));
        assert_eq!(table.get(b"missing"), None);
    }
}
