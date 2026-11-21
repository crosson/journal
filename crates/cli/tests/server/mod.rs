#![allow(dead_code)]
//! A real `journal serve` for tests, stopped even when a test fails.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// Start `journal serve --lan` and read its node ID and an IPv4 address.
pub fn serve(home: &Path) -> (Server, String) {
    serve_on(home, "0")
}

pub fn serve_on(home: &Path, port: &str) -> (Server, String) {
    let child = Command::new(env!("CARGO_BIN_EXE_journal"))
        .arg("--home")
        .arg(home)
        .args(["serve", "--lan", "--port", port])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut server = Server(child);
    let mut lines = BufReader::new(server.0.stdout.take().unwrap()).lines();
    let mut node = String::new();
    let mut address = String::new();
    for line in lines.by_ref() {
        let line = line.unwrap();
        if let Some(id) = line.strip_prefix("node ") {
            node = id.to_string();
        }
        if let Some(addr) = line.strip_prefix("address ")
            && address.is_empty()
            && !addr.starts_with('[')
        {
            address = addr.to_string();
        }
        if line.starts_with("press Ctrl-C") {
            break;
        }
    }
    assert!(
        !node.is_empty() && !address.is_empty(),
        "serve printed no address"
    );
    (server, format!("{node}@{address}"))
}

/// A running `journal serve`, stopped even when a test fails partway.
pub struct Server(Child);

impl Drop for Server {
    /// Stop it the way a person would: Ctrl-C.
    fn drop(&mut self) {
        let pid = self.0.id().to_string();
        let _ = Command::new("kill").args(["-INT", &pid]).status();
        let _ = self.0.wait();
    }
}

pub fn stop(server: Server) {
    drop(server);
}
