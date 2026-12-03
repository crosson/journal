//! Mentions in a web edit (SPEC §4.4): `@[n]` shows as `@~name`, and
//! turns back into a mention on save. The web can't add new ones yet.

use journal_core::Id;

use crate::read::name_of;

/// The words for the edit box: each `@[n]` as `@~name`.
pub fn to_editable(words: &str, mentions: &[Id]) -> String {
    let mut out = String::new();
    let mut rest = words;
    while let Some(at) = rest.find("@[") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match placeholder(rest).and_then(|(n, len)| Some((mentions.get(n - 1)?, len))) {
            Some((id, len)) => {
                out.push('@');
                out.push_str(&name_of(id));
                rest = &rest[len..];
            }
            None => {
                out.push_str("@[");
                rest = &rest[2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The words to save, and who they mention: each `@~name` of someone in
/// `mentions` becomes `@[n]`, numbered by first use.
pub fn to_saved(text: &str, mentions: &[Id]) -> (String, Vec<Id>) {
    let labels: Vec<(String, Id)> = mentions
        .iter()
        .map(|id| (format!("@{}", name_of(id)), *id))
        .collect();
    let mut used: Vec<Id> = Vec::new();
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match labels
            .iter()
            .find(|(label, _)| rest.starts_with(label.as_str()))
        {
            Some((label, id)) => {
                if !used.contains(id) {
                    used.push(*id);
                }
                let n = used.iter().position(|u| u == id).unwrap_or(0) + 1;
                out.push_str(&format!("@[{n}]"));
                rest = &rest[label.len()..];
            }
            None => {
                out.push('@');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    (out, used)
}

/// `@[n]` at the start, as n and its length. One or two digits, like the app.
fn placeholder(text: &str) -> Option<(usize, usize)> {
    let digits: String = text[2..].chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || digits.len() > 2 || !text[2 + digits.len()..].starts_with(']') {
        return None;
    }
    let n: usize = digits.parse().ok()?;
    (n > 0).then_some((n, digits.len() + 3))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(byte: u8) -> Id {
        Id::hash_of(&[byte])
    }

    #[test]
    fn mentions_show_as_names() {
        let (sam, ann) = (person(1), person(2));
        let shown = to_editable("hi @[2] and @[1], @[1]!", &[sam, ann]);
        let expected = format!(
            "hi @{} and @{}, @{}!",
            name_of(&ann),
            name_of(&sam),
            name_of(&sam)
        );
        assert_eq!(shown, expected);
    }

    #[test]
    fn unknown_placeholders_stay_as_typed() {
        let sam = person(1);
        assert_eq!(
            to_editable("@[3] @[0] @[x] @[123] @[", &[sam]),
            "@[3] @[0] @[x] @[123] @["
        );
    }

    #[test]
    fn names_turn_back_into_mentions() {
        let (sam, ann) = (person(1), person(2));
        let words = "hi @[2] and @[1], @[1]!";
        let shown = to_editable(words, &[sam, ann]);
        let (saved, used) = to_saved(&shown, &[sam, ann]);
        assert_eq!(saved, "hi @[1] and @[2], @[2]!");
        assert_eq!(used, vec![ann, sam]);
    }

    #[test]
    fn a_name_taken_out_is_no_longer_mentioned() {
        let (sam, ann) = (person(1), person(2));
        let text = format!("just @{} now", name_of(&ann));
        let (saved, used) = to_saved(&text, &[sam, ann]);
        assert_eq!(saved, "just @[1] now");
        assert_eq!(used, vec![ann]);
    }

    #[test]
    fn nobody_new_can_be_mentioned() {
        let (sam, stranger) = (person(1), person(9));
        let text = format!("hi @{} and @{}", name_of(&stranger), name_of(&sam));
        let (saved, used) = to_saved(&text, &[sam]);
        assert_eq!(saved, format!("hi @{} and @[1]", name_of(&stranger)));
        assert_eq!(used, vec![sam]);
    }

    #[test]
    fn other_text_is_kept() {
        let text = "mail me@example.com, ünïcode @ end @";
        assert_eq!(to_saved(text, &[person(1)]), (text.to_string(), vec![]));
        assert_eq!(to_editable(text, &[person(1)]), text);
    }
}
