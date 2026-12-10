//! Fills in `${SHOP_…}` values in shop.toml, so details such as the Discord
//! name and email can live in `.env` rather than the file, and finds a
//! setting's value in the environment or `.env`.
//!
//! In shop.toml, `${SHOP_EMAIL}` becomes the value of SHOP_EMAIL, and
//! `${SHOP_EMAIL:-commissions@example.com}` becomes that value or, when it
//! isn't set or is empty, the example after `:-` (or, on the live site,
//! nothing: see [`Unset`]). Only names starting with SHOP_ are read. Their
//! values are published on the page, so nothing else from the environment or
//! `.env` can end up there by mistake. Lines that start with `#` are comments
//! and are left as they are.
//!
//! The orders service fills them in when it opens shop.toml, and the page is
//! sent the result. The tales service and shop-tools open shop.toml the same
//! way (see `config::Config::open`). They share this so there is one rule for
//! what reaches the page, and one rule for where a setting's value comes
//! from (see [`setting`]).
//!
//! Nothing here reads the environment or a file. Each program passes in a
//! lookup for `fill`, the text of its `.env` for `read_env_file`, and both
//! for `setting`. Keep it that way, and free of browser-only code.

/// What a value that isn't set becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unset {
    /// Its example, the text after `:-`, as a sample shop shows it.
    Example,
    /// Nothing: its whole line is left out, as if it weren't in shop.toml, so
    /// the live site never shows an example. An empty line stays in its
    /// place, so line numbers in any message still match shop.toml's.
    LeaveOut,
}

/// shop.toml with its `${SHOP_…}` values filled in.
#[derive(Debug)]
pub struct Filled {
    pub text: String,
    /// The name and example of each value that wasn't set, whether it became
    /// its example or its line was left out.
    pub unset: Vec<(String, String)>,
}

/// Replaces each `${SHOP_NAME}` or `${SHOP_NAME:-example}` in `text`. A value
/// is written as it would be inside a "double-quoted" TOML string, so quotes
/// or backslashes in it can't break the file.
pub fn fill(
    text: &str,
    unset: Unset,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Filled, String> {
    let mut filled = String::with_capacity(text.len());
    let mut not_set = Vec::new();
    let mut problems = Vec::new();
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with('#') {
            filled.push_str(line);
            continue;
        }
        let mut done = String::with_capacity(line.len());
        let mut left_out = false;
        let mut rest = line;
        while let Some(start) = rest.find("${") {
            done.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else {
                problems.push(format!("{} has a ${{ with no closing }}", line.trim()));
                rest = "";
                break;
            };
            let inside = &after[..end];
            let (name, example) = match inside.split_once(":-") {
                Some((name, example)) => (name, Some(example)),
                None => (inside, None),
            };
            let valid = name.starts_with("SHOP_")
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            if !valid {
                problems.push(format!(
                    "${{{inside}}}: only names in capitals that start with SHOP_ can be used, such as ${{SHOP_EMAIL}}"
                ));
            } else {
                match (lookup(name).filter(|value| !value.is_empty()), example) {
                    (Some(value), _) => done.push_str(&escape(&value)),
                    (None, Some(example)) => {
                        match unset {
                            Unset::Example => done.push_str(example),
                            Unset::LeaveOut => left_out = true,
                        }
                        not_set.push((name.to_string(), example.to_string()));
                    }
                    (None, None) => problems.push(format!(
                        "{name} isn't set in .env, and ${{{name}}} has no example to fall back on \
                         (write it as ${{{name}:-example}})"
                    )),
                }
            }
            rest = &after[end + 1..];
        }
        done.push_str(rest);
        if left_out {
            // Only the line break stays.
            filled.push_str(&line[line.trim_end_matches(['\r', '\n']).len()..]);
        } else {
            filled.push_str(&done);
        }
    }
    if problems.is_empty() {
        Ok(Filled {
            text: filled,
            unset: not_set,
        })
    } else {
        Err(problems.join("\n"))
    }
}

/// A value as it's written inside a "double-quoted" TOML string.
fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            c if c.is_control() => escaped.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => escaped.push(c),
        }
    }
    escaped
}

/// The `NAME=value` lines of a `.env` file, read the way Docker Compose reads
/// them: blank lines and `#` comments are skipped, `export ` before a name is
/// allowed, a value may be in single or double quotes, and an unquoted value
/// ends at ` #`, where a comment starts. Later lines win over earlier ones.
pub fn read_env_file(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let line = line.strip_prefix("export ").unwrap_or(line);
            let (name, value) = line.split_once('=')?;
            let value = value.trim();
            let quoted = |quote: char| {
                value
                    .strip_prefix(quote)
                    .and_then(|inner| inner.split_once(quote))
                    .map(|(inner, _)| inner.to_string())
            };
            let value = quoted('"').or_else(|| quoted('\'')).unwrap_or_else(|| {
                value
                    .split(" #")
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            });
            Some((name.trim().to_string(), value))
        })
        .collect()
}

/// A setting's value: from the environment (`environment`), or else from the
/// lines of a `.env` file (`dot_env`, as `read_env_file` gives them, where a
/// later line wins over an earlier one). Spaces around a value are dropped,
/// and an empty value counts as not set, so an empty variable in the
/// environment never hides the one in `.env`. The orders and tales services
/// both look their settings up with this, so the same `.env` means the same
/// thing to each.
pub fn setting(
    name: &str,
    environment: impl Fn(&str) -> Option<String>,
    dot_env: &[(String, String)],
) -> Option<String> {
    let given = |value: String| Some(value.trim().to_string()).filter(|value| !value.is_empty());
    environment(name).and_then(given).or_else(|| {
        dot_env
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, value)| given(value.clone()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn a_set_value_replaces_the_example() {
        let text = "email = \"${SHOP_EMAIL:-commissions@example.com}\"\n";
        for unset in [Unset::Example, Unset::LeaveOut] {
            let filled = fill(text, unset, from(&[("SHOP_EMAIL", "me@example.org")])).unwrap();
            assert_eq!(filled.text, "email = \"me@example.org\"\n");
            assert!(filled.unset.is_empty());
        }
    }

    #[test]
    fn an_unset_or_empty_value_shows_the_example() {
        let text = "email = \"${SHOP_EMAIL:-a@example.com}\"";
        for filled in [
            fill(text, Unset::Example, from(&[])),
            fill(text, Unset::Example, from(&[("SHOP_EMAIL", "")])),
        ] {
            let filled = filled.unwrap();
            assert_eq!(filled.text, "email = \"a@example.com\"");
            assert_eq!(
                filled.unset,
                vec![("SHOP_EMAIL".to_string(), "a@example.com".to_string())]
            );
        }
    }

    #[test]
    fn the_live_site_leaves_out_what_isnt_set() {
        let text = "name = \"Shop\"\nemail = \"${SHOP_EMAIL:-a@example.com}\"\r\nnote = \"hi\"";
        for filled in [
            fill(text, Unset::LeaveOut, from(&[])),
            fill(text, Unset::LeaveOut, from(&[("SHOP_EMAIL", "")])),
        ] {
            let filled = filled.unwrap();
            // The line goes, and its line break stays, so the lines after it
            // keep their numbers.
            assert_eq!(filled.text, "name = \"Shop\"\n\r\nnote = \"hi\"");
            assert_eq!(
                filled.unset,
                vec![("SHOP_EMAIL".to_string(), "a@example.com".to_string())]
            );
        }
        // A last line with no line break leaves nothing behind.
        let last = fill("a = \"${SHOP_A:-x}\"", Unset::LeaveOut, from(&[])).unwrap();
        assert_eq!(last.text, "");
        // Nothing to fall back on is still a mistake.
        let err = fill("a = \"${SHOP_X}\"", Unset::LeaveOut, from(&[])).unwrap_err();
        assert!(err.contains("SHOP_X isn't set"), "{err}");
    }

    #[test]
    fn quotes_and_backslashes_in_a_value_stay_inside_the_string() {
        let filled = fill(
            "note = \"${SHOP_NOTE}\"",
            Unset::Example,
            from(&[("SHOP_NOTE", "say \"hi\" \\o/")]),
        )
        .unwrap();
        assert_eq!(filled.text, r#"note = "say \"hi\" \\o/""#);
    }

    #[test]
    fn mistakes_are_reported() {
        let err = fill(
            "a = \"${HOME}\"",
            Unset::Example,
            from(&[("HOME", "/root")]),
        )
        .unwrap_err();
        assert!(err.contains("start with SHOP_"), "{err}");
        let err = fill("a = \"${SHOP_X}\"", Unset::Example, from(&[])).unwrap_err();
        assert!(err.contains("SHOP_X isn't set"), "{err}");
        let err = fill("a = \"${SHOP_X\"", Unset::Example, from(&[])).unwrap_err();
        assert!(err.contains("no closing"), "{err}");
    }

    #[test]
    fn comments_are_left_alone() {
        let text = "# write ${SHOP_X} like this\n";
        for unset in [Unset::Example, Unset::LeaveOut] {
            assert_eq!(fill(text, unset, from(&[])).unwrap().text, text);
        }
    }

    // vars itself needs no TOML parser, but this test reads what it filled
    // in, so it only runs with the feature that brings one.
    #[cfg(feature = "toml")]
    #[test]
    fn the_sample_shop_fills_in_every_way() {
        let shop = include_str!("../tests/sample-shop/shop.toml");
        let examples = fill(shop, Unset::Example, from(&[])).unwrap();
        assert!(examples.text.contains("discord = \"your.discord.name\""));
        assert!(
            examples
                .text
                .contains("email = \"commissions@example.com\"")
        );
        assert!(examples.text.contains("x = \"https://x.com/your-handle\""));
        assert_eq!(examples.unset.len(), 5);
        crate::config::Config::from_toml(&examples.text)
            .expect("filled-in shop.toml should be valid");

        let left_out = fill(shop, Unset::LeaveOut, from(&[])).unwrap();
        assert_eq!(left_out.unset, examples.unset);
        assert_eq!(left_out.text.lines().count(), shop.lines().count());
        let without = crate::config::Config::from_toml(&left_out.text)
            .expect("shop.toml without its contacts should be valid");
        assert_eq!(without.contact.discord, None);
        assert_eq!(without.contact.email, None);
        assert_eq!(without.social.x, None);

        let real = fill(
            shop,
            Unset::LeaveOut,
            from(&[
                ("SHOP_DISCORD", "someone"),
                ("SHOP_EMAIL", "shop@example.net"),
                ("SHOP_DISCORD_PROFILE", "https://discord.com/users/1"),
                ("SHOP_X_PROFILE", "https://x.com/someone"),
                (
                    "SHOP_LODESTONE_PROFILE",
                    "https://eu.finalfantasyxiv.com/lodestone/character/1/",
                ),
            ]),
        )
        .unwrap();
        assert!(real.text.contains("discord = \"someone\""));
        assert!(real.text.contains("email = \"shop@example.net\""));
        assert!(real.text.contains("x = \"https://x.com/someone\""));
        assert!(real.unset.is_empty());
    }

    #[test]
    fn env_files_are_read_like_docker_compose() {
        let vars = read_env_file(
            "# comment\n\nSHOP_A=plain value # note\nexport SHOP_B=\"in # quotes\"\nSHOP_C='single'\nSHOP_D=\nSHOP_A=later\n",
        );
        assert_eq!(
            vars,
            vec![
                ("SHOP_A".to_string(), "plain value".to_string()),
                ("SHOP_B".to_string(), "in # quotes".to_string()),
                ("SHOP_C".to_string(), "single".to_string()),
                ("SHOP_D".to_string(), String::new()),
                ("SHOP_A".to_string(), "later".to_string()),
            ]
        );
    }

    #[test]
    fn a_setting_comes_from_the_environment_then_dot_env() {
        let dot_env =
            read_env_file("SHOP_STATUS=closed\nORDERS_PER_HOUR=3\nORDERS_PER_HOUR= 5 \nEMPTY=\n");
        let none = |_: &str| None;
        // Only .env has it. A later line wins.
        assert_eq!(
            setting("SHOP_STATUS", none, &dot_env).as_deref(),
            Some("closed")
        );
        assert_eq!(
            setting("ORDERS_PER_HOUR", none, &dot_env).as_deref(),
            Some("5")
        );
        assert_eq!(setting("MISSING", none, &dot_env), None);
        assert_eq!(setting("EMPTY", none, &dot_env), None);

        // Set in the environment: that wins, with the spaces around it gone.
        let set = from(&[("SHOP_STATUS", " busy ")]);
        assert_eq!(
            setting("SHOP_STATUS", set, &dot_env).as_deref(),
            Some("busy")
        );

        // Set but empty in the environment: it counts as not set, so .env's
        // value is used.
        let empty = from(&[("SHOP_STATUS", ""), ("ORDERS_PER_HOUR", "   ")]);
        assert_eq!(
            setting("SHOP_STATUS", &empty, &dot_env).as_deref(),
            Some("closed")
        );
        assert_eq!(
            setting("ORDERS_PER_HOUR", &empty, &dot_env).as_deref(),
            Some("5")
        );
        assert_eq!(setting("SHOP_STATUS", &empty, &[]), None);
    }
}
