use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::atomic_fs::{publish, remove_durable};

// One redo step of a multi-file op; paths are relative to the vault root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    Publish { temp: String, target: String },
    Remove { target: String },
}

impl Step {
    // Idempotent: a missing temp file means its rename already happened.
    pub fn apply(&self, root: &Path) -> io::Result<()> {
        match self {
            Self::Publish { temp, target } => {
                let temp = root.join(temp);
                if temp.exists() {
                    publish(&temp, &root.join(target))?;
                }
                Ok(())
            }
            Self::Remove { target } => remove_durable(&root.join(target)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::atomic_fs::stage;

    #[test]
    fn steps_can_be_applied_twice() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let temp = stage(&root.join("staging"), b"new").unwrap();
        fs::write(root.join("old.md"), b"old").unwrap();
        let steps = [
            Step::Publish {
                temp: temp
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                target: "dir/new.md".to_owned(),
            },
            Step::Remove {
                target: "old.md".to_owned(),
            },
        ];
        for _ in 0..2 {
            for step in &steps {
                step.apply(root).unwrap();
            }
        }
        assert_eq!(fs::read(root.join("dir/new.md")).unwrap(), b"new");
        assert!(!root.join("old.md").exists());
    }

    #[test]
    fn serializes_as_tagged_json() {
        let step = Step::Remove {
            target: "a.md".to_owned(),
        };
        let json = serde_json::to_string(&step).unwrap();
        assert_eq!(json, r#"{"kind":"remove","target":"a.md"}"#);
        assert_eq!(serde_json::from_str::<Step>(&json).unwrap(), step);
    }
}
