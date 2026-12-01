//! The dotenv syntax this crate accepts, parsed without any variable expansion.
//!
//! - UTF-8, an optional byte order mark, lines ending in `\n` or `\r\n`.
//! - Blank lines and lines whose first non-blank character is `#` are ignored.
//! - `[export ]KEY=VALUE`, whitespace around the key and the `=` trimmed; a key is `[A-Za-z_][A-Za-z0-9_.-]*`.
//! - `'single'`: literal up to the closing quote, may span lines.
//! - `"double"`: may span lines; the escapes `\n`, `\r`, `\t`, `\\`, `\"` and `\$`, any other backslash stays.
//! - After a closing quote only whitespace or a `#` comment may follow.
//! - Unquoted: literal up to the end of the line or a ` #` comment, trimmed; inner spaces and backslashes are kept.
//! - `$` is an ordinary character everywhere.
//!
//! A [`ParseError`] names the line and the key, never any text of the line: a malformed line may hold a secret.

use std::fmt;

/// Why the text is not valid dotenv. Holds no text of the input besides a key that was valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParseError {
    pub line: usize,
    pub key: Option<String>,
    pub reason: Reason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reason {
    MissingEquals,
    InvalidKey,
    UnterminatedSingleQuote,
    UnterminatedDoubleQuote,
    TextAfterClosingQuote,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}", self.line)?;
        if let Some(key) = &self.key {
            write!(f, " (key {key})")?;
        }
        let reason = match self.reason {
            Reason::MissingEquals => "expected KEY=VALUE, found no `=`",
            Reason::InvalidKey => "the key is not a valid name ([A-Za-z_][A-Za-z0-9_.-]*)",
            Reason::UnterminatedSingleQuote => "the single-quoted value has no closing quote",
            Reason::UnterminatedDoubleQuote => "the double-quoted value has no closing quote",
            Reason::TextAfterClosingQuote => {
                "only whitespace or a `#` comment may follow the closing quote"
            }
        };
        write!(f, ": {reason}")
    }
}

/// Every `KEY=VALUE` entry of `text` in file order (duplicates included).
pub(super) fn parse(text: &str) -> Result<Vec<(String, String)>, ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parser = Parser {
        text,
        pos: 0,
        line: 1,
    };
    let mut entries = Vec::new();
    while let Some(entry) = parser.next_entry()? {
        entries.push(entry);
    }
    Ok(entries)
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    line: usize,
}

impl<'a> Parser<'a> {
    fn next_entry(&mut self) -> Result<Option<(String, String)>, ParseError> {
        while self.pos < self.text.len() {
            let content = self.current_line().trim_start();
            if content.is_empty() || content.starts_with('#') {
                self.skip_line();
            } else {
                return self.entry().map(Some);
            }
        }
        Ok(None)
    }

    /// The rest of the current line, without its `\n` (a `\r` before it stays).
    fn current_line(&self) -> &'a str {
        let rest = &self.text[self.pos..];
        &rest[..rest.find('\n').unwrap_or(rest.len())]
    }

    fn skip_line(&mut self) {
        match self.text[self.pos..].find('\n') {
            Some(newline) => {
                self.pos += newline + 1;
                self.line += 1;
            }
            None => self.pos = self.text.len(),
        }
    }

    fn fail(&self, key: Option<&str>, reason: Reason) -> ParseError {
        ParseError {
            line: self.line,
            key: key.map(str::to_owned),
            reason,
        }
    }

    fn entry(&mut self) -> Result<(String, String), ParseError> {
        let line = self.current_line();
        let Some(equals) = line.find('=') else {
            return Err(self.fail(None, Reason::MissingEquals));
        };
        let key = without_export(line[..equals].trim());
        if !is_valid_key(key) {
            return Err(self.fail(None, Reason::InvalidKey));
        }
        let after_equals = &line[equals + 1..];
        let value_start = self.pos
            + equals
            + 1
            + (after_equals.len() - after_equals.trim_start_matches([' ', '\t']).len());
        let value = match self.text[value_start..].chars().next() {
            Some('\'') => self.single_quoted(key, value_start + 1)?,
            Some('"') => self.double_quoted(key, value_start + 1)?,
            _ => {
                let value = unquoted(after_equals).to_owned();
                self.skip_line();
                value
            }
        };
        Ok((key.to_owned(), value))
    }

    fn single_quoted(&mut self, key: &str, body_start: usize) -> Result<String, ParseError> {
        let Some(length) = self.text[body_start..].find('\'') else {
            return Err(self.fail(Some(key), Reason::UnterminatedSingleQuote));
        };
        let value = self.text[body_start..body_start + length].replace("\r\n", "\n");
        self.after_closing_quote(key, body_start + length + 1)?;
        Ok(value)
    }

    fn double_quoted(&mut self, key: &str, body_start: usize) -> Result<String, ParseError> {
        let mut value = String::new();
        let mut chars = self.text[body_start..].char_indices().peekable();
        let close = loop {
            match chars.next() {
                None => return Err(self.fail(Some(key), Reason::UnterminatedDoubleQuote)),
                Some((offset, '"')) => break body_start + offset,
                Some((_, '\\')) => match chars.next() {
                    None => return Err(self.fail(Some(key), Reason::UnterminatedDoubleQuote)),
                    Some((_, 'n')) => value.push('\n'),
                    Some((_, 'r')) => value.push('\r'),
                    Some((_, 't')) => value.push('\t'),
                    Some((_, escaped @ ('\\' | '"' | '$'))) => value.push(escaped),
                    Some((_, other)) => {
                        value.push('\\');
                        value.push(other);
                    }
                },
                Some((_, '\r')) if chars.peek().is_some_and(|&(_, c)| c == '\n') => {}
                Some((_, c)) => value.push(c),
            }
        };
        self.after_closing_quote(key, close + 1)?;
        Ok(value)
    }

    /// Moves past a quoted value that ends before `end` and checks the rest of its last line.
    fn after_closing_quote(&mut self, key: &str, end: usize) -> Result<(), ParseError> {
        self.line += self.text[self.pos..end].matches('\n').count();
        self.pos = end;
        let tail = self.current_line().trim();
        if !(tail.is_empty() || tail.starts_with('#')) {
            return Err(self.fail(Some(key), Reason::TextAfterClosingQuote));
        }
        self.skip_line();
        Ok(())
    }
}

/// `export KEY` is `KEY`; a key named `export` stays.
fn without_export(key_part: &str) -> &str {
    key_part
        .strip_prefix("export")
        .filter(|rest| rest.starts_with([' ', '\t']))
        .map_or(key_part, str::trim_start)
}

fn is_valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// An unquoted value: up to the end of the line or a `#` that follows whitespace, trimmed.
fn unquoted(after_equals: &str) -> &str {
    let comment = after_equals
        .char_indices()
        .find(|&(offset, c)| c == '#' && after_equals[..offset].ends_with([' ', '\t']))
        .map_or(after_equals.len(), |(offset, _)| offset);
    after_equals[..comment].trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(text: &str) -> Vec<(String, String)> {
        parse(text).unwrap_or_else(|e| panic!("{text:?} did not parse: {e}"))
    }

    fn one(text: &str) -> (String, String) {
        let entries = pairs(text);
        assert_eq!(entries.len(), 1, "{text:?} gave {entries:?}");
        entries.into_iter().next().unwrap()
    }

    #[test]
    fn valid_inputs_table() {
        let cases: &[(&str, &str, &str)] = &[
            // Unquoted: trimmed, inner spaces kept, backslashes and `$` literal.
            ("KEY=value", "KEY", "value"),
            ("  KEY  =  value  ", "KEY", "value"),
            (
                "SINGLESTORE_PASSWORD=my pass",
                "SINGLESTORE_PASSWORD",
                "my pass",
            ),
            ("PASSWORD=it's", "PASSWORD", "it's"),
            (
                "SINGLESTORE_PASSWORD=Abc$xyz9!",
                "SINGLESTORE_PASSWORD",
                "Abc$xyz9!",
            ),
            ("KEY=${HOME}/x", "KEY", "${HOME}/x"),
            ("KEY=a\\nb\\", "KEY", "a\\nb\\"),
            ("KEY=", "KEY", ""),
            ("KEY=   ", "KEY", ""),
            ("KEY=value # a comment", "KEY", "value"),
            ("KEY=value\t# a comment", "KEY", "value"),
            ("KEY=val#ue", "KEY", "val#ue"),
            ("KEY=#value", "KEY", "#value"),
            ("KEY= # only a comment", "KEY", ""),
            ("KEY=a=b", "KEY", "a=b"),
            ("KEY=say \"hi\"", "KEY", "say \"hi\""),
            // Keys.
            ("_KEY.a-b9=1", "_KEY.a-b9", "1"),
            ("export KEY=1", "KEY", "1"),
            ("export\tKEY = 1", "KEY", "1"),
            ("export=1", "export", "1"),
            ("export = 1", "export", "1"),
            // Single quotes: literal.
            ("KEY='a $b \\n # c'", "KEY", "a $b \\n # c"),
            ("KEY='it\"s'", "KEY", "it\"s"),
            ("KEY=  'v'  # comment", "KEY", "v"),
            ("KEY='v'#comment", "KEY", "v"),
            ("KEY=''", "KEY", ""),
            ("KEY='line1\nline2'", "KEY", "line1\nline2"),
            ("KEY='line1\r\nline2'\r\n", "KEY", "line1\nline2"),
            // Double quotes: escapes, unknown escapes kept, no expansion.
            ("KEY=\"a\\nb\\tc\\rd\"", "KEY", "a\nb\tc\rd"),
            ("KEY=\"q\\\"q \\\\ \\$x\"", "KEY", "q\"q \\ $x"),
            ("KEY=\"\\d\\w\"", "KEY", "\\d\\w"),
            ("KEY=\"Abc$xyz9!\"", "KEY", "Abc$xyz9!"),
            ("KEY=\"${HOME}\"", "KEY", "${HOME}"),
            (
                "KEY=\"a # not a comment\" # comment",
                "KEY",
                "a # not a comment",
            ),
            ("KEY=\"line1\nline2\"", "KEY", "line1\nline2"),
            ("KEY=\"line1\r\nline2\"\r\n", "KEY", "line1\nline2"),
            ("KEY=\"it's\"", "KEY", "it's"),
            // Byte order mark and CRLF.
            ("\u{feff}KEY=value", "KEY", "value"),
            ("KEY=value\r\n", "KEY", "value"),
            ("KEY=value # c\r\n", "KEY", "value"),
        ];
        for &(text, key, value) in cases {
            assert_eq!(
                one(text),
                (key.to_owned(), value.to_owned()),
                "input: {text:?}"
            );
        }
    }

    #[test]
    fn comments_blank_lines_and_multi_line_values_keep_line_numbers() {
        let text = "\u{feff}# header\r\n\r\n   \n  # indented comment\nA=1\r\nB='x\ny'\nC=\"p\nq\" # c\nexport D = d \n";
        assert_eq!(
            pairs(text),
            [
                ("A".into(), "1".into()),
                ("B".into(), "x\ny".into()),
                ("C".into(), "p\nq".into()),
                ("D".into(), "d".into()),
            ]
        );
        // Two multi-line values: the line after `export D` is line 11.
        let error = parse(&format!("{text}broken\n")).unwrap_err();
        assert_eq!(error.line, 11);
        assert_eq!(error.reason, Reason::MissingEquals);
    }

    #[test]
    fn duplicates_are_kept_in_file_order() {
        assert_eq!(
            pairs("A=1\nA=2\n"),
            [("A".into(), "1".into()), ("A".into(), "2".into())]
        );
    }

    #[test]
    fn malformed_inputs_name_line_and_key_but_never_the_text() {
        let cases: &[(&str, usize, Option<&str>, Reason, &str)] = &[
            (
                "A=1\nhunter2secret\n",
                2,
                None,
                Reason::MissingEquals,
                "hunter2secret",
            ),
            ("my pass word=x", 1, None, Reason::InvalidKey, "pass"),
            ("9KEY=topsecret", 1, None, Reason::InvalidKey, "topsecret"),
            ("=topsecret", 1, None, Reason::InvalidKey, "topsecret"),
            (
                "PASSWORD='it's\nOTHER=more secret\n",
                1,
                Some("PASSWORD"),
                Reason::TextAfterClosingQuote,
                "it's",
            ),
            (
                "A=1\nPASSWORD='topsecret\nB=2\n",
                2,
                Some("PASSWORD"),
                Reason::UnterminatedSingleQuote,
                "topsecret",
            ),
            (
                "PASSWORD=\"topsecret\nB=2\n",
                1,
                Some("PASSWORD"),
                Reason::UnterminatedDoubleQuote,
                "topsecret",
            ),
            (
                "PASSWORD=\"topsecret\\",
                1,
                Some("PASSWORD"),
                Reason::UnterminatedDoubleQuote,
                "topsecret",
            ),
            (
                "PASSWORD=\"top\"secret",
                1,
                Some("PASSWORD"),
                Reason::TextAfterClosingQuote,
                "secret",
            ),
            (
                "PASSWORD='multi\nline' secret",
                2,
                Some("PASSWORD"),
                Reason::TextAfterClosingQuote,
                "secret",
            ),
        ];
        for &(text, line, key, reason, secret) in cases {
            let error = parse(text).unwrap_err();
            assert_eq!(
                error,
                ParseError {
                    line,
                    key: key.map(str::to_owned),
                    reason
                },
                "input: {text:?}"
            );
            let message = error.to_string();
            assert!(
                !message.contains(secret),
                "{text:?} leaked into {message:?}"
            );
        }
    }
}
