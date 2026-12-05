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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    pub user: String,
    pub kind: ActorKind,
}

impl Actor {
    pub fn new(user: impl Into<String>, kind: ActorKind) -> Self {
        Self {
            user: user.into(),
            kind,
        }
    }
}
