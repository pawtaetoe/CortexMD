// The Tauri shell over app-core: the window, its plugins, and one command per `App` method.

mod account_commands;
#[cfg(desktop)]
mod agent_commands;
mod capture;
mod commands;
mod github_admin_commands;
mod github_commands;
mod join_link;
mod link_commands;
// Desktop only: Import from Notion (docs/03 §6).
#[cfg(desktop)]
mod notion_import;
mod peer_commands;
mod server_commands;
mod share_commands;
#[cfg(mobile)]
mod share_inbox;
mod space_commands;
mod templates;
mod vault_commands;

use std::path::Path;
#[cfg(desktop)]
use std::path::PathBuf;
use std::sync::Arc;

use app_core::{ATTACHMENTS_FOLDER, App, AppPaths, EventSink, Platform, Stores, VAULT_FOLDER};
use tauri::{AppHandle, Emitter, Manager};

// The event the webview hears when the mobile app comes back to the foreground.
#[cfg(mobile)]
const APP_RESUMED: &str = "app-resumed";

// The webview hears app-core's events, and loads embeds through the asset protocol
// (docs/03 §4).
struct Window(AppHandle);

impl EventSink for Window {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        let _ = self.0.emit(event, payload);
    }

    // An earlier vault's folder stays allowed, as the scope can't shrink; the webview only
    // names the open vaults' files.
    fn allow_attachments(&self, root: &Path) {
        let attachments = root.join(ATTACHMENTS_FOLDER);
        if let Err(error) = self
            .0
            .asset_protocol_scope()
            .allow_directory(&attachments, true)
        {
            eprintln!("Embeds in this vault won't load: {error}");
        }
    }
}

// Where the app keeps things: the default vault is `<home>/CortexMD` on desktop; on mobile
// `<app data>/CortexMD`, private to the app, so no storage permission is needed (docs/03 §5).
fn app_paths(app: &AppHandle) -> tauri::Result<AppPaths> {
    let paths = app.path();
    let data_dir = paths.app_data_dir()?;
    #[cfg(desktop)]
    let parent = paths.home_dir()?;
    #[cfg(mobile)]
    let parent = data_dir.clone();
    Ok(AppPaths {
        cache_dir: paths.app_cache_dir()?,
        home: paths.home_dir().ok(),
        default_vault: parent.join(VAULT_FOLDER),
        data_dir,
    })
}

// The credential store on desktop.
#[cfg(desktop)]
fn stores(_data_dir: &Path) -> Stores {
    use app_core::public_links::KeyringAddresses;
    use app_core::secret_store::Keyring;

    Stores {
        device_token: Arc::new(Keyring::DEVICE),
        github_token: Arc::new(Keyring::GITHUB),
        github_admin_token: Arc::new(Keyring::GITHUB_ADMIN),
        link_addresses: Arc::new(KeyringAddresses),
        agent_token: Arc::new(Keyring::AGENT),
    }
}

// On mobile, files in the app's private data folder until the Android Keystore holds them.
#[cfg(mobile)]
fn stores(data_dir: &Path) -> Stores {
    use app_core::public_links::FileAddresses;
    use app_core::secret_store::SecretFile;

    Stores {
        device_token: Arc::new(SecretFile::device(data_dir.to_path_buf())),
        github_token: Arc::new(SecretFile::github(data_dir.to_path_buf())),
        github_admin_token: Arc::new(SecretFile::github_admin(data_dir.to_path_buf())),
        link_addresses: Arc::new(FileAddresses {
            data_dir: data_dir.to_path_buf(),
        }),
    }
}

#[cfg(desktop)]
const PLATFORM: Platform = Platform::Desktop;
#[cfg(mobile)]
const PLATFORM: Platform = Platform::Mobile;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // First, as it must be: a second launch hands its arguments, a join link among them, to
    // this one and quits.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        join_link::show_window(app);
    }));
    let builder = builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init());
    // The Admin tier's unlock prompt (docs/04 §5, Unlock Gate).
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_biometric::init());
    builder
        .setup(|app| {
            let paths = app_paths(app.handle())?;
            let stores = stores(&paths.data_dir);
            let window: Arc<dyn EventSink> = Arc::new(Window(app.handle().clone()));
            let runtime = tauri::async_runtime::handle().inner().clone();
            app.manage(App::start(paths, PLATFORM, stores, window, runtime)?);
            join_link::listen(app.handle());
            Ok(())
        })
        // Coming back to the window catches up with the server and GitHub.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Focused(true) = event {
                window.state::<App>().foreground();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_notes,
            commands::read_note,
            commands::save_note,
            commands::set_properties,
            commands::edit_properties,
            commands::search_notes,
            commands::linked_from,
            commands::calendar,
            commands::set_task_done,
            commands::create_note,
            commands::create_sub_page,
            commands::sub_page_path,
            commands::move_blocks,
            commands::move_page,
            commands::bin_page,
            commands::list_bin,
            commands::restore_binned,
            commands::forget_binned,
            commands::duplicate_page,
            commands::page_info,
            #[cfg(desktop)]
            commands::reveal_page,
            commands::note_history,
            commands::compare_version,
            commands::restore_version,
            commands::compare_notes,
            commands::keep_copy,
            commands::keep_theirs,
            commands::accept_review,
            commands::dismiss_review,
            commands::reply_review,
            commands::start_comment,
            commands::delete_comment,
            commands::attachment_info,
            commands::import_attachment,
            commands::set_cover,
            commands::open_attachment,
            capture::capture,
            commands::folder_view,
            templates::new_from_template,
            templates::open_today,
            #[cfg(desktop)]
            notion_import::import_notion,
            #[cfg(mobile)]
            share_inbox::capture_shared,
            vault_commands::vault_info,
            #[cfg(desktop)]
            vault_commands::choose_vault_folder,
            #[cfg(desktop)]
            vault_commands::open_chosen_vault,
            vault_commands::reopen_vault,
            #[cfg(desktop)]
            vault_commands::show_unavailable_folder,
            vault_commands::list_vaults,
            vault_commands::open_known_vault,
            vault_commands::forget_vault,
            #[cfg(desktop)]
            agent_commands::agent_access_info,
            #[cfg(desktop)]
            agent_commands::set_agent_access,
            #[cfg(desktop)]
            agent_commands::set_agent_port,
            #[cfg(desktop)]
            agent_commands::new_agent_token,
            #[cfg(desktop)]
            agent_commands::agent_mcp_config,
            server_commands::server_info,
            server_commands::set_server,
            server_commands::pair_server,
            server_commands::server_status,
            server_commands::sync_now,
            server_commands::join_server,
            server_commands::server_sign_in,
            join_link::take_join_link,
            join_link::read_join_link,
            account_commands::server_me,
            account_commands::server_devices,
            account_commands::server_revoke_device,
            account_commands::server_device_code,
            account_commands::server_agent_tokens,
            account_commands::server_create_agent_token,
            account_commands::server_revoke_agent_token,
            account_commands::server_people,
            account_commands::server_invite_person,
            account_commands::server_reinvite_person,
            account_commands::server_promote_person,
            account_commands::server_remove_person,
            space_commands::list_spaces,
            space_commands::create_space,
            space_commands::rename_space,
            space_commands::set_space_agents,
            space_commands::delete_space,
            space_commands::transfer_space,
            space_commands::space_members,
            space_commands::add_space_member,
            space_commands::set_space_role,
            space_commands::remove_space_member,
            space_commands::make_space,
            space_commands::space_to_personal,
            space_commands::space_changes,
            space_commands::space_change_versions,
            space_commands::set_editing,
            space_commands::space_presence,
            share_commands::shared_roots,
            share_commands::shared_presence,
            share_commands::shared_pages,
            share_commands::page_shares,
            share_commands::share_page,
            share_commands::unshare_page,
            share_commands::share_impact,
            share_commands::end_shares,
            link_commands::page_links,
            link_commands::create_link,
            link_commands::copy_link,
            link_commands::update_link,
            link_commands::new_link_code,
            link_commands::revoke_link,
            peer_commands::peers_list,
            peer_commands::peer_add,
            peer_commands::peer_edit,
            peer_commands::peer_remove,
            github_commands::github_info,
            github_commands::github_set_token,
            github_commands::github_remove_token,
            github_commands::github_set_repos,
            github_commands::github_available_repos,
            github_commands::github_status,
            github_commands::github_refresh,
            github_commands::github_projects,
            github_commands::github_issues,
            github_commands::github_board,
            github_commands::github_issue,
            github_commands::github_briefs,
            github_commands::github_create_issue,
            github_commands::github_edit_issue,
            github_commands::github_comment,
            github_commands::github_set_status,
            github_commands::github_resolve,
            github_commands::github_issue_note,
            github_admin_commands::github_admin_info,
            github_admin_commands::github_set_admin_token,
            github_admin_commands::github_remove_admin_token,
            github_admin_commands::github_admin_unlock,
            github_admin_commands::github_admin_repos,
            github_admin_commands::github_admin_environments,
            github_admin_commands::github_admin_secrets,
            github_admin_commands::github_admin_set_secret,
            github_admin_commands::github_admin_delete_secret,
            github_admin_commands::github_admin_variables,
            github_admin_commands::github_admin_set_variable,
            github_admin_commands::github_admin_delete_variable,
            github_admin_commands::github_admin_collaborators,
            github_admin_commands::github_admin_invitations,
            github_admin_commands::github_admin_invite,
            github_admin_commands::github_admin_set_role,
            github_admin_commands::github_admin_remove_collaborator,
            github_admin_commands::github_admin_cancel_invitation,
            github_admin_commands::github_admin_rulesets,
            github_admin_commands::github_admin_ruleset,
            github_admin_commands::github_admin_set_enforcement,
            github_admin_commands::github_admin_protect_default,
            github_admin_commands::github_admin_runs,
            github_admin_commands::github_admin_rerun_failed,
            github_admin_commands::github_admin_cancel_run,
            github_admin_commands::github_admin_workflows,
            github_admin_commands::github_admin_dispatch,
            github_admin_commands::github_admin_hooks,
            github_admin_commands::github_admin_add_hook,
            github_admin_commands::github_admin_delete_hook,
            github_admin_commands::github_admin_ping_hook,
            github_admin_commands::github_admin_deliveries,
            github_admin_commands::github_admin_redeliver,
            github_admin_commands::github_admin_deploy_keys,
            github_admin_commands::github_admin_add_deploy_key,
            github_admin_commands::github_admin_delete_deploy_key,
            github_admin_commands::github_admin_repo_settings,
            github_admin_commands::github_admin_update_repo,
            github_admin_commands::github_admin_set_topics,
            github_admin_commands::github_admin_archive,
        ])
        .build(tauri::generate_context!())
        .expect("CortexMD failed to start")
        .run(on_run_event);
}

// Tauri has no background tasks on mobile, so coming back to the foreground syncs, and the
// webview captures anything shared meanwhile (docs/03 §5).
#[cfg(mobile)]
fn on_run_event(app: &AppHandle, event: tauri::RunEvent) {
    if let tauri::RunEvent::Resumed = event {
        app.state::<App>().foreground();
        let _ = app.emit(APP_RESUMED, ());
    }
}

#[cfg(desktop)]
fn on_run_event(_app: &AppHandle, _event: tauri::RunEvent) {}

// Asks for a file or folder from the main window's dialog; None if the user cancels.
#[cfg(desktop)]
async fn pick(
    app: &AppHandle,
    dialog: impl FnOnce(
        tauri_plugin_dialog::FileDialogBuilder<tauri::Wry>,
    ) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry>,
    folder: bool,
) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;

    let (picked, choice) = tokio::sync::oneshot::channel();
    let mut builder = dialog(app.dialog().file());
    if let Some(window) = app.get_webview_window("main") {
        builder = builder.set_parent(&window);
    }
    let send = move |path| {
        let _ = picked.send(path);
    };
    if folder {
        builder.pick_folder(send);
    } else {
        builder.pick_file(send);
    }
    choice.await.ok().flatten()?.into_path().ok()
}
