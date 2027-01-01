// The Bin tools: bin a page, list the Bin, put a page back. None deletes for good or empties
// the Bin; that stays with the user, in the app.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use serde_json::{Value, json};
use vault_core::{BinEntry, VaultError};

use crate::builders::written;
use crate::host::Side;
use crate::params::{BinNoteParams, ListBinParams, RestoreNoteParams};
use crate::reply::{self, ToolError};
use crate::server::{Access, CortexMcp, MAX_TASK_LIMIT, rev_hash};

const SHARED_ROOT_STAYS: &str =
    "the shared page itself stays where its owner put it; only its sub-pages can be binned";
const OWNERS_BIN: &str = "a shared page's Bin is its owner's; ask them to put the page back";

#[tool_router(router = bin_router, vis = "pub(crate)")]
impl CortexMcp {
    #[tool(
        description = "Moves a note with all its sub-pages to the Bin, all or nothing, if rev_hash is still current. Only bin what the user asked you to. The Bin keeps them for 30 days, then deletes them for good; until then the user, or kb_restore_note, can put them back. Links to them stay as written. Refused with POLICY_DENIED when the note's or a sub-page's write_policy forbids it. Returns every path binned and the bin_id to restore them with. No tool deletes permanently."
    )]
    async fn kb_bin_note(&self, Parameters(params): Parameters<BinNoteParams>) -> CallToolResult {
        let result = self
            .on_parsed(
                &params.path,
                Access::Write,
                move |vault, actor, side, path, lens| {
                    let expected = rev_hash(&params.rev_hash)?;
                    if side.is_shared_root(path.as_str()) {
                        return Err(ToolError::Invalid(SHARED_ROOT_STAYS.to_owned()));
                    }
                    match lens {
                        Some(lens) => {
                            let owner = lens.editable(side, &path)?;
                            let rev = lens.current_rev(vault, &path, &owner, &expected)?;
                            vault
                                .bin_page(&owner, &rev, actor)
                                .map_err(|error| error.naming(path.as_str()))?;
                        }
                        None => vault.bin_page(&path, &expected, actor)?,
                    }
                    // The vault is this task's alone, so the newest batch is the one just made.
                    let entry = vault
                        .bin_entries()?
                        .into_iter()
                        .max_by_key(|entry| entry.batch)
                        .ok_or_else(|| VaultError::NotFound(path.as_str().to_owned()))?;
                    let pages = entry.pages.iter().filter(|page| page.path.is_note());
                    Ok(match lens {
                        // A guest hears only of pages they could see.
                        Some(lens) => json!({
                            "binned": pages
                                .filter_map(|page| lens.projection.guest_path(page.path.as_str()))
                                .map(|guest| side.name(&guest))
                                .collect::<Vec<String>>(),
                        }),
                        None => json!({
                            "binned": pages
                                .map(|page| side.name(page.path.as_str()))
                                .collect::<Vec<String>>(),
                            "bin_id": entry.batch,
                        }),
                    })
                },
            )
            .await;
        reply::json(result)
    }

    #[tool(
        description = "The pages in the Bin, most recently binned first: each has path (where it was), title, sub_pages (how many went with it), binned_at (UTC) and the bin_id kb_restore_note takes. A page leaves the Bin for good 30 days after binned_at."
    )]
    async fn kb_list_bin(&self, Parameters(params): Parameters<ListBinParams>) -> CallToolResult {
        let limit = params.limit.min(MAX_TASK_LIMIT);
        let result = self
            .on_every_side(move |vault, side, lens| {
                if lens.is_some() {
                    return Ok(Vec::new());
                }
                let entries = vault.bin_entries()?;
                Ok::<_, VaultError>(
                    entries
                        .iter()
                        .take(limit)
                        .filter_map(|entry| Some((entry.binned_at, entry_json(side, entry)?)))
                        .collect::<Vec<(i64, Value)>>(),
                )
            })
            .await
            .map(|per_side| {
                let mut entries = per_side.concat();
                entries.sort_by_key(|(binned_at, _)| std::cmp::Reverse(*binned_at));
                let pages = entries.into_iter().take(limit).map(|(_, page)| page);
                json!({ "pages": pages.collect::<Vec<Value>>() })
            });
        reply::json(result)
    }

    #[tool(
        description = "Puts a page and the sub-pages binned with it back from the Bin. path and bin_id are as kb_list_bin or kb_bin_note gave them. It goes back where it was, or beside it with -2, -3, … if that name was taken since. Returns where it is now and its rev_hash."
    )]
    async fn kb_restore_note(
        &self,
        Parameters(params): Parameters<RestoreNoteParams>,
    ) -> CallToolResult {
        let result = self
            .on_parsed(
                &params.path,
                Access::Write,
                move |vault, actor, side, path, lens| {
                    if lens.is_some() {
                        return Err(ToolError::Invalid(OWNERS_BIN.to_owned()));
                    }
                    // Each side numbers its own Bin, so an id must come with its page.
                    let held = vault.bin_entries()?.into_iter().any(|entry| {
                        entry.batch == params.bin_id
                            && entry.pages.first().is_some_and(|top| top.path == path)
                    });
                    if !held {
                        return Err(ToolError::Invalid(format!(
                            "the Bin holds no {} with bin_id {}; call kb_list_bin",
                            side.name(path.as_str()),
                            params.bin_id,
                        )));
                    }
                    let restored = vault.restore_binned(params.bin_id, actor)?;
                    let (_, rev) = vault.read(&restored)?;
                    Ok(written(side, &restored, &rev))
                },
            )
            .await;
        reply::json(result)
    }
}

// A Bin batch by its top page, which comes first. Saved views ride along but aren't pages.
fn entry_json(side: &Side, entry: &BinEntry) -> Option<Value> {
    let top = entry.pages.first()?;
    let notes = entry.pages.iter().filter(|page| page.path.is_note());
    let binned_at = jiff::Timestamp::from_second(entry.binned_at).ok();
    Some(json!({
        "bin_id": entry.batch,
        "path": side.name(top.path.as_str()),
        "title": top.title,
        "sub_pages": notes.count().saturating_sub(1),
        "binned_at": binned_at.map(|at| at.to_string()),
    }))
}
