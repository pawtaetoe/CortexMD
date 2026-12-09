use std::env;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::attachments::attachment_text::MAX_TEXT_CHARS;
#[cfg(test)]
use crate::attachments::attachment_text::attachment_text;

// Helper binary name; desktop packages ship it beside the app (app/tool/package-linux.sh, CI).
const HELPER: &str = "cortex-extract";
const TIMEOUT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(20);
// A char is at most 4 UTF-8 bytes.
const MAX_OUTPUT_BYTES: u64 = MAX_TEXT_CHARS as u64 * 4;

// Where attachment text comes from (docs/02 §2):
// - Parsers run in a helper process, so crashes, hangs and memory blow-ups stay there.
// - Without the helper, attachments are indexed by title only.
#[derive(Clone, Debug)]
pub enum TextExtractor {
    Disabled,
    Process(PathBuf),
    #[cfg(test)]
    InProcess,
}

impl TextExtractor {
    pub fn beside_current_exe() -> Self {
        let helper = env::current_exe().ok().and_then(|exe| {
            Some(
                exe.parent()?
                    .join(format!("{HELPER}{}", env::consts::EXE_SUFFIX)),
            )
        });
        match helper {
            Some(helper) if helper.is_file() => Self::Process(helper),
            _ => Self::Disabled,
        }
    }

    // Searchable text, or `None` when the file has none or extraction failed.
    pub fn extract(&self, bytes: &[u8]) -> Option<String> {
        self.extract_unless(bytes, &AtomicBool::new(false))
    }

    // Gives up as soon as `stop` is set.
    pub(crate) fn extract_unless(&self, bytes: &[u8], stop: &AtomicBool) -> Option<String> {
        match self {
            Self::Disabled => None,
            Self::Process(helper) => run_helper(helper, bytes, stop),
            #[cfg(test)]
            Self::InProcess => attachment_text(bytes),
        }
    }
}

fn run_helper(helper: &Path, bytes: &[u8], stop: &AtomicBool) -> Option<String> {
    let mut child = Command::new(helper)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let (status, output) = thread::scope(|scope| {
        // Feeding and draining on their own threads keeps either pipe from filling up.
        scope.spawn(move || {
            let _ = stdin.write_all(bytes);
        });
        let reader = scope.spawn(move || {
            let mut output = Vec::new();
            stdout
                .take(MAX_OUTPUT_BYTES + 1)
                .read_to_end(&mut output)
                .map(|_| output)
        });
        let status = wait(&mut child, stop);
        if status.is_none() {
            // Killing closes the pipes, which ends both threads.
            let _ = child.kill();
            let _ = child.wait();
        }
        (status, reader.join())
    });
    let output = output.ok()?.ok()?;
    let complete = status?.success() && output.len() as u64 <= MAX_OUTPUT_BYTES;
    complete.then(|| String::from_utf8(output).ok()).flatten()
}

// The exit status, or `None` on timeout or stop.
fn wait(child: &mut Child, stop: &AtomicBool) -> Option<ExitStatus> {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => thread::sleep(POLL),
            Err(_) => return None,
        }
    }
    None
}
