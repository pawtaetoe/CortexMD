// Someone being given access, to a space (docs/06 §2) or a page (§10): a server user, or
// anyone by email, which makes a guest account with an invite when the email has none (§3).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use vault_core::ErrorCode;

use crate::account_commands::{checked_name, invalid};
use crate::commands::{CommandError, CommandResult};
use crate::join_link;
use crate::peers::checked_email;

// The body naming who: `user` when chosen, else `email` (checked), with a `name` for a new
// guest when given.
pub fn person_body(
    user: Option<&str>,
    email: Option<&str>,
    name: Option<&str>,
) -> CommandResult<Map<String, Value>> {
    let mut body = Map::new();
    match (user.map(str::trim), email) {
        (Some(user), _) if !user.is_empty() => {
            body.insert("user".to_owned(), user.into());
        }
        (_, Some(email)) => {
            let email = checked_email(email).map_err(invalid)?;
            body.insert("email".to_owned(), email.into());
        }
        _ => {
            let message = "Choose someone, or enter their email.";
            return Err(CommandError::new(ErrorCode::PathInvalid, message));
        }
    }
    if let Some(name) = name.filter(|name| !name.trim().is_empty()) {
        let name = checked_name(name, "Enter the person’s name.")?;
        body.insert("name".to_owned(), name.into());
    }
    Ok(body)
}

// An invite as the server sends it.
#[derive(Deserialize)]
pub struct SentInvite {
    code: String,
    emailed: bool,
}

// An invite for the webview, with the `cortexmd://join` link to copy.
#[derive(Debug, Serialize)]
pub struct Invite {
    code: String,
    emailed: bool,
    link: String,
}

impl SentInvite {
    pub fn with_link(self, server: &str) -> Invite {
        Invite {
            link: join_link::build(server, &self.code),
            code: self.code,
            emailed: self.emailed,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_chosen_user_goes_before_an_email() {
        let body = person_body(Some(" bea "), Some("x@example.com"), None).unwrap();
        assert_eq!(Value::Object(body), json!({ "user": "bea" }));
    }

    #[test]
    fn an_email_goes_with_the_name_for_a_new_guest() {
        let body = person_body(Some(""), Some("Gus@Example.com"), Some(" Gus ")).unwrap();
        assert_eq!(body["name"], "Gus");
        assert!(body["email"].as_str().unwrap().contains('@'));
        assert!(!body.contains_key("user"));
    }

    #[test]
    fn nobody_or_a_bad_email_is_refused() {
        assert!(person_body(None, None, None).is_err());
        assert!(person_body(None, Some("not an email"), None).is_err());
    }

    #[test]
    fn an_invite_comes_with_its_join_link() {
        let sent: SentInvite =
            serde_json::from_value(json!({ "code": "ABCDE-FGHIJ", "emailed": false })).unwrap();
        let shape = serde_json::to_value(sent.with_link("https://notes.example.com")).unwrap();
        assert_eq!(shape["code"], "ABCDE-FGHIJ");
        assert_eq!(shape["emailed"], false);
        assert!(
            shape["link"]
                .as_str()
                .unwrap()
                .starts_with("cortexmd://join")
        );
    }
}
