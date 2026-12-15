// Desktop updates over app-core's updater: check, download in the background, then install
// on restart. The window never hands it a path or address; it acts on what it checked itself.

use std::sync::{Arc, OnceLock};

use app_core::updater::{UpdateError, Updater};

use crate::api::app::{BridgeError, CortexApp};
use crate::core_calls::on_runtime;

// A newer version: `installs_here` when this copy can install it itself, otherwise its
// release page is where to download it.
pub struct UpdateOffer {
    pub version: String,
    pub release_page: String,
    pub installs_here: bool,
}

// One per process, as the process is what gets updated.
fn updater() -> Arc<Updater> {
    static UPDATER: OnceLock<Arc<Updater>> = OnceLock::new();
    Arc::clone(UPDATER.get_or_init(Default::default))
}

fn failed(error: UpdateError) -> BridgeError {
    BridgeError {
        code: "UPDATE".to_owned(),
        message: error.to_string(),
    }
}

impl CortexApp {
    // The newest release when it is newer than this version, else None.
    pub async fn check_for_update(&self) -> Result<Option<UpdateOffer>, BridgeError> {
        on_runtime(async {
            let offer = updater().check().await.map_err(failed)?;
            Ok(offer.map(|offer| UpdateOffer {
                version: offer.version,
                release_page: offer.release_page,
                installs_here: offer.installs_here,
            }))
        })
        .await
    }

    // Downloads and verifies the version the last check found.
    pub async fn download_update(&self) -> Result<(), BridgeError> {
        on_runtime(async { updater().download().await.map_err(failed) }).await
    }

    // Puts the downloaded version in place and restarts into it, after the window saved
    // everything; returns only when that failed.
    pub fn install_update(&self) -> Result<(), BridgeError> {
        match updater().install() {
            Ok(never) => match never {},
            Err(error) => Err(failed(error)),
        }
    }
}
