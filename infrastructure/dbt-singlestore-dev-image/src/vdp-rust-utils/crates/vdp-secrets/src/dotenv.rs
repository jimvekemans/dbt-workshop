mod parser;

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use secrecy::SecretString;

use crate::{SecretError, SecretProvider};

/// Values from a `.env` file, parsed without modifying the process environment.
///
/// The file is the project's `.devcontainer/.env`, as in the Python utilities.
#[derive(Clone)]
pub struct DotenvProvider {
    path: PathBuf,
    values: HashMap<String, SecretString>,
}

impl DotenvProvider {
    /// An empty provider backed by no file.
    pub fn empty() -> Self {
        Self {
            path: PathBuf::new(),
            values: HashMap::new(),
        }
    }

    /// Loads the file; a missing file yields an empty provider.
    ///
    /// The syntax: blank lines and `#` comment lines are skipped; `[export ]KEY=VALUE` with a key matching
    /// `[A-Za-z_][A-Za-z0-9_.-]*`; a value is `'literal'`, `"with \n \r \t \\ \" \$ escapes"` (both may span lines,
    /// only whitespace or a `#` comment may follow), or unquoted text up to the end of the line or a ` #` comment,
    /// trimmed. A UTF-8 byte order mark and `\r\n` line ends are accepted; a later line for a key replaces an earlier
    /// one. There is no variable expansion of any kind: `$` is an ordinary character, and a value that contains `${`
    /// is kept literally, with a warning naming the file and the key.
    ///
    /// # Errors
    ///
    /// [`SecretError::File`] when the file exists but cannot be read (permissions, a directory, a dangling symbolic
    /// link), is not UTF-8, or holds a malformed line. The error names the line and the key, never the line's text.
    pub fn load(path: &Path) -> Result<Self, SecretError> {
        let file_error = |detail: String| SecretError::File {
            path: path.to_owned(),
            detail,
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound && !is_dangling_link(path) => {
                return Ok(Self {
                    path: path.to_owned(),
                    values: HashMap::new(),
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(file_error(
                    "is a symbolic link to a file that does not exist".into(),
                ));
            }
            Err(error) => return Err(file_error(error.to_string())),
        };
        let text = String::from_utf8(bytes).map_err(|error| {
            let valid = &error.as_bytes()[..error.utf8_error().valid_up_to()];
            // The lines before the first bad byte, plus its own.
            let line = valid.split(|&b| b == b'\n').count();
            file_error(format!("line {line}: not valid UTF-8"))
        })?;
        let entries = parser::parse(&text).map_err(|error| file_error(error.to_string()))?;
        let mut values = HashMap::new();
        for (key, value) in entries {
            if value.contains("${") {
                tracing::warn!(
                    path = %path.display(),
                    %key,
                    "the dotenv value contains `${{`; it is kept literally, variables are not expanded"
                );
            }
            // A later line for the same key replaces an earlier one.
            values.insert(key, SecretString::from(value));
        }
        Ok(Self {
            path: path.to_owned(),
            values,
        })
    }

    /// Whether the provider holds no value: the file was missing or held no entry.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

fn is_dangling_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

impl fmt::Debug for DotenvProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DotenvProvider")
            .field("path", &self.path)
            .field("keys", &self.values.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl SecretProvider for DotenvProvider {
    fn name(&self) -> String {
        if self.path.as_os_str().is_empty() {
            "dotenv (none)".to_owned()
        } else {
            self.path.display().to_string()
        }
    }

    fn get(&self, key: &str) -> Option<SecretString> {
        self.values.get(key).cloned()
    }

    fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.values.keys().cloned().collect();
        keys.sort();
        keys
    }
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret as _;

    use super::*;
    use crate::test_support::capture_warnings;

    #[test]
    fn empty_provider_has_no_keys() {
        let provider = DotenvProvider::empty();
        assert!(provider.is_empty());
        assert_eq!(provider.keys(), Vec::<String>::new());
        assert!(provider.get("ANY").is_none());
        assert_eq!(provider.name(), "dotenv (none)");
    }

    fn write_env(dir: &tempfile::TempDir, content: &[u8]) -> PathBuf {
        let path = dir.path().join(".env");
        std::fs::write(&path, content).unwrap();
        path
    }

    fn value(provider: &DotenvProvider, key: &str) -> String {
        provider
            .get(key)
            .unwrap_or_else(|| panic!("no {key}"))
            .expose_secret()
            .to_owned()
    }

    #[test]
    fn load_keeps_dollar_signs_and_applies_the_syntax() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_env(
            &dir,
            "\u{feff}# comment\r\nexport SINGLESTORE_PASSWORD=Abc$xyz9!\r\n\
             SPACED=my pass\r\nAPOSTROPHE=it's\nHOME_REF=$HOME\nMULTI=\"a\nb\"\nA=1\nA=2\n"
                .as_bytes(),
        );
        let provider = DotenvProvider::load(&path).unwrap();
        assert_eq!(value(&provider, "SINGLESTORE_PASSWORD"), "Abc$xyz9!");
        assert_eq!(value(&provider, "SPACED"), "my pass");
        assert_eq!(value(&provider, "APOSTROPHE"), "it's");
        assert_eq!(value(&provider, "HOME_REF"), "$HOME");
        assert_eq!(value(&provider, "MULTI"), "a\nb");
        assert_eq!(
            value(&provider, "A"),
            "2",
            "a later duplicate replaces an earlier one"
        );
        assert_eq!(
            provider.keys(),
            [
                "A",
                "APOSTROPHE",
                "HOME_REF",
                "MULTI",
                "SINGLESTORE_PASSWORD",
                "SPACED"
            ]
        );
    }

    #[test]
    fn braced_reference_is_kept_with_one_warning_naming_the_key_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_env(&dir, b"PASSWORD=top${secret}value\nPLAIN=x\n");
        let (provider, warnings) = capture_warnings(|| DotenvProvider::load(&path).unwrap());
        assert_eq!(value(&provider, "PASSWORD"), "top${secret}value");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("PASSWORD"), "{warnings:?}");
        assert!(
            warnings[0].contains(&path.display().to_string()),
            "{warnings:?}"
        );
        assert!(
            !warnings[0].contains("secret}"),
            "value leaked: {warnings:?}"
        );
    }

    #[test]
    fn malformed_line_names_path_line_and_key_but_not_the_value() {
        let dir = tempfile::tempdir().unwrap();
        let cases: &[(&[u8], &str, &str)] = &[
            (b"A=1\nPASSWORD='it's\n", "line 2 (key PASSWORD)", "it's"),
            (
                b"A=1\nPASSWORD=\"topsecret\n",
                "line 2 (key PASSWORD)",
                "topsecret",
            ),
            (b"A=1\nhunter2secret\n", "line 2:", "hunter2secret"),
            (b"A=1\nPW=ok\xff secret\n", "line 2:", "secret"),
        ];
        for &(content, expected, secret) in cases {
            let path = write_env(&dir, content);
            let message = DotenvProvider::load(&path).unwrap_err().to_string();
            assert!(message.contains(&path.display().to_string()), "{message}");
            assert!(message.contains(expected), "{message}");
            assert!(!message.contains(secret), "value leaked: {message}");
        }
    }

    #[test]
    fn missing_file_is_an_empty_provider() {
        let dir = tempfile::tempdir().unwrap();
        let provider = DotenvProvider::load(&dir.path().join("absent.env")).unwrap();
        assert!(provider.is_empty());
    }

    #[test]
    fn unreadable_path_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let error = DotenvProvider::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains(&dir.path().display().to_string()), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn dangling_symbolic_link_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(".env");
        std::os::unix::fs::symlink(dir.path().join("gone.env"), &link).unwrap();
        let error = DotenvProvider::load(&link).unwrap_err().to_string();
        assert!(error.contains(&link.display().to_string()), "{error}");
        assert!(error.contains("does not exist"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn file_below_an_unreadable_directory_is_an_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        let path = locked.join(".env");
        std::fs::write(&path, "A=1\n").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable_anyway = std::fs::read(&path).is_ok(); // root ignores permissions
        let result = DotenvProvider::load(&path);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        if readable_anyway {
            return;
        }
        let error = result.unwrap_err().to_string();
        assert!(error.contains(&path.display().to_string()), "{error}");
    }
}
