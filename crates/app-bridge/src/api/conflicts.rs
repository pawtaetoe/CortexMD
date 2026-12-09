// Settling a conflict copy (docs/03 §2, Overlap): comparing it with the note it was kept
// from, then keeping one side. Either keep moves the copy to the Bin; both are
// compare-and-swap against the note and copy as compared (`STALE_REV` if either changed).

use std::sync::Arc;

use app_core::App;
use app_core::commands::NoteParts;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::page::{PageDoc, page_doc};
use crate::api::spaces::DiffLine;
use crate::core_calls::{NoteBody, on_runtime, typed};

// The note at `path` as it is, refused with `STALE_REV` unless still at `rev`; app-core's
// keep then checks these parts against the file again inside its write lock.
async fn parts_at(app: &App, path: String, rev: &str) -> Result<NoteParts, BridgeError> {
    let parts = app.read_note(path).await?;
    let read: NoteBody = typed(&parts)?;
    if read.rev != rev {
        return Err(BridgeError {
            code: "STALE_REV".to_owned(),
            message: "The page or its copy changed since they were compared.".to_owned(),
        });
    }
    Ok(parts)
}

impl CortexApp {
    // The changes keeping `copy` over the note at `path` would make: `removed` lines are the
    // note's (theirs), `added` lines the copy's (yours). Empty when they match.
    pub async fn compare_notes(
        &self,
        path: String,
        copy: String,
    ) -> Result<Vec<Vec<DiffLine>>, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            #[derive(serde::Deserialize)]
            struct Line {
                kind: String,
                text: String,
            }
            let hunks: Vec<Vec<Line>> = typed(app.compare_notes(path, copy).await?)?;
            Ok(hunks
                .into_iter()
                .map(|hunk| {
                    hunk.into_iter()
                        .map(|line| DiffLine {
                            kind: line.kind,
                            text: line.text,
                        })
                        .collect()
                })
                .collect())
        })
        .await
    }

    // Keep mine: writes the copy, still at `copy_rev`, over the note, still at `rev`, and moves
    // the copy to the Bin, in one commit; the note as written.
    pub async fn keep_copy(
        &self,
        path: String,
        rev: String,
        copy: String,
        copy_rev: String,
    ) -> Result<PageDoc, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let base = parts_at(&app, path.clone(), &rev).await?;
            let copy_base = parts_at(&app, copy.clone(), &copy_rev).await?;
            let kept = app.keep_copy(path.clone(), base, copy, copy_base).await?;
            let note: NoteBody = typed(kept)?;
            Ok(page_doc(path, note))
        })
        .await
    }

    // Keep theirs: moves the copy, still at `copy_rev`, to the Bin, keeping the note, still at
    // `rev`.
    pub async fn keep_theirs(
        &self,
        path: String,
        rev: String,
        copy: String,
        copy_rev: String,
    ) -> Result<(), BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let base = parts_at(&app, path.clone(), &rev).await?;
            let copy_base = parts_at(&app, copy.clone(), &copy_rev).await?;
            Ok(app.keep_theirs(path, base, copy, copy_base).await?)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use crate::api::app::tests::started;
    use crate::runtime::runtime;

    fn write(dir: &std::path::Path, path: &str, text: &str) {
        let file = dir.join("CortexMD").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    #[test]
    fn a_conflict_copy_names_its_note_in_the_tree_and_compares_with_it() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "plan.md", "---\ntitle: Plan\n---\nOurs\n");
        write(
            dir.path(),
            "plan.conflict-d.md",
            "---\ntitle: Plan\n---\nMine\n",
        );
        write(
            dir.path(),
            "gone.conflict-d.md",
            "---\ntitle: Gone\n---\nText\n",
        );
        let app = started(dir.path());
        let (trees, hunks) = runtime().block_on(async {
            let trees = app.page_trees().await.unwrap();
            let hunks = app
                .compare_notes("plan.md".to_owned(), "plan.conflict-d.md".to_owned())
                .await
                .unwrap();
            (trees, hunks)
        });
        let marks: Vec<_> = trees[0]
            .rows
            .iter()
            .map(|row| {
                let original = row.conflict.as_ref().map(|copy| copy.original.clone());
                (row.path.clone().unwrap(), original)
            })
            .collect();
        assert!(marks.contains(&("gone.conflict-d.md".to_owned(), Some(None))));
        assert!(marks.contains(&(
            "plan.conflict-d.md".to_owned(),
            Some(Some("plan.md".to_owned()))
        )));
        assert!(marks.contains(&("plan.md".to_owned(), None)));
        let lines: Vec<_> = hunks[0]
            .iter()
            .map(|line| (line.kind.as_str(), line.text.as_str()))
            .collect();
        assert!(lines.contains(&("removed", "Ours")), "{lines:?}");
        assert!(lines.contains(&("added", "Mine")), "{lines:?}");
    }

    #[test]
    fn keeping_mine_writes_the_copy_over_the_note_and_bins_the_copy() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "plan.md", "Ours\n");
        write(dir.path(), "plan.conflict-d.md", "Mine\n");
        let app = started(dir.path());
        let (kept, binned) = runtime().block_on(async {
            let note = app.read_page("plan.md".to_owned()).await.unwrap();
            let copy = app
                .read_page("plan.conflict-d.md".to_owned())
                .await
                .unwrap();
            let kept = app
                .keep_copy(
                    "plan.md".to_owned(),
                    note.note.rev,
                    "plan.conflict-d.md".to_owned(),
                    copy.note.rev,
                )
                .await
                .unwrap();
            (kept, app.bin("local".to_owned()).await.unwrap())
        });
        assert_eq!(kept.note.body, "Mine\n");
        assert_eq!(binned[0].path, "plan.conflict-d.md");
        assert!(!dir.path().join("CortexMD/plan.conflict-d.md").exists());
    }

    #[test]
    fn keeping_theirs_bins_the_copy_unless_the_note_changed_since() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "plan.md", "Ours\n");
        write(dir.path(), "plan.conflict-d.md", "Mine\n");
        let app = started(dir.path());
        let stale = runtime().block_on(async {
            let note = app.read_page("plan.md".to_owned()).await.unwrap();
            let copy = app
                .read_page("plan.conflict-d.md".to_owned())
                .await
                .unwrap();
            write(dir.path(), "plan.md", "Newer\n");
            let stale = app
                .keep_theirs(
                    "plan.md".to_owned(),
                    note.note.rev,
                    "plan.conflict-d.md".to_owned(),
                    copy.note.rev.clone(),
                )
                .await
                .unwrap_err();
            let note = app.read_page("plan.md".to_owned()).await.unwrap();
            app.keep_theirs(
                "plan.md".to_owned(),
                note.note.rev,
                "plan.conflict-d.md".to_owned(),
                copy.note.rev,
            )
            .await
            .unwrap();
            stale
        });
        assert_eq!(stale.code, "STALE_REV");
        assert!(!dir.path().join("CortexMD/plan.conflict-d.md").exists());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("CortexMD/plan.md")).unwrap(),
            "Newer\n"
        );
    }
}
