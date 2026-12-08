// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use journal_core::cbor::Value;
use journal_core::registry::{ENVELOPE_V1, SIG_ED25519};
use journal_core::{Envelope, Id, SecretKey, SignedEnvelope, sign_envelope};
use journal_store::{JournalFile, StoreError};

fn entry(number: u64) -> SignedEnvelope {
    let key = SecretKey::from_bytes(&[7u8; 32]);
    let envelope = Envelope {
        version: ENVELOPE_V1,
        log: Some(Id::hash_of(b"test journal")),
        entry_type: "star.add".to_string(),
        type_version: 1,
        author: Some(Id::hash_of(b"test author")),
        signer: key.public_key(),
        alg: SIG_ED25519,
        seq: 0,
        prev: None,
        parents: Vec::new(),
        ts: 1_700_000_000_000 + number,
        facts: Value::Map(vec![(Value::Uint(0), Value::Uint(number))]),
        body_hash: None,
        body_len: 0,
    };
    sign_envelope(envelope, &key).unwrap()
}

fn entries(count: u64) -> Vec<SignedEnvelope> {
    (0..count).map(entry).collect()
}

fn path_in(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("journal.jrnl")
}

/// Make a file holding these entries and close it.
fn write_file(path: &Path, list: &[SignedEnvelope]) {
    let mut file = JournalFile::create(path).unwrap();
    for item in list {
        file.append(item).unwrap();
    }
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).unwrap().len()
}

/// Byte offset where record `index` starts.
fn record_start(list: &[SignedEnvelope], index: usize) -> u64 {
    6 + list[..index]
        .iter()
        .map(|e| 4 + e.to_bytes().len() as u64)
        .sum::<u64>()
}

#[test]
fn entries_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(3);
    write_file(&path, &list);

    let opened = JournalFile::open(&path).unwrap();
    assert_eq!(opened.entries, list);
    assert!(!opened.trimmed);
}

#[test]
fn appends_after_reopen_keep_going() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(4);
    write_file(&path, &list[..2]);

    let mut opened = JournalFile::open(&path).unwrap();
    opened.file.append(&list[2]).unwrap();
    opened.file.append(&list[3]).unwrap();
    drop(opened);

    assert_eq!(JournalFile::open(&path).unwrap().entries, list);
}

#[test]
fn empty_file_has_no_entries() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    write_file(&path, &[]);
    assert!(JournalFile::open(&path).unwrap().entries.is_empty());
}

#[test]
fn file_starts_with_magic_and_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(1);
    write_file(&path, &list);

    let bytes = fs::read(&path).unwrap();
    let record = list[0].to_bytes();
    let len = u32::try_from(record.len()).unwrap();
    assert_eq!(&bytes[..6], b"JRNL\x00\x01");
    assert_eq!(&bytes[6..10], &len.to_be_bytes());
    assert_eq!(&bytes[10..], &record[..]);
}

#[test]
fn a_cut_off_write_loses_only_the_last_entry() {
    let list = entries(3);
    let last_start = record_start(&list, 2);
    let full_len = record_start(&list, 3);
    // Cut inside the length, right after it, mid-record, and one byte short.
    for cut_at in [
        last_start + 1,
        last_start + 4,
        last_start + 50,
        full_len - 1,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        write_file(&path, &list);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(cut_at)
            .unwrap();

        let opened = JournalFile::open(&path).unwrap();
        assert_eq!(opened.entries, list[..2], "cut at {cut_at}");
        assert!(opened.trimmed);
        drop(opened);
        assert_eq!(file_len(&path), last_start);
    }
}

#[test]
fn a_trimmed_file_takes_new_entries() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(3);
    write_file(&path, &list);
    let cut_at = record_start(&list, 3) - 10;
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(cut_at)
        .unwrap();

    let mut opened = JournalFile::open(&path).unwrap();
    opened.file.append(&list[2]).unwrap();
    drop(opened);

    let opened = JournalFile::open(&path).unwrap();
    assert_eq!(opened.entries, list);
    assert!(!opened.trimmed);
}

/// Flip one byte inside the signature of record `index`.
fn damage_record(path: &Path, list: &[SignedEnvelope], index: usize) {
    let mut bytes = fs::read(path).unwrap();
    let at = (record_start(list, index + 1) - 1) as usize;
    bytes[at] ^= 0xff;
    fs::write(path, bytes).unwrap();
}

#[test]
fn a_whole_last_record_that_does_not_open_is_trimmed() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(3);
    write_file(&path, &list);
    damage_record(&path, &list, 2);

    let opened = JournalFile::open(&path).unwrap();
    assert_eq!(opened.entries, list[..2]);
    assert!(opened.trimmed);
}

#[test]
fn a_bad_record_in_the_middle_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(3);
    write_file(&path, &list);
    damage_record(&path, &list, 1);
    let len_before = file_len(&path);

    let error = JournalFile::open(&path).unwrap_err();
    assert!(matches!(error, StoreError::BadEntry(at, _) if at == record_start(&list, 1)));
    assert_eq!(file_len(&path), len_before);
}

fn set_length_field(path: &Path, at: u64, len: u32) {
    let mut bytes = fs::read(path).unwrap();
    let at = at as usize;
    bytes[at..at + 4].copy_from_slice(&len.to_be_bytes());
    fs::write(path, bytes).unwrap();
}

#[test]
fn a_zero_or_huge_length_is_an_error() {
    let list = entries(2);
    let at = record_start(&list, 1);
    for len in [0, 64 * 1024 + 64 + 1, u32::MAX] {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(&dir);
        write_file(&path, &list);
        set_length_field(&path, at, len);
        let len_before = file_len(&path);

        assert_eq!(
            JournalFile::open(&path).unwrap_err(),
            StoreError::BadLength(at)
        );
        assert_eq!(file_len(&path), len_before);
    }
}

#[test]
fn wrong_magic_or_short_header_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for bytes in [&b"JRNX\x00\x01"[..], b"JRN", b""] {
        let path = dir.path().join("bad.jrnl");
        fs::write(&path, bytes).unwrap();
        assert_eq!(
            JournalFile::open(&path).unwrap_err(),
            StoreError::NotAJournalFile
        );
    }
}

#[test]
fn unknown_file_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    fs::write(&path, b"JRNL\x00\x02").unwrap();
    assert_eq!(
        JournalFile::open(&path).unwrap_err(),
        StoreError::UnknownFileVersion(2)
    );
}

#[test]
fn only_one_writer_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let first = JournalFile::create(&path).unwrap();
    assert_eq!(JournalFile::open(&path).unwrap_err(), StoreError::Locked);
    drop(first);
    assert!(JournalFile::open(&path).is_ok());
}

#[test]
fn create_does_not_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    write_file(&path, &entries(1));
    assert_eq!(
        JournalFile::create(&path).unwrap_err(),
        StoreError::Io(std::io::ErrorKind::AlreadyExists)
    );
    assert_eq!(JournalFile::open(&path).unwrap().entries.len(), 1);
}

#[test]
fn rewrite_replaces_every_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(5);
    write_file(&path, &list[..3]);

    let mut opened = JournalFile::open(&path).unwrap();
    opened.file.rewrite(&list[3..]).unwrap();
    drop(opened);
    assert_eq!(JournalFile::open(&path).unwrap().entries, list[3..]);
}

#[test]
fn rewrite_to_nothing_leaves_an_empty_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    write_file(&path, &entries(3));

    let mut opened = JournalFile::open(&path).unwrap();
    opened.file.rewrite(&[]).unwrap();
    opened.file.append(&entry(9)).unwrap();
    drop(opened);
    assert_eq!(JournalFile::open(&path).unwrap().entries, vec![entry(9)]);
    assert_eq!(file_len(&path), record_start(&[entry(9)], 1));
}

#[test]
fn read_never_changes_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(3);
    write_file(&path, &list);
    let cut_at = record_start(&list, 3) - 5;
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(cut_at)
        .unwrap();

    assert_eq!(JournalFile::read(&path).unwrap(), list[..2]);
    assert_eq!(file_len(&path), cut_at, "the cut-off end is left as it was");
}

#[test]
fn read_works_while_the_file_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let mut file = JournalFile::create(&path).unwrap();
    file.append(&entry(1)).unwrap();
    assert_eq!(JournalFile::read(&path).unwrap(), vec![entry(1)]);
}

#[test]
fn read_still_refuses_a_bad_middle_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(3);
    write_file(&path, &list);
    damage_record(&path, &list, 1);
    assert!(matches!(
        JournalFile::read(&path),
        Err(StoreError::BadEntry(_, _))
    ));
}

/// Enough records that opening checks them on several threads.
fn many_entries() -> Vec<SignedEnvelope> {
    entries(1500)
}

fn write_many(path: &Path, list: &[SignedEnvelope]) {
    let mut file = JournalFile::create(path).unwrap();
    file.rewrite(list).unwrap();
}

#[test]
fn a_big_file_opens_in_file_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = many_entries();
    write_many(&path, &list);
    let opened = JournalFile::open(&path).unwrap();
    assert_eq!(opened.entries, list);
    assert!(!opened.trimmed);
}

#[test]
fn a_bad_record_deep_in_a_big_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = many_entries();
    write_many(&path, &list);
    damage_record(&path, &list, 1200);
    let error = JournalFile::open(&path).unwrap_err();
    assert!(matches!(error, StoreError::BadEntry(at, _) if at == record_start(&list, 1200)));
}

#[test]
fn a_bad_last_record_in_a_big_file_is_trimmed() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = many_entries();
    write_many(&path, &list);
    damage_record(&path, &list, list.len() - 1);
    let opened = JournalFile::open(&path).unwrap();
    assert_eq!(opened.entries, list[..list.len() - 1]);
    assert!(opened.trimmed);
    assert_eq!(file_len(&path), record_start(&list, list.len() - 1));
}

#[test]
fn read_bytes_matches_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let list = entries(3);
    write_file(&path, &list);
    let whole = fs::read(&path).unwrap();
    let end = record_start(&list, 3);
    assert_eq!(
        JournalFile::read_bytes(&whole).unwrap(),
        (list.clone(), end)
    );

    let cut = &whole[..end as usize - 5];
    let good_end = record_start(&list, 2);
    assert_eq!(
        JournalFile::read_bytes(cut).unwrap(),
        (list[..2].to_vec(), good_end)
    );
    assert!(matches!(
        JournalFile::read_bytes(b"JRN"),
        Err(StoreError::NotAJournalFile)
    ));
}
