// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Rules for the page in `ui/`, checked by reading its files:
//! - HTML gets in only through `setSafeHtml` in dom.js.
//! - No inline scripts, styles, or event handlers.
//! - Only api.js talks to the daemon, and only with listed commands.
//! - The CSP stays strict.

use std::fs;
use std::path::{Path, PathBuf};

fn app_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every file in ui/, as (name, text).
fn ui_files() -> Vec<(String, String)> {
    let mut found = Vec::new();
    for item in fs::read_dir(app_dir().join("ui")).unwrap() {
        let path = item.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        found.push((name, fs::read_to_string(&path).unwrap()));
    }
    assert!(found.len() >= 4, "ui files went missing");
    found
}

/// The lines that are code: comment lines are left out.
fn code_lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| {
            let line = line.trim_start();
            !line.starts_with("//") && !line.starts_with("/*") && !line.starts_with('*')
        })
        .collect()
}

#[test]
fn html_gets_in_only_through_the_one_helper() {
    for (name, text) in ui_files() {
        let uses = code_lines(&text)
            .iter()
            .filter(|line| line.contains("innerHTML"))
            .count();
        let allowed = if name == "dom.js" { 1 } else { 0 };
        assert_eq!(uses, allowed, "innerHTML in {name}");
    }
}

#[test]
fn nothing_runs_text_as_code_or_html() {
    let banned = [
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "eval(",
        "new Function",
        "srcdoc",
        "javascript:",
        "createContextualFragment",
        "DOMParser",
    ];
    for (name, text) in ui_files() {
        for line in code_lines(&text) {
            for word in banned {
                assert!(!line.contains(word), "{word} in {name}: {line}");
            }
        }
    }
}

#[test]
fn the_page_has_no_inline_scripts_styles_or_handlers() {
    let html = fs::read_to_string(app_dir().join("ui/index.html")).unwrap();
    for tag in html.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or("");
        let lower = tag.to_ascii_lowercase();
        if lower.starts_with("script") {
            assert!(lower.contains("src="), "inline script: <{tag}>");
        }
        assert!(!lower.starts_with("style"), "inline style block");
        assert!(!lower.contains(" style="), "inline style: <{tag}>");
        for word in lower.split_whitespace().skip(1) {
            assert!(!word.starts_with("on"), "handler: <{tag}>");
        }
    }
    let scripts: Vec<&str> = html.split("</script>").collect();
    for part in scripts {
        if let Some(open) = part.rfind("<script") {
            let after = &part[open..];
            let body = after.split_once('>').map_or("", |(_, b)| b);
            assert!(body.trim().is_empty(), "script with a body");
        }
    }
}

#[test]
fn only_api_js_talks_to_the_daemon() {
    for (name, text) in ui_files() {
        if name != "api.js" {
            assert!(!text.contains("__TAURI__"), "{name} talks to tauri");
        }
    }
}

/// The quoted names in build.rs's COMMANDS list.
fn listed_commands() -> Vec<String> {
    let build = fs::read_to_string(app_dir().join("build.rs")).unwrap();
    let list = build.split("COMMANDS").nth(1).unwrap();
    let list = list.split("];").next().unwrap();
    list.split('"')
        .skip(1)
        .step_by(2)
        .map(String::from)
        .collect()
}

fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_command_is_listed_allowed_and_handled() {
    let commands = listed_commands();
    assert!(commands.len() >= 10);
    let capability = read_json(&app_dir().join("capabilities/main.json"));
    let allowed: Vec<String> = capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_string())
        .collect();
    let main = fs::read_to_string(app_dir().join("src/main.rs")).unwrap();
    for command in &commands {
        let permission = format!("allow-{}", command.replace('_', "-"));
        assert!(allowed.contains(&permission), "{permission} missing");
        let handled = main.contains(&format!("commands::{command},"))
            || main.contains(&format!("writes::{command},"))
            || main.contains(&format!("people::{command},"))
            || main.contains(&format!("notify::{command},"))
            || main.contains(&format!("seed::{command},"))
            || main.contains(&format!("create::{command},"))
            || main.contains(&format!("join::{command},"))
            || main.contains(&format!("forking::{command},"))
            || main.contains(&format!("status::{command},"))
            || main.contains(&format!("approvals::{command},"))
            || main.contains(&format!("devices::{command},"))
            || main.contains(&format!("info::{command},"))
            || main.contains(&format!("manage::{command},"))
            || main.contains(&format!("admins::{command},"))
            || main.contains(&format!("volumes::{command},"))
            || main.contains(&format!("keeping::{command},"))
            || main.contains(&format!("muting::{command},"))
            || main.contains(&format!("mentions::{command},"))
            || main.contains(&format!("links::{command},"));
        assert!(handled, "{command} is not handled");
    }
    // Nothing else: only our commands and the two event calls.
    let ours = commands.len() + 2;
    assert_eq!(allowed.len(), ours, "extra permissions: {allowed:?}");
    let api = fs::read_to_string(app_dir().join("ui/api.js")).unwrap();
    for call in api.split("call(\"").skip(1) {
        let name = call.split('"').next().unwrap();
        assert!(commands.iter().any(|c| c == name), "api.js calls {name}");
    }
}

#[test]
fn the_content_security_policy_stays_strict() {
    let config = read_json(&app_dir().join("tauri.conf.json"));
    let security = &config["app"]["security"];
    assert_eq!(security["freezePrototype"], true);
    let csp = security["csp"].as_object().unwrap();
    for (key, value) in csp {
        let value = value.as_str().unwrap();
        assert!(!value.contains("unsafe"), "{key}: {value}");
        assert!(!value.contains('*'), "{key}: {value}");
        // Tauri's own call channel is the one web address allowed.
        if key != "connect-src" {
            assert!(
                !value.contains("http:") && !value.contains("https:"),
                "{key}"
            );
        }
        assert!(!value.contains("data:"), "{key}: {value}");
    }
    assert_eq!(csp["default-src"], "'self'");
    assert_eq!(csp["script-src"], "'self'");
    assert_eq!(csp["object-src"], "'none'");
    assert_eq!(csp["connect-src"], "ipc: http://ipc.localhost");
    assert!(
        security
            .get("dangerousDisableAssetCspModification")
            .is_none()
    );
    assert!(config["app"]["windows"].as_array().unwrap().is_empty());
}

/// Windows builds stop without this icon; Linux never needs it.
#[test]
fn the_windows_icon_is_there() {
    let icon = fs::read(app_dir().join("icons/icon.ico")).unwrap();
    assert_eq!(&icon[..4], &[0, 0, 1, 0], "not an .ico file");
}
