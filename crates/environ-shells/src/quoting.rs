//! Shell-specific literal quoting primitives.
//!
//! Every generated value passes through exactly one of these functions. Do not replace
//! them with a generic shell-escaping crate: each shell has different rules and every
//! function here is backed by live-shell round-trip tests.

/// POSIX single-quote quoting for bash, zsh, sh/dash and ksh.
pub fn quote_posix(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// fish single-quote quoting. Inside single quotes only `\` and `'` are special.
pub fn quote_fish(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

/// PowerShell single-quote quoting: a quote is doubled, everything else is literal.
pub fn quote_pwsh(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            out.push_str("''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_quotes() {
        assert_eq!(quote_posix("plain"), "'plain'");
        assert_eq!(quote_posix("it's"), "'it'\\''s'");
        assert_eq!(
            quote_posix("$HOME `id` \"x\" \\ \n"),
            "'$HOME `id` \"x\" \\ \n'"
        );
    }

    #[test]
    fn fish_quotes() {
        assert_eq!(quote_fish("plain"), "'plain'");
        assert_eq!(quote_fish("it's"), "'it\\'s'");
        assert_eq!(quote_fish("a\\b"), "'a\\\\b'");
        assert_eq!(quote_fish("$HOME (id)"), "'$HOME (id)'");
    }

    #[test]
    fn pwsh_quotes() {
        assert_eq!(quote_pwsh("it's"), "'it''s'");
        assert_eq!(quote_pwsh("$(rm x)"), "'$(rm x)'");
    }
}
