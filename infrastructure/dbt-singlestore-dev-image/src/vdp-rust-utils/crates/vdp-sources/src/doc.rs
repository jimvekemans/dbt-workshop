//! An order-preserving YAML document model and an emitter in the layout of the Python utilities
//! (`yaml.dump(..., Dumper=DbtSourceDumper, default_flow_style=False, sort_keys=False)`: block style, sequences
//! indented under their key).

use std::fmt::Write as _;

use crate::tree::{YNode, YValue};

/// A YAML value: a scalar, a sequence or a mapping that keeps its key order.
#[derive(Debug, Clone, PartialEq)]
pub enum Doc {
    /// A scalar; `plain` remembers whether it was written unquoted.
    Scalar {
        text: String,
        plain: bool,
    },
    Seq(Vec<Doc>),
    Map(Vec<(String, Doc)>),
}

impl Doc {
    /// A string scalar, quoted only when YAML would otherwise read it back as something else.
    pub fn str(text: impl Into<String>) -> Self {
        let text = text.into();
        let plain = !needs_quotes(&text);
        Self::Scalar { text, plain }
    }

    /// A mapping with `entries` in the given order.
    pub fn map(entries: Vec<(&str, Self)>) -> Self {
        Self::Map(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect(),
        )
    }

    /// The text of a scalar, `None` for a sequence or a mapping.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Scalar { text, .. } => Some(text),
            _ => None,
        }
    }

    /// The value of `key` in a mapping, `None` for another value or a missing key.
    pub fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Like [`Doc::get`], mutable.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Self> {
        match self {
            Self::Map(entries) => entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Sets a key, keeping its position when it exists.
    pub fn set(&mut self, key: &str, value: Self) {
        if let Self::Map(entries) = self {
            match entries.iter_mut().find(|(k, _)| k == key) {
                Some((_, v)) => *v = value,
                None => entries.push((key.to_owned(), value)),
            }
        }
    }

    /// The items of a sequence, `None` for another value.
    pub fn items_mut(&mut self) -> Option<&mut Vec<Self>> {
        match self {
            Self::Seq(items) => Some(items),
            _ => None,
        }
    }

    /// The `name` of a mapping.
    pub fn name(&self) -> Option<&str> {
        self.get("name").and_then(Self::as_str)
    }

    /// Converts a parsed tree. Aliases are not supported in files the toolkit regenerates.
    ///
    /// # Errors
    ///
    /// A message naming the line when the tree has an alias, or a mapping key that is not a scalar.
    pub fn from_node(node: &YNode) -> Result<Self, String> {
        Ok(match &node.value {
            YValue::Scalar { text, plain, .. } => Self::Scalar {
                text: text.clone(),
                plain: *plain,
            },
            YValue::Seq(items) => Self::Seq(
                items
                    .iter()
                    .map(Self::from_node)
                    .collect::<Result<_, _>>()?,
            ),
            YValue::Map(entries) => Self::Map(
                entries
                    .iter()
                    .map(|(k, v)| {
                        let key = k
                            .as_str()
                            .ok_or_else(|| format!("line {}: non-scalar key", k.start.line))?;
                        Ok((key.to_owned(), Self::from_node(v)?))
                    })
                    .collect::<Result<_, String>>()?,
            ),
            YValue::Alias(_) => {
                return Err(format!(
                    "line {}: anchors and aliases are not supported in generated source files",
                    node.start.line
                ));
            }
        })
    }

    /// Where `other` first differs in structure, keys or scalar texts (`sources[0].tables[2].description`; `.` for
    /// the root); `None` when they hold the same content. How a scalar is quoted does not matter.
    pub(crate) fn difference(&self, other: &Self) -> Option<String> {
        match (self, other) {
            (Self::Scalar { text: a, .. }, Self::Scalar { text: b, .. }) => {
                (a != b).then(|| ".".to_owned())
            }
            (Self::Seq(a), Self::Seq(b)) if a.len() == b.len() => {
                a.iter().zip(b).enumerate().find_map(|(index, (x, y))| {
                    x.difference(y)
                        .map(|below| join(&format!("[{index}]"), &below))
                })
            }
            (Self::Map(a), Self::Map(b)) if a.len() == b.len() => {
                a.iter().zip(b).find_map(|((ka, va), (kb, vb))| {
                    if ka == kb {
                        va.difference(vb)
                            .map(|below| join(&format!(".{ka}"), &below))
                    } else {
                        Some(format!(".{ka}"))
                    }
                })
            }
            _ => Some(".".to_owned()),
        }
    }

    /// [`Doc::emit`], read back: the text, or why it would not read back as this document (then it must not be
    /// written).
    ///
    /// # Errors
    ///
    /// A message when the text does not parse, or parses into a different structure or different scalar texts.
    pub fn emit_checked(&self) -> Result<String, String> {
        let text = self.emit();
        let node = crate::tree::parse(&text)
            .map_err(|e| format!("the rendered YAML does not parse ({e})"))?
            .ok_or("the rendered YAML is empty")?;
        let back = Self::from_node(&node)?;
        match self.difference(&back) {
            None => Ok(text),
            Some(at) => Err(format!(
                "the rendered YAML reads back differently at `{at}` than what was rendered"
            )),
        }
    }

    /// The document as YAML text.
    pub fn emit(&self) -> String {
        let mut out = String::new();
        match self {
            Self::Map(entries) => emit_map(entries, 0, &mut out),
            other => {
                out.push_str(&inline(other).unwrap_or_default());
                out.push('\n');
            }
        }
        out
    }
}

/// `.sources` + `[0]` + `.` is `.sources[0]`.
fn join(step: &str, below: &str) -> String {
    if below == "." {
        step.to_owned()
    } else {
        format!("{step}{below}")
    }
}

fn pad(n: usize) -> String {
    " ".repeat(n)
}

/// A scalar or empty collection on one line, `None` for anything else (a block scalar or a non-empty collection).
fn inline(value: &Doc) -> Option<String> {
    match value {
        Doc::Scalar { text, .. } if text.contains('\n') => {
            (!block_scalar_can_hold(text)).then(|| double_quote(text))
        }
        // A scalar that was plain in its file stays plain (it reads back the same); new ones were classified by
        // `Doc::str`.
        Doc::Scalar { text, plain } => Some(if *plain { text.clone() } else { quote(text) }),
        Doc::Seq(items) if items.is_empty() => Some("[]".into()),
        Doc::Map(entries) if entries.is_empty() => Some("{}".into()),
        _ => None,
    }
}

fn emit_value_after_key(value: &Doc, indent: usize, out: &mut String) {
    if let Some(text) = inline(value) {
        out.push(' ');
        out.push_str(&text);
        out.push('\n');
        return;
    }
    match value {
        Doc::Scalar { text, .. } => emit_literal(text, indent + 2, out),
        Doc::Seq(items) => {
            out.push('\n');
            for item in items {
                emit_item(item, indent + 2, out);
            }
        }
        Doc::Map(entries) => {
            out.push('\n');
            emit_map(entries, indent + 2, out);
        }
    }
}

fn emit_map(entries: &[(String, Doc)], indent: usize, out: &mut String) {
    for (key, value) in entries {
        out.push_str(&pad(indent));
        out.push_str(&key_text(key));
        out.push(':');
        emit_value_after_key(value, indent, out);
    }
}

fn emit_item(item: &Doc, indent: usize, out: &mut String) {
    out.push_str(&pad(indent));
    out.push('-');
    if let Some(text) = inline(item) {
        out.push(' ');
        out.push_str(&text);
        out.push('\n');
        return;
    }
    match item {
        Doc::Map(entries) => {
            // The first entry shares the dash line.
            let (first_key, first_value) = &entries[0];
            out.push(' ');
            out.push_str(&key_text(first_key));
            out.push(':');
            emit_value_after_key(first_value, indent + 2, out);
            emit_map(&entries[1..], indent + 2, out);
        }
        Doc::Seq(items) => {
            out.push('\n');
            for nested in items {
                emit_item(nested, indent + 2, out);
            }
        }
        Doc::Scalar { text, .. } => emit_literal(text, indent + 2, out),
    }
}

/// A literal block scalar whose content sits at `indent` (two columns right of its parent). Only called for text
/// [`block_scalar_can_hold`].
fn emit_literal(text: &str, indent: usize, out: &mut String) {
    let body = text.trim_end_matches('\n');
    let trailing_newlines = text.len() - body.len();
    out.push_str(" |");
    // Without an indentation indicator a reader takes the indentation from the first non-empty line, so a text
    // whose first line starts with a space (or that starts with an empty line) would lose those spaces or not parse.
    let first_content_line = body.split('\n').find(|line| !line.is_empty());
    if text.starts_with('\n') || first_content_line.is_some_and(|line| line.starts_with(' ')) {
        out.push('2');
    }
    out.push_str(match trailing_newlines {
        0 => "-",
        1 => "",
        _ => "+",
    });
    out.push('\n');
    for line in body.split('\n') {
        if !line.is_empty() {
            out.push_str(&pad(indent));
            out.push_str(line);
        }
        out.push('\n');
    }
    for _ in 1..trailing_newlines {
        out.push('\n');
    }
}

/// Whether a literal block scalar reads back as exactly `text`: something other than line breaks and spaces, and
/// only characters YAML can write without an escape (no carriage return, no other line break, no control character).
fn block_scalar_can_hold(text: &str) -> bool {
    text.chars().any(|c| c != '\n' && c != ' ')
        && text.chars().all(|c| c == '\n' || c == '\t' || printable(c))
}

/// YAML's printable characters without the ones that end a line (`\r`, NEL, LS, PS) and without the byte order
/// mark: what may stand unescaped in a single-quoted or block scalar of one line.
fn printable(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{A0}'..='\u{2027}' | '\u{202A}'..='\u{D7FF}' | '\u{E000}'..='\u{FEFE}' | '\u{FF00}'..='\u{FFFD}' | '\u{10000}'..)
}

/// A double-quoted scalar: the one style that can hold any text, with escapes.
fn double_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if printable(c) => out.push(c),
            c if u32::from(c) <= 0xFF => {
                let _ = write!(out, "\\x{:02X}", u32::from(c));
            }
            c if u32::from(c) <= 0xFFFF => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => {
                let _ = write!(out, "\\U{:08X}", u32::from(c));
            }
        }
    }
    out.push('"');
    out
}

fn key_text(key: &str) -> String {
    if needs_quotes(key) {
        quote(key)
    } else {
        key.to_owned()
    }
}

/// Single-quoted when that reads back as `text` (one line of printable characters), double-quoted otherwise.
pub(crate) fn quote(text: &str) -> String {
    if text.chars().all(printable) {
        format!("'{}'", text.replace('\'', "''"))
    } else {
        double_quote(text)
    }
}

/// Whether PyYAML (YAML 1.1 resolution) would quote this string: it would otherwise read back as something else
/// (a bool, null, a number) or not parse.
pub(crate) fn needs_quotes(text: &str) -> bool {
    if text.is_empty() || text.trim() != text || !text.chars().all(|c| c == '\t' || printable(c)) {
        return true;
    }
    let lower = text.to_ascii_lowercase();
    if [
        "y", "n", "yes", "no", "on", "off", "true", "false", "null", "~", ".inf", "-.inf", "+.inf",
        ".nan",
    ]
    .contains(&lower.as_str())
    {
        return true;
    }
    if looks_numeric(text) {
        return true;
    }
    let first = text.chars().next().unwrap_or(' ');
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        // `-x` and `:x` are plain in YAML, but PyYAML quotes them; so do we.
        return true;
    }
    text.contains(": ") || text.contains(" #") || text.ends_with(':')
}

fn looks_numeric(text: &str) -> bool {
    let body = text.strip_prefix(['-', '+']).unwrap_or(text);
    if body.is_empty() {
        return false;
    }
    let digits_only = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '_');
    if let Some(hex) = body.strip_prefix("0x") {
        return !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit() || c == '_');
    }
    if digits_only(body) {
        return true;
    }
    // Floats: 1.5, .5, 1e3, 1.5e-3; sexagesimal 1:30.
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (body, None),
    };
    let mantissa_ok = match mantissa.split_once('.') {
        Some((int, frac)) => {
            (int.is_empty() || digits_only(int))
                && (frac.is_empty() || digits_only(frac))
                && !(int.is_empty() && frac.is_empty())
        }
        None => digits_only(mantissa) && exponent.is_some(),
    };
    let exponent_ok = exponent.is_none_or(|e| digits_only(e.strip_prefix(['-', '+']).unwrap_or(e)));
    if mantissa_ok && exponent_ok {
        return true;
    }
    body.split(':').all(digits_only) && body.contains(':')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_the_python_source_dumper() {
        let doc = Doc::map(vec![
            (
                "version",
                Doc::Scalar {
                    text: "2".into(),
                    plain: true,
                },
            ),
            (
                "sources",
                Doc::Seq(vec![Doc::map(vec![
                    ("name", Doc::str("edw_inc")),
                    ("database", Doc::str("edw_inc")),
                    ("schema", Doc::str("edw_inc")),
                    (
                        "tables",
                        Doc::Seq(vec![Doc::map(vec![
                            ("name", Doc::str("t1")),
                            (
                                "columns",
                                Doc::Seq(vec![
                                    Doc::map(vec![("name", Doc::str("id"))]),
                                    Doc::map(vec![("name", Doc::str("yes"))]),
                                ]),
                            ),
                        ])]),
                    ),
                ])]),
            ),
        ]);
        assert_eq!(
            doc.emit(),
            "version: 2\nsources:\n  - name: edw_inc\n    database: edw_inc\n    schema: edw_inc\n    tables:\n      - name: t1\n        columns:\n          - name: id\n          - name: 'yes'\n"
        );
    }

    #[test]
    fn quoting() {
        for plain in ["abc", "a_b", "Table1", "x-y", "a.b", "1abc"] {
            assert!(!needs_quotes(plain), "{plain}");
        }
        for quoted in [
            "", "yes", "No", "null", "123", "1.5", "0x1F", "1e3", "-a", "a: b", " a", "12:30",
        ] {
            assert!(needs_quotes(quoted), "{quoted}");
        }
    }

    #[test]
    fn round_trips_through_the_tree() {
        let text = "version: 2\nsources:\n  - name: s\n    description: |-\n      line one\n      line two\n    tables:\n      - name: 'yes'\n        columns: []\n";
        let doc = Doc::from_node(&crate::tree::parse(text).unwrap().unwrap()).unwrap();
        assert_eq!(doc.emit(), text);
    }

    /// Awkward descriptions, each in every place a scalar can sit (a mapping value, the first key of a sequence item, a
    /// sequence item), must read back exactly.
    #[test]
    fn awkward_descriptions_round_trip_exactly() {
        let long = "word ".repeat(400);
        let awkward: Vec<String> = [
            "  indented\nrest",
            "  indented only",
            "\tled by a tab\nrest",
            "rest\n  indented later",
            "a\n\n",
            "a\n\n\n",
            "a\n",
            "\nleading empty line",
            "\n\n  two leading empty lines, then indented\n",
            "\n",
            "\n\n",
            "  ",
            "   \nspaces-only first line",
            "a\n   \nb",
            "trailing spaces   \nline   ",
            "tab\tinside\nand\tagain\t",
            "# not a comment\n# nor this",
            "key: value\n- not a list\n? not a key",
            "'single' and \"double\" quotes\n\\ backslash",
            "unicode: é ü 漢字 🦀\nline two ✓",
            "carriage\r\nreturn",
            "lone\rreturn",
            "control \u{1} char\nline",
            "bell \u{7}",
            "next line \u{85} and separator \u{2028} and bom \u{feff}",
            "--- \n...\n---",
            "|\n>\n|-",
            ": colon first\nx",
            "ends with colon:",
            "",
            "yes",
            "007",
        ]
        .into_iter()
        .map(str::to_owned)
        .chain([long.clone(), format!("{long}\n{long}\n")])
        .collect();
        for text in &awkward {
            for doc in [
                Doc::map(vec![("description", Doc::str(text.as_str()))]),
                Doc::map(vec![(
                    "tables",
                    Doc::Seq(vec![Doc::map(vec![
                        ("description", Doc::str(text.as_str())),
                        ("name", Doc::str("t")),
                    ])]),
                )]),
                Doc::map(vec![("tags", Doc::Seq(vec![Doc::str(text.as_str())]))]),
                Doc::map(vec![(text.as_str(), Doc::str("key"))]),
            ]
            .into_iter()
            // YAML allows an implicit key of at most 1024 characters; longer keys are refused below.
            .filter(|doc| !matches!(doc, Doc::Map(e) if e[0].0.chars().count() > 1024))
            {
                let rendered = doc
                    .emit_checked()
                    .unwrap_or_else(|e| panic!("{text:?}: {e}\n{}", doc.emit()));
                let back =
                    Doc::from_node(&crate::tree::parse(&rendered).unwrap().unwrap()).unwrap();
                assert_eq!(doc.difference(&back), None, "{text:?}: {rendered}");
            }
        }
        let long_key = Doc::map(vec![(long.as_str(), Doc::str("x"))]);
        assert!(long_key.emit_checked().is_err());
    }

    #[test]
    fn block_scalars_get_the_indicators_they_need() {
        let emit = |text: &str| Doc::map(vec![("d", Doc::str(text))]).emit();
        assert_eq!(emit("  indented\nrest"), "d: |2-\n    indented\n  rest\n");
        assert_eq!(emit("a\n\n"), "d: |+\n  a\n\n");
        assert_eq!(emit("a\n"), "d: |\n  a\n");
        assert_eq!(emit("a\nb"), "d: |-\n  a\n  b\n");
        assert_eq!(emit("\nb"), "d: |2-\n\n  b\n");
        // What a block scalar cannot hold is double-quoted.
        assert_eq!(emit("a\r\nb"), "d: \"a\\r\\nb\"\n");
        assert_eq!(emit("\n"), "d: \"\\n\"\n");
    }

    #[test]
    fn a_mismatch_names_where_it_is() {
        let doc = Doc::map(vec![(
            "sources",
            Doc::Seq(vec![Doc::map(vec![(
                "name",
                // Written plain, this reads back as `a` and a comment.
                Doc::Scalar {
                    text: "a #b".into(),
                    plain: true,
                },
            )])]),
        )]);
        let error = doc.emit_checked().unwrap_err();
        assert!(error.contains("`.sources[0].name`"), "{error}");
    }
}
