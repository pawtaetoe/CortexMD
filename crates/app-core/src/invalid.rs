// The refusal of input a command can't read, in the words the window shows.

use vault_core::ErrorCode;

use crate::commands::CommandError;

pub(crate) fn invalid(words: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::PathInvalid, words)
}
