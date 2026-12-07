use std::fmt;
use std::hash::{Hash, Hasher};

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

// The scheme of `[[gh:owner/repo#n]]` references (docs/04 §4).
pub const GH_SCHEME: &str = "gh:";
// An issue made offline is `owner/repo#local-<uuid>` until it is pushed (docs/04 §3).
const LOCAL_PREFIX: &str = "local-";
const MAX_OWNER_CHARS: usize = 39;
const MAX_NAME_CHARS: usize = 100;

// A GitHub repository `owner/name` as typed; equal and hashed ignoring ASCII case, as
// GitHub matches names.
#[derive(Clone, Debug)]
pub struct RepoName {
    full: String,
    slash: usize,
}

impl RepoName {
    pub fn parse(text: &str) -> Option<Self> {
        let (owner, name) = text.split_once('/')?;
        let owner_ok = (1..=MAX_OWNER_CHARS).contains(&owner.len())
            && owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let name_ok = (1..=MAX_NAME_CHARS).contains(&name.len())
            && !matches!(name, "." | "..")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        (owner_ok && name_ok).then(|| Self {
            full: text.to_owned(),
            slash: owner.len(),
        })
    }

    pub fn owner(&self) -> &str {
        &self.full[..self.slash]
    }

    pub fn name(&self) -> &str {
        &self.full[self.slash + 1..]
    }

    pub fn as_str(&self) -> &str {
        &self.full
    }
}

impl PartialEq for RepoName {
    fn eq(&self, other: &Self) -> bool {
        self.full.eq_ignore_ascii_case(&other.full)
    }
}

impl Eq for RepoName {}

impl Hash for RepoName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.full.to_ascii_lowercase().hash(state);
    }
}

impl fmt::Display for RepoName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.full)
    }
}

// An issue's number on GitHub, or the temporary id of one not yet pushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IssueNumber {
    Real(u64),
    Local(Uuid),
}

impl IssueNumber {
    // `123` or `local-<uuid>`, the uuid hyphenated in lowercase as printed.
    pub fn parse(text: &str) -> Option<Self> {
        if let Some(id) = text.strip_prefix(LOCAL_PREFIX) {
            let uuid = Uuid::try_parse(id).ok()?;
            return (uuid.hyphenated().to_string() == id).then_some(Self::Local(uuid));
        }
        let canonical = text.bytes().all(|b| b.is_ascii_digit()) && !text.starts_with('0');
        let number = text.parse().ok().filter(|_| canonical)?;
        Some(Self::Real(number))
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local(_))
    }
}

impl fmt::Display for IssueNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Real(number) => write!(f, "{number}"),
            Self::Local(uuid) => write!(f, "{LOCAL_PREFIX}{}", uuid.hyphenated()),
        }
    }
}

// `owner/repo#n` or `owner/repo#local-<uuid>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IssueRef {
    pub repo: RepoName,
    pub number: IssueNumber,
}

impl IssueRef {
    pub fn parse(text: &str) -> Option<Self> {
        let (repo, number) = text.split_once('#')?;
        Some(Self {
            repo: RepoName::parse(repo)?,
            number: IssueNumber::parse(number)?,
        })
    }
}

impl fmt::Display for IssueRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.repo, self.number)
    }
}

impl Serialize for IssueRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for IssueRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom(format!("{text} isn't an issue ref")))
    }
}

impl Serialize for RepoName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.full)
    }
}

impl<'de> Deserialize<'de> for RepoName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom(format!("{text} isn't owner/repo")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints_real_and_local_refs() {
        let real = IssueRef::parse("pawtaetoe/Cortex.MD#42").unwrap();
        assert_eq!(
            (real.repo.owner(), real.repo.name()),
            ("pawtaetoe", "Cortex.MD")
        );
        assert_eq!(real.number, IssueNumber::Real(42));
        assert_eq!(real.to_string(), "pawtaetoe/Cortex.MD#42");

        let text = "o/r#local-0f8fad5b-d9cb-469f-a165-70867728950e";
        let local = IssueRef::parse(text).unwrap();
        assert!(local.number.is_local());
        assert_eq!(local.to_string(), text);
    }

    #[test]
    fn refuses_malformed_refs() {
        for bad in [
            "o/r",
            "o/r#",
            "o/r#0",
            "o/r#012",
            "o/r#+1",
            "o/r#-1",
            "o/r#1x",
            "/r#1",
            "o/#1",
            "o/..#1",
            "o/r/x#1",
            "o_x/r#1",
            "o/r#local-0F8FAD5B-D9CB-469F-A165-70867728950E",
            "o/r#local-nope",
        ] {
            assert_eq!(IssueRef::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn repo_names_match_ignoring_case() {
        let a = IssueRef::parse("Owner/Repo#1").unwrap();
        let b = IssueRef::parse("owner/repo#1").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.to_string(), "Owner/Repo#1");
    }

    #[test]
    fn serializes_as_its_text() {
        let issue = IssueRef::parse("o/r#7").unwrap();
        let json = serde_json::to_string(&issue).unwrap();
        assert_eq!(json, "\"o/r#7\"");
        assert_eq!(serde_json::from_str::<IssueRef>(&json).unwrap(), issue);
        assert!(serde_json::from_str::<IssueRef>("\"o/r\"").is_err());
    }
}
