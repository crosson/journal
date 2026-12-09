//! Reading the JSON of write requests, without a site around it.

use journal_core::{Id, SecretKey};
use journal_daemon::hex::{id_to_hex, to_hex};
use journal_daemon::web_write::WebWrite;
use journal_web::asks::{
    read_admit, read_hand_in, read_join, read_prepare, read_renew, read_renewed, read_signup,
};

fn key() -> String {
    to_hex(SecretKey::from_bytes(&[1; 32]).public_key().as_bytes())
}

fn id() -> String {
    id_to_hex(&Id::hash_of(b"something"))
}

#[test]
fn reads_a_post() {
    let ask = format!(
        r#"{{"key":"{}","topic":"{}","title":"Hi","text":"Hello"}}"#,
        key(),
        id()
    );
    let prepare = read_prepare(ask.as_bytes()).expect("a post");
    assert!(prepare.last.is_none());
    match prepare.write {
        WebWrite::Post { title, text, .. } => {
            assert_eq!((title, text), ("Hi".into(), "Hello".into()))
        }
        _ => panic!("not a post"),
    }
}

#[test]
fn refuses_odd_prepares() {
    let (key, id) = (key(), id());
    let asks = [
        // Not JSON, or a field we don't know.
        "nope".to_string(),
        format!(r#"{{"key":"{key}","delete":"{id}","color":"red"}}"#),
        // A star with words, or two kinds of write at once.
        format!(r#"{{"key":"{key}","post":"{id}","star":true,"text":"x"}}"#),
        format!(r#"{{"key":"{key}","edit":"{id}","delete":"{id}","text":"x"}}"#),
        // `uses` without `invite_pub`, an invite without its signature.
        format!(r#"{{"key":"{key}","delete":"{id}","uses":3}}"#),
        format!(r#"{{"key":"{key}","join":true,"invite":"{id}"}}"#),
        // A key in capitals, and a bad ID.
        format!(r#"{{"key":"{}","delete":"{id}"}}"#, key.to_uppercase()),
        format!(r#"{{"key":"{key}","delete":"+{}"}}"#, &id[1..]),
    ];
    for ask in asks {
        assert!(read_prepare(ask.as_bytes()).is_none(), "{ask}");
    }
}

#[test]
fn reads_hand_ins_and_refuses_bad_hex() {
    let handed = read_hand_in(br#"{"entry":"0aff","body":"01"}"#).expect("a hand-in");
    assert_eq!(
        (handed.entry, handed.body),
        (vec![0x0a, 0xff], Some(vec![1]))
    );
    assert!(read_hand_in(br#"{"entry":"0aff","body":"0"}"#).is_none());
    assert!(read_hand_in(br#"{"entry":"zz"}"#).is_none());
    assert!(read_renewed(br#"{"entry":"0aff"}"#).is_some());
    assert!(read_renewed(br#"{"entry":"0aff","body":"01"}"#).is_none());
}

#[test]
fn reads_sign_up_asks() {
    let (key, id) = (key(), id());
    let signup = format!(r#"{{"root":"{key}","next_root_hash":"{id}","device":"{key}"}}"#);
    assert!(read_signup(signup.as_bytes()).is_some());
    let admit = format!(r#"{{"identity":"{id}","device":"{key}"}}"#);
    assert!(read_admit(admit.as_bytes()).is_some_and(|a| a.invite.is_none()));
    let half = format!(r#"{{"identity":"{id}","device":"{key}","invite_sig":"00"}}"#);
    assert!(read_admit(half.as_bytes()).is_none());
    assert!(read_join(br#"{"inception":"00","cert":"01","admit":"02"}"#).is_some());
    assert!(read_join(br#"{"inception":"00","cert":"01"}"#).is_none());
    let renew = format!(r#"{{"identity":"{id}","device":"{key}","last":"{id}"}}"#);
    assert!(read_renew(renew.as_bytes()).is_some());
}

#[test]
fn ids_and_signatures_have_one_form() {
    let (key, id) = (key(), id());
    let admit = |identity: &str, sig: &str| {
        let text = format!(
            r#"{{"identity":"{identity}","device":"{key}","invite":"{id}","invite_sig":"{sig}"}}"#
        );
        read_admit(text.as_bytes())
    };
    let sig = "0a".repeat(64);
    assert!(admit(&id, &sig).is_some());
    assert!(admit(&id.to_uppercase(), &sig).is_none());
    assert!(admit(&format!(" {id}"), &sig).is_none());
    assert!(admit(&id, &sig.to_uppercase()).is_none());
    assert!(admit(&id, &format!("{sig} ")).is_none());
}
