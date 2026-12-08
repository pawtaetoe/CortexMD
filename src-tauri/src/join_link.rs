// `cortexmd://join` links from other apps (docs/06 §3): the OS hands them to the window,
// and app-core keeps the last one for the webview to take.

use app_core::join_link::*;
use app_core::{App, CommandResult};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_deep_link::DeepLinkExt;

pub fn listen(app: &AppHandle) {
    // Installed packages register the scheme; an AppImage or a dev build does it here.
    #[cfg(target_os = "linux")]
    if cfg!(debug_assertions) || app.env().appimage.is_some() {
        register(app);
    }
    #[cfg(windows)]
    if cfg!(debug_assertions) {
        register(app);
    }
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        if let Some(url) = event.urls().last() {
            arrived(&handle, url.as_str());
        }
    });
    match app.deep_link().get_current() {
        Ok(Some(urls)) => {
            if let Some(url) = urls.last() {
                arrived(app, url.as_str());
            }
        }
        Ok(None) => {}
        Err(error) => eprintln!("Couldn't read the link CortexMD was opened with: {error}"),
    }
}

#[cfg(any(target_os = "linux", windows))]
fn register(app: &AppHandle) {
    if let Err(error) = app.deep_link().register_all() {
        eprintln!("cortexmd:// links won't open CortexMD: {error}");
    }
}

fn arrived(app: &AppHandle, text: &str) {
    show_window(app);
    app.state::<App>().join_link_arrived(text);
}

// Brings the main window to the front, as a link or a second launch asks for it.
pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
pub fn take_join_link(state: State<'_, App>) -> CommandResult<Option<JoinLink>> {
    state.take_join_link()
}

#[tauri::command]
pub fn read_join_link(link: String) -> CommandResult<JoinLink> {
    app_core::join_link::read_join_link(link)
}
