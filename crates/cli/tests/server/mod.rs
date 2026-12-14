#![allow(dead_code)]
//! A real `journal serve` for tests, stopped even when a test fails.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
    let mut server = Server(child, Arc::new(Mutex::new(Vec::new())));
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
    // Keep reading, so serve can print, and tests can see what it said.
    let said = server.1.clone();
    std::thread::spawn(move || {
        for line in lines.map_while(Result::ok) {
            said.lock().unwrap().push(line);
        }
    });
    (server, format!("{node}@{address}"))
}

/// A running `journal serve`, stopped even when a test fails partway,
/// and what it printed after it started.
pub struct Server(Child, Arc<Mutex<Vec<String>>>);

impl Server {
    /// Wait up to `seconds` for a printed line that contains `text`.
    pub fn wait_for(&self, text: &str, seconds: u64) -> Option<String> {
        let end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < end {
            let found = self
                .1
                .lock()
                .unwrap()
                .iter()
                .find(|l| l.contains(text))
                .cloned();
            if found.is_some() {
                return found;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    }
}

impl Drop for Server {
    /// Stop it the way a person would: Ctrl-C. Windows has no simple way
    /// to send Ctrl-C to one program, so there we just end it.
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            let pid = self.0.id().to_string();
            let _ = Command::new("kill").args(["-INT", &pid]).status();
        }
        #[cfg(windows)]
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn stop(server: Server) {
    drop(server);
}
