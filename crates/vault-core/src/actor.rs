#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    Human,
    Agent,
    Sync,
}

impl ActorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
            Self::Sync => "sync",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "human" => Some(Self::Human),
            "agent" => Some(Self::Agent),
            "sync" => Some(Self::Sync),
            _ => None,
        }
    }
}

// Who makes a change: a user, acting directly, through an agent, or via sync.
// `restore` marks a change that writes back a past version, so history can tell it apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    pub user: String,
    pub kind: ActorKind,
    pub restore: bool,
}

impl Actor {
    pub fn new(user: impl Into<String>, kind: ActorKind) -> Self {
        Self {
            user: user.into(),
            kind,
            restore: false,
        }
    }

    // The same actor, writing back a past version.
    pub fn restoring(&self) -> Self {
        Self {
            restore: true,
            ..self.clone()
        }
    }
}
