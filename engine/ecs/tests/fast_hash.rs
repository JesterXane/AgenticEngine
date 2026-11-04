//! The internal hash: stable within a run, and well spread over the keys it sees.

use engine_ecs::fast_hash::{FastHasher, FastMap};
use std::any::TypeId;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = FastHasher::default();
    value.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn equal_keys_hash_equally() {
    assert_eq!(hash_of(&12345u64), hash_of(&12345u64));
    assert_eq!(hash_of(&[1u32, 2, 3]), hash_of(&[1u32, 2, 3]));
    assert_eq!(hash_of(&TypeId::of::<u8>()), hash_of(&TypeId::of::<u8>()));
}

#[test]
fn nearby_keys_spread_across_the_top_bits() {
    // A hash table takes bucket tags from the top bits, so counting by one must reach them.
    let tops: HashSet<u64> = (0..1000u64).map(|i| hash_of(&i) >> 57).collect();
    assert!(tops.len() > 100, "{}", tops.len());
    let lows: HashSet<u64> = (0..1000u64).map(|i| hash_of(&i) & 0x3ff).collect();
    assert!(lows.len() > 400, "{}", lows.len());
}

#[test]
fn different_lengths_of_bytes_differ() {
    let mut a = FastHasher::default();
    a.write(b"abcdefgh");
    let mut b = FastHasher::default();
    b.write(b"abcdefghi");
    assert_ne!(a.finish(), b.finish());
}

#[test]
fn a_map_finds_what_it_was_given() {
    let mut map: FastMap<u64, u64> = FastMap::default();
    for i in 0..10_000 {
        map.insert(i * 7, i);
    }
    for i in 0..10_000 {
        assert_eq!(map.get(&(i * 7)), Some(&i));
    }
    assert_eq!(map.get(&3), None);
}
