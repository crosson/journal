#![no_main]
#![forbid(unsafe_code)]

use std::sync::{Mutex, OnceLock};

use journal_daemon::home::Home;
use journal_daemon::journals;
use journal_store::IdentityStore;
use journal_sync::activity::Activity;
use journal_sync::peers::KnownPeers;
use journal_sync::session::{Local, Me, Nodes, Session};
use journal_sync::wire::{Message, decode_message, frame_len};
use libfuzzer_sys::fuzz_target;

/// One small journal on disk, made once and shared by every run.
fn local() -> &'static Mutex<Local> {
    static LOCAL: OnceLock<Mutex<Local>> = OnceLock::new();
    LOCAL.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("journal-fuzz-{}", std::process::id()));
        let home_arg = dir.display().to_string();
        for words in [vec!["init"], vec!["create", "fuzz"]] {
            let mut all = vec!["--home".to_string(), home_arg.clone()];
            all.extend(words.iter().map(|w| w.to_string()));
            journal_cli::run(&all, &mut std::io::empty(), &mut std::io::sink()).unwrap();
        }
        let home = Home::at(dir);
        let open = journals::open(&home, "fuzz").unwrap();
        let identity_store = IdentityStore::open(&home.identities_dir()).unwrap();
        Mutex::new(Local {
            store: open.store,
            identity_store,
            identities: open.identities,
            me: Some(Me {
                identity: open.me.id,
                device: open.me.device,
            }),
            peers: KnownPeers::new(),
            activity: Activity::default(),
        })
    })
}

fuzz_target!(|data: &[u8]| {
    let Ok(mut local) = local().lock() else {
        return;
    };
    // First byte: bit 0 picks the side; bit 1 points any subscribe at our
    // journal, whose ID is random, so the fuzzer can get past subscribing.
    let Some((flags, mut rest)) = data.split_first() else {
        return;
    };
    let nodes = Nodes {
        ours: [1; 32],
        theirs: [2; 32],
    };
    let mut session = if flags & 1 == 0 {
        Session::open(local.store.id(), nodes).0
    } else {
        Session::answer(nodes)
    };
    // Whatever arrives, in any order, the session answers or ends; it
    // never panics.
    while let Some(prefix) = rest.first_chunk::<4>() {
        let Ok(len) = frame_len(*prefix) else {
            return;
        };
        let Some(body) = rest.get(4..4 + len) else {
            return;
        };
        rest = &rest[4 + len..];
        let Ok(mut message) = decode_message(body) else {
            return;
        };
        if let Message::Subscribe { journal } = &mut message
            && flags & 2 != 0
        {
            *journal = local.store.id();
        }
        if session.handle(message, &mut local).is_err() {
            return;
        }
    }
});
