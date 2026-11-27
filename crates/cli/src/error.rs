//! The one error of the command line: a sentence for the person. Every
//! failure ends as one of these, printed once, with a failing exit code.

use std::fmt;

/// What went wrong, in words for the person at the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CliError(String);

/// Shorthand for the commands' results.
pub(crate) type CliResult<T> = Result<T, CliError>;

impl CliError {
    /// An error with these words.
    pub(crate) fn new(message: impl Into<String>) -> CliError {
        CliError(message.into())
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CliError {}

/// Any error with a `Display`, with what was being done in front of it.
pub(crate) fn context<E: fmt::Display>(what: &str) -> impl FnOnce(E) -> CliError + '_ {
    move |e| CliError(format!("{what}: {e}"))
}
