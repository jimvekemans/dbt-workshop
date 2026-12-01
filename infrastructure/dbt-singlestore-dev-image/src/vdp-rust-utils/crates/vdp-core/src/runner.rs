/// Where the process runs: in GitLab CI or anywhere else. It decides the first candidate for the assets directory
/// ([`crate::CoreSettings::resolve_assets_dir`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Runner {
    /// A workstation, a devcontainer or any other non-CI process.
    #[default]
    Local,
    /// A GitLab CI job ([`Runner::CI_VARIABLE`] is set).
    Ci,
}

impl Runner {
    /// The variable whose presence means "in CI" (GitLab sets it in every job).
    pub const CI_VARIABLE: &'static str = "CI_PROJECT_DIR";

    /// [`Runner::Ci`] when [`Runner::CI_VARIABLE`] is set in the process environment, else [`Runner::Local`].
    pub fn detect() -> Self {
        Self::from_ci_variable(std::env::var_os(Self::CI_VARIABLE).as_deref())
    }

    /// [`Runner::Ci`] when the value of [`Runner::CI_VARIABLE`] is present (even empty), else [`Runner::Local`].
    pub const fn from_ci_variable(value: Option<&std::ffi::OsStr>) -> Self {
        match value {
            Some(_) => Self::Ci,
            None => Self::Local,
        }
    }

    /// Whether this is [`Runner::Ci`].
    pub const fn is_ci(self) -> bool {
        matches!(self, Self::Ci)
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn the_ci_variable_decides() {
        assert_eq!(Runner::from_ci_variable(None), Runner::Local);
        assert_eq!(Runner::from_ci_variable(Some(OsStr::new(""))), Runner::Ci);
        assert_eq!(
            Runner::from_ci_variable(Some(OsStr::new("/builds/x"))),
            Runner::Ci
        );
        assert!(Runner::Ci.is_ci() && !Runner::Local.is_ci());
        assert_eq!(Runner::default(), Runner::Local);
    }
}
