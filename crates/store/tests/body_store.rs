// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use journal_core::Id;
use journal_store::{BodyStore, StoreError};

fn store_in(dir: &tempfile::TempDir) -> BodyStore {
    BodyStore::open(&dir.path().join("bodies")).unwrap()
}

/// Where the store keeps a body. Mirrors the store's own layout.
fn file_for(dir: &tempfile::TempDir, hash: &Id) -> PathBuf {
    let name: String = hash.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
    dir.path().join("bodies").join(&name[2..4]).join(name)
}

fn forum_text() -> Vec<u8> {
    "Has anyone tried the new 5 inch frame? I crashed mine twice. "
        .repeat(40)
        .into_bytes()
}

#[test]
fn put_then_get_gives_the_same_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let body = forum_text();
    let hash = store.put(&body).unwrap();
    assert_eq!(hash, Id::hash_of(&body));
    assert!(store.has(&hash));
    assert_eq!(store.get(&hash).unwrap(), Some(body));
}

#[test]
fn bodies_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let body = forum_text();
    let hash = store_in(&dir).put(&body).unwrap();
    assert_eq!(store_in(&dir).get(&hash).unwrap(), Some(body));
}

#[test]
fn bodies_are_compressed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let body = forum_text();
    let hash = store.put(&body).unwrap();
    let on_disk = fs::metadata(file_for(&dir, &hash)).unwrap().len();
    assert!(on_disk < body.len() as u64 / 3, "{on_disk} bytes on disk");
}

#[test]
fn saving_twice_is_fine() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let first = store.put(b"hello").unwrap();
    let second = store.put(b"hello").unwrap();
    assert_eq!(first, second);
    assert_eq!(store.get(&first).unwrap(), Some(b"hello".to_vec()));
}

#[test]
fn missing_body_is_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let hash = Id::hash_of(b"never saved");
    assert!(!store.has(&hash));
    assert_eq!(store.get(&hash).unwrap(), None);
}

#[test]
fn remove_drops_the_body_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let hash = store.put(&forum_text()).unwrap();
    assert!(store.remove(&hash).unwrap());
    assert!(!store.has(&hash));
    assert_eq!(store.get(&hash).unwrap(), None);
    assert!(!file_for(&dir, &hash).exists());
    assert!(!store.remove(&hash).unwrap(), "already gone");
}

#[test]
fn removing_one_body_leaves_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let keep = store.put(b"keep me").unwrap();
    let drop = store.put(b"drop me").unwrap();
    store.remove(&drop).unwrap();
    assert_eq!(store.get(&keep).unwrap(), Some(b"keep me".to_vec()));
}

#[test]
fn too_large_body_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let body = vec![b'a'; 64 * 1024 + 1];
    assert_eq!(store.put(&body).unwrap_err(), StoreError::BodyTooLarge);
    assert!(!store.has(&Id::hash_of(&body)));
    assert!(
        store.put(&body[..64 * 1024]).is_ok(),
        "the limit itself is fine"
    );
}

#[test]
fn garbage_on_disk_is_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let hash = store.put(&forum_text()).unwrap();
    fs::write(file_for(&dir, &hash), b"not zstd at all").unwrap();
    assert_eq!(store.get(&hash).unwrap_err(), StoreError::BodyDamaged(hash));
}

#[test]
fn a_swapped_body_is_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let hash = store.put(b"the real words").unwrap();
    let other = zstd::bulk::compress(b"some other words", 3).unwrap();
    fs::write(file_for(&dir, &hash), other).unwrap();
    assert_eq!(store.get(&hash).unwrap_err(), StoreError::BodyDamaged(hash));
}

#[test]
fn a_zip_bomb_is_not_unpacked() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let huge = vec![0u8; 10 * 1024 * 1024];
    // Filed under its real hash, so only the size cap can stop it.
    let hash = Id::hash_of(&huge);
    let bomb = zstd::bulk::compress(&huge, 3).unwrap();
    assert!(bomb.len() < 64 * 1024, "the bomb file itself is small");
    fs::create_dir_all(file_for(&dir, &hash).parent().unwrap()).unwrap();
    fs::write(file_for(&dir, &hash), bomb).unwrap();
    assert_eq!(store.get(&hash).unwrap_err(), StoreError::BodyDamaged(hash));
}

#[test]
fn an_oversized_file_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let hash = store.put(b"small").unwrap();
    fs::write(file_for(&dir, &hash), vec![0u8; 200 * 1024]).unwrap();
    assert_eq!(store.get(&hash).unwrap_err(), StoreError::BodyTooLarge);
}

#[test]
fn no_temp_files_are_left_behind() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let hash = store.put(&forum_text()).unwrap();
    let folder = file_for(&dir, &hash).parent().unwrap().to_path_buf();
    let names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1);
}
