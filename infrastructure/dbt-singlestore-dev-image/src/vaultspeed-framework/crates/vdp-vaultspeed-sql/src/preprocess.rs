//! Text transformations applied before rewrite rules.

use std::borrow::Cow;
use std::fmt::Debug;

use regex::Regex;

use crate::fingerprint::hint_comment;
use crate::lexer::{Token, tokenize};

/// A deterministic text transformation applied to each statement before rewrite rules.
pub trait SqlPreprocessor: Send + Sync + Debug {
    /// A short identifier for logs.
    fn id(&self) -> &str;
    /// The transformed statement; borrows `sql` when nothing changed.
    fn apply<'a>(&self, sql: &'a str) -> Cow<'a, str>;
}

/// Removes comments, unless the statement matches `keep_when` or (with `keep_hints`) the comment
/// is a hint comment recognized by [`crate::fingerprint`].
///
/// `VaultSpeed` puts `SHARD KEY`/`SORT KEY` clauses in comments, and the DDL rewrite rules move
/// them into the table definition; using the same hint definition ensures the preprocessor never
/// strips a hint that `fingerprint` counts.
#[derive(Debug, Clone)]
pub struct StripComments {
    keep_when: Option<Regex>,
    keep_hints: bool,
}

impl StripComments {
    /// Strips the comments of every statement.
    pub const fn always() -> Self {
        Self {
            keep_when: None,
            keep_hints: false,
        }
    }

    /// Strips comments unless the statement matches `keep_when`.
    pub const fn unless(keep_when: Regex) -> Self {
        Self {
            keep_when: Some(keep_when),
            keep_hints: false,
        }
    }

    /// The `VaultSpeed` default: strip ordinary comments while keeping any hint comment
    /// (`SHARD KEY`, `SORT KEY`, `KEY`, ...).
    pub const fn unless_shard_key_hint() -> Self {
        Self {
            keep_when: None,
            keep_hints: true,
        }
    }

    fn keep_token(&self, token: &Token<'_>) -> bool {
        !token.is_comment() || (self.keep_hints && hint_comment(token).is_some())
    }
}

impl SqlPreprocessor for StripComments {
    fn id(&self) -> &'static str {
        "strip-comments"
    }

    fn apply<'a>(&self, sql: &'a str) -> Cow<'a, str> {
        if self.keep_when.as_ref().is_some_and(|re| re.is_match(sql)) {
            return Cow::Borrowed(sql);
        }
        let tokens = tokenize(sql);
        if tokens.iter().all(|t| self.keep_token(t)) {
            return Cow::Borrowed(sql);
        }
        let stripped: String = tokens
            .iter()
            .filter(|t| self.keep_token(t))
            .map(|t| t.text)
            .collect();
        Cow::Owned(stripped.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_comments_but_not_comment_like_strings() {
        let pre = StripComments::always();
        assert_eq!(
            pre.apply("/* h */\n-- START\nALTER TABLE t COMMENT '-- not a comment' -- x"),
            "ALTER TABLE t COMMENT '-- not a comment'"
        );
    }

    #[test]
    fn keeps_shard_key_and_other_hint_comments_while_stripping_headers() {
        let pre = StripComments::unless_shard_key_hint();
        let sql = "CREATE TABLE t (\n a INT\n)\n-- , SHARD KEY (`a`)\n";
        assert_eq!(pre.apply(sql), sql);

        let with_header = "/* header */\nCREATE TABLE t (a INT)\n-- , SORT KEY (`a`)";
        assert_eq!(
            pre.apply(with_header),
            "CREATE TABLE t (a INT)\n-- , SORT KEY (`a`)"
        );
    }
}
