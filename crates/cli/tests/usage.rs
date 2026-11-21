// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use journal_cli::CliError;
use journal_cli::args::parse;
use journal_cli::usage::{IN_JOURNAL, TOP};

/// A usage line with sample values: "show POST [--reveal]" becomes
/// "show abcd --reveal".
fn filled(usage: &str) -> Vec<String> {
    usage
        .split_whitespace()
        .map(|word| word.trim_matches(['[', ']']))
        .map(|word| match word {
            "JOURNAL" | "NAME" => "RC",
            "POST" | "ID" => "abcd",
            "TOPIC" => "General",
            "TITLE" | "TEXT" => "words",
            "MEMBER" => "~lusab-dorif",
            "REASON" => "spam",
            "LINK" => "jrnl:00",
            "DIR" => "/tmp/usb",
            "N" => "2",
            "ADDRESS" => "127.0.0.1:1",
            "PEER" => "abcd@127.0.0.1:1",
            other => other,
        })
        .map(str::to_string)
        .collect()
}

#[test]
fn every_usage_line_is_a_real_command() {
    // A line may show more than one form: "join LINK ..., or join LINK DIR".
    for (_, line, _) in TOP {
        for usage in line.split(", or ") {
            assert!(parse(&filled(usage)).is_ok(), "{usage}");
        }
    }
    for (_, usage, _) in IN_JOURNAL {
        let mut words = vec!["RC".to_string()];
        words.extend(filled(usage));
        assert!(parse(&words).is_ok(), "RC {usage}");
    }
}

fn message(words: &[&str]) -> String {
    let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    match parse(&words) {
        Err(CliError::Usage(text)) => text,
        other => panic!("{words:?} gave {other:?}"),
    }
}

#[test]
fn every_journal_command_explains_itself() {
    for (word, usage, _) in IN_JOURNAL {
        // Too many words for any of them; sync takes any number of peers.
        if *word == "sync" {
            continue;
        }
        let text = message(&["RC", word, "a", "b", "c", "d", "e"]);
        assert!(
            text.contains(&format!("usage: journal RC {usage}")),
            "{word}: {text}"
        );
    }
}

#[test]
fn hints_name_the_journal_you_typed() {
    let text = message(&["Book Club", "show"]);
    assert!(text.contains("usage: journal Book Club show POST"));
    assert!(text.contains("as shown by: journal Book Club list"));
}

#[test]
fn a_missing_journal_is_pointed_out() {
    let text = message(&["show", "497c"]);
    assert!(text.contains("usage: journal JOURNAL show POST"));
    assert!(text.contains("Put the journal's name first."));
}

#[test]
fn unknown_words_point_to_help() {
    assert!(message(&["fly"]).ends_with("(try: journal help)"));
    assert!(message(&["RC", "fly"]).ends_with("(try: journal help)"));
}

#[test]
fn every_command_in_help_has_a_hint() {
    let commands: Vec<&str> = journal_cli::args::HELP
        .lines()
        .filter_map(|line| line.trim().strip_prefix("JOURNAL "))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();
    assert!(commands.len() >= 15, "found {commands:?}");
    for word in commands {
        assert!(
            IN_JOURNAL.iter().any(|(known, _, _)| *known == word),
            "no hint for '{word}'"
        );
    }
}
