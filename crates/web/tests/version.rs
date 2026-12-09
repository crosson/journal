use std::process::Command;

#[test]
fn version_prints_the_release_and_stops() {
    let output = Command::new(env!("CARGO_BIN_EXE_journal-web"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    let shown = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        shown,
        format!("journal-web {}\n", env!("CARGO_PKG_VERSION"))
    );
}
