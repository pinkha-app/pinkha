//! Addresses written bare in a text, which GitHub Flavored Markdown makes
//! links: `https://…`, `www.…`, `someone@example.org`.
//!
//! The reader and the writer ask the same question of the same characters.
//! That is what lets an address stay bare in the file (`VAULT-FORMAT.md` § 7,
//! N16): a text that holds one and a link to it from itself are one thing.

/// A bare address: where it ends, and what it leads to.
pub(crate) struct Address {
    pub end: usize,
    pub url: String,
}

/// The address starting at `start`, when the character before allows one.
pub(crate) fn address_at(chars: &[char], start: usize) -> Option<Address> {
    if !chars.get(start).is_some_and(char::is_ascii_alphanumeric) {
        return None;
    }
    let may_start = start
        .checked_sub(1)
        .is_none_or(|before| chars[before].is_whitespace() || "*_~(".contains(chars[before]));
    if !may_start {
        return None;
    }
    web_address(chars, start).or_else(|| email(chars, start))
}

fn web_address(chars: &[char], start: usize) -> Option<Address> {
    let starts_with = |prefix: &str| {
        prefix.chars().enumerate().all(|(k, p)| {
            chars
                .get(start + k)
                .is_some_and(|c| c.eq_ignore_ascii_case(&p))
        })
    };
    let scheme = ["https://", "http://", "ftp://"]
        .into_iter()
        .find(|scheme| starts_with(scheme));
    let host = match scheme {
        Some(scheme) => start + scheme.len(),
        None if starts_with("www.") => start,
        None => return None,
    };
    let host_end = (host..chars.len())
        .find(|&i| !(chars[i].is_alphanumeric() || matches!(chars[i], '-' | '_' | '.')))
        .unwrap_or(chars.len());
    let name: String = chars[host..host_end].iter().collect();
    if !is_host(name.trim_end_matches('.'), scheme.is_some()) {
        return None;
    }
    let stop = (host_end..chars.len())
        .find(|&i| chars[i].is_whitespace() || chars[i] == '<')
        .unwrap_or(chars.len());
    let end = without_trailing_punctuation(chars, start, stop);
    let text: String = chars[start..end].iter().collect();
    Some(Address {
        end,
        url: match scheme {
            Some(_) => text,
            None => format!("http://{text}"),
        },
    })
}

/// `may_be_short`: after a scheme, `localhost` is a host.
fn is_host(name: &str, may_be_short: bool) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    !name.is_empty()
        && (may_be_short || parts.len() > 1)
        && parts.iter().all(|part| !part.is_empty())
        && parts.iter().rev().take(2).all(|part| !part.contains('_'))
}

/// A sentence goes on after an address: its full stop, its closing
/// parenthesis and the entity that follows are not part of it.
fn without_trailing_punctuation(chars: &[char], start: usize, stop: usize) -> usize {
    let mut end = stop;
    while end > start {
        let count = |wanted: char| chars[start..end].iter().filter(|c| **c == wanted).count();
        match chars[end - 1] {
            '?' | '!' | '.' | ',' | ':' | '*' | '_' | '~' | '\'' | '"' => end -= 1,
            ')' if count(')') > count('(') => end -= 1,
            ';' => {
                let name = chars[start..end - 1]
                    .iter()
                    .rev()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .count();
                let ampersand = end - 1 - name;
                if name > 0 && ampersand > start && chars[ampersand - 1] == '&' {
                    end = ampersand - 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    end
}

fn email(chars: &[char], start: usize) -> Option<Address> {
    let is_local = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+');
    let at = (start..chars.len()).find(|&i| !is_local(chars[i]))?;
    if at == start || chars[at] != '@' {
        return None;
    }
    let is_domain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let mut end = (at + 1..chars.len())
        .find(|&i| !is_domain(chars[i]))
        .unwrap_or(chars.len());
    while end > at && chars[end - 1] == '.' {
        end -= 1;
    }
    let domain: String = chars[at + 1..end].iter().collect();
    let is_valid = domain.contains('.')
        && is_host(&domain, false)
        && !domain.ends_with(['-', '_'])
        && !chars.get(end).is_some_and(|c| *c == '@');
    let text: String = chars[start..end].iter().collect();
    is_valid.then(|| Address {
        end,
        url: format!("mailto:{text}"),
    })
}

/// Whether `url` is what `text`, written bare, leads to.
pub(crate) fn is_address_of(text: &str, url: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    address_at(&chars, 0).is_some_and(|address| address.end == chars.len() && address.url == url)
}

/// `text` cut around its addresses, each with what it leads to.
pub(crate) fn split_addresses(text: &str) -> Vec<(String, Option<String>)> {
    let mut parts = Vec::new();
    let mut rest: Vec<char> = text.chars().collect();
    while let Some((start, address)) =
        (0..rest.len()).find_map(|start| address_at(&rest, start).map(|found| (start, found)))
    {
        let after = rest.split_off(address.end);
        let written = rest.split_off(start);
        if !rest.is_empty() {
            parts.push((rest.into_iter().collect(), None));
        }
        parts.push((written.into_iter().collect(), Some(address.url)));
        rest = after;
    }
    if !rest.is_empty() {
        parts.push((rest.into_iter().collect(), None));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Option<(String, String)> {
        let chars: Vec<char> = text.chars().collect();
        address_at(&chars, 0).map(|a| (chars[..a.end].iter().collect(), a.url))
    }

    #[test]
    fn addresses_end_where_the_sentence_goes_on() {
        for (text, address) in [
            ("https://a.org/x_y.", "https://a.org/x_y"),
            ("http://localhost:8080/ and", "http://localhost:8080/"),
            ("https://a.org/x(y))", "https://a.org/x(y)"),
            ("https://a.org/?q=1&copy;", "https://a.org/?q=1"),
            ("www.a.org/x!", "www.a.org/x"),
            ("me+you@mail.org.", "me+you@mail.org"),
        ] {
            assert_eq!(
                found(text).map(|(text, _)| text),
                Some(address.into()),
                "{text}"
            );
        }
        assert_eq!(
            found("www.a.org").map(|a| a.1),
            Some("http://www.a.org".into())
        );
        assert_eq!(found("a@b.org").map(|a| a.1), Some("mailto:a@b.org".into()));
    }

    #[test]
    fn the_rest_is_text() {
        for text in [
            "https://",
            "www.",
            "www.a_b.c",
            "a@b",
            "a@b.org-",
            "file:///x",
            "@b.org",
            "3.14",
        ] {
            assert_eq!(found(text), None, "{text}");
        }
        let chars: Vec<char> = "xhttps://a.org".chars().collect();
        assert!(address_at(&chars, 1).is_none(), "inside a word");
    }
}
