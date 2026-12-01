//! Translation of Python `re` syntax used in `QUERY_MODIFICATIONS.json` to Rust `regex`.

use std::fmt::Write as _;

use regex::Regex;

use crate::SqlError;

/// Converts a Python `re.sub` replacement template to `regex` expansion syntax, validating that
/// every capture group reference exists in `pattern`.
pub(crate) fn replacement_checked(
    template: &str,
    pattern: &Regex,
    rule_id: &str,
) -> Result<String, SqlError> {
    let mut out = String::with_capacity(template.len() + 8);
    let mut chars = template.chars().peekable();
    let max_group = pattern.captures_len().saturating_sub(1);
    let invalid = |detail: String| SqlError::InvalidRuleGroup {
        rule: rule_id.to_owned(),
        detail,
    };

    while let Some(c) = chars.next() {
        match c {
            '$' => out.push_str("$$"),
            '\\' => match chars.next() {
                Some(d) if d.is_ascii_digit() => {
                    let mut group = String::from(d);
                    if let Some(&next) = chars.peek()
                        && next.is_ascii_digit()
                    {
                        group.push(next);
                        chars.next();
                    }
                    let num = group.parse::<usize>().unwrap_or(usize::MAX);
                    if num == 0 || num > max_group {
                        return Err(invalid(format!(
                            "replacement group \\{group} out of range (pattern defines {max_group} group(s))"
                        )));
                    }
                    let _ = write!(out, "${{{group}}}");
                }
                Some('g') if chars.peek() == Some(&'<') => {
                    chars.next();
                    let mut name = String::new();
                    let mut closed = false;
                    for ch in chars.by_ref() {
                        if ch == '>' {
                            closed = true;
                            break;
                        }
                        name.push(ch);
                    }
                    if !closed || name.is_empty() {
                        return Err(invalid("unterminated \\g<...> group reference".into()));
                    }
                    if name.bytes().all(|b| b.is_ascii_digit()) {
                        let num = name.parse::<usize>().unwrap_or(usize::MAX);
                        if num > max_group {
                            return Err(invalid(format!(
                                "replacement group \\g<{name}> out of range (pattern defines {max_group} group(s))"
                            )));
                        }
                    } else if !pattern.capture_names().flatten().any(|n| n == name) {
                        return Err(invalid(format!(
                            "named replacement group \\g<{name}> not found in pattern"
                        )));
                    }
                    let _ = write!(out, "${{{name}}}");
                }
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                other => {
                    // Unknown escapes and a trailing backslash stay literal.
                    out.push('\\');
                    out.extend(other);
                }
            },
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Converts a Python pattern to `regex` syntax. The rule files are applied with
/// `re.MULTILINE`, so `(?m)` is added. `\Z` becomes `\z`, escaped spaces become plain spaces,
/// and `\<`/`\>` (which match literals in Python `re`, whereas Rust `regex` treats them as
/// word boundaries) become literal `<`/`>`.
pub(crate) fn pattern(python: &str) -> String {
    let mut out = String::with_capacity(python.len() + 4);
    out.push_str("(?m)");
    let mut chars = python.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(' ') => out.push(' '),
            Some('<') => out.push('<'),
            Some('>') => out.push('>'),
            Some('Z') => out.push_str(r"\z"),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_groups_and_escapes() {
        let four = Regex::new("(a)(b)(c)(d)").unwrap();
        assert_eq!(
            replacement_checked(r"\1\2)\n", &four, "t#0").unwrap(),
            "${1}${2})\n"
        );
        assert_eq!(
            replacement_checked(r"\1 `edw_\3`.`\2_\4`", &four, "t#0").unwrap(),
            "${1} `edw_${3}`.`${2}_${4}`"
        );
        let named = Regex::new("(?P<name>a)").unwrap();
        assert_eq!(
            replacement_checked(r"\g<name>$", &named, "t#0").unwrap(),
            "${name}$$"
        );
        let twelve = Regex::new("(.)(.)(.)(.)(.)(.)(.)(.)(.)(.)(.)(.)").unwrap();
        assert_eq!(
            replacement_checked(r"\12", &twelve, "t#0").unwrap(),
            "${12}"
        );
        assert!(matches!(
            replacement_checked(r"\9", &four, "t#0"),
            Err(SqlError::InvalidRuleGroup { .. })
        ));
        assert!(matches!(
            replacement_checked(r"\g<missing>", &named, "t#0"),
            Err(SqlError::InvalidRuleGroup { .. })
        ));
    }

    #[test]
    fn pattern_compat() {
        assert_eq!(pattern(r"\ +,CONSTRAINT"), "(?m) +,CONSTRAINT");
        assert_eq!(pattern(r"a\Z"), r"(?m)a\z");
        assert_eq!(pattern(r"\<tag\>"), "(?m)<tag>");
        assert!(Regex::new(&pattern(r"\ +,CONSTRAINT[^\n]+\n")).is_ok());
    }
}
