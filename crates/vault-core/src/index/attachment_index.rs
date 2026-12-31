use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use crate::attachments::attachment::MAX_ATTACHMENT_BYTES;
use crate::attachments::text_extractor::TextExtractor;
use crate::error::Result;
use crate::index::extract::NoteFacts;
use crate::index::index_db::{FileStamp, IndexDb};
use crate::index::indexer::mtime_nanos;
use crate::notes::path::VaultPath;
use crate::notes::policy::WritePolicy;
use crate::store::hash::RevHash;

enum Job {
    Index(VaultPath),
    #[cfg(test)]
    Flush(Sender<()>),
}

// Indexes attachments on its own thread, outside the writer lock (docs/02 §2):
// - An unchanged file (mtime, size) only has its title refreshed from its embeds.
// - A file whose extraction fails is still stamped, so it is not retried until it changes.
// - Dropping stops the current extraction and skips the rest of the queue.
pub(crate) struct AttachmentIndexer {
    jobs: Option<Sender<Job>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl AttachmentIndexer {
    // Indexes the attachments under `root` into the index file `index`.
    pub fn start(root: &Path, index: &Path, extractor: TextExtractor) -> Result<Self> {
        let db = IndexDb::open(index)?;
        let (jobs, queue) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            root: root.to_path_buf(),
            db,
            extractor,
            stop: Arc::clone(&stop),
        };
        let worker = thread::Builder::new()
            .name("attachment-index".to_owned())
            .spawn(move || worker.run(&queue))?;
        Ok(Self {
            jobs: Some(jobs),
            stop,
            worker: Some(worker),
        })
    }

    pub fn enqueue(&self, path: VaultPath) {
        if let Some(jobs) = &self.jobs {
            // Sending fails only once the worker is gone; the next open catches up.
            let _ = jobs.send(Job::Index(path));
        }
    }

    // Blocks until every job queued so far has finished.
    #[cfg(test)]
    pub fn flush(&self) {
        let (done, wait) = mpsc::channel();
        if let Some(jobs) = &self.jobs
            && jobs.send(Job::Flush(done)).is_ok()
        {
            let _ = wait.recv();
        }
    }
}

impl Drop for AttachmentIndexer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        drop(self.jobs.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Worker {
    root: PathBuf,
    db: IndexDb,
    extractor: TextExtractor,
    stop: Arc<AtomicBool>,
}

impl Worker {
    fn run(mut self, queue: &Receiver<Job>) {
        for job in queue {
            if self.stopped() {
                return;
            }
            match job {
                Job::Index(path) => {
                    let _ = self.index(&path);
                }
                #[cfg(test)]
                Job::Flush(done) => {
                    let _ = done.send(());
                }
            }
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn index(&mut self, path: &VaultPath) -> Result<()> {
        let file = path.to_fs_path(&self.root);
        let meta = match fs::metadata(&file) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return self.db.remove(path.as_str());
            }
            Err(error) => return Err(error.into()),
        };
        let (mtime, size) = (mtime_nanos(&meta)?, meta.len() as i64);
        let name = path.segments().last().unwrap_or_default().to_owned();
        let title = self.db.embed_alias(path.as_str())?.unwrap_or(name);
        let known = self.db.stamp(path.as_str())?;
        if known.is_some_and(|stamp| stamp.mtime == mtime && stamp.size == size) {
            return self.db.retitle(path.as_str(), &title);
        }

        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return self.db.remove(path.as_str());
            }
            Err(error) => return Err(error.into()),
        };
        let body = if bytes.len() <= MAX_ATTACHMENT_BYTES {
            self.extractor.extract_unless(&bytes, &self.stop)
        } else {
            None
        };
        // An interrupted extraction must not be stamped as done.
        if self.stopped() {
            return Ok(());
        }
        let stamp = FileStamp {
            rev_hash: RevHash::of(&bytes),
            mtime,
            size: bytes.len() as i64,
        };
        let facts = NoteFacts {
            title,
            icon: None,
            note_type: Some("attachment".to_owned()),
            status: None,
            author: None,
            tags: Vec::new(),
            // Attachments are read-only to agents (docs/02 §3).
            write_policy: WritePolicy::HumanLocked,
            open_reviews: 0,
            agent_threads: 0,
            body: body.unwrap_or_default(),
            links: Vec::new(),
            gh_refs: Vec::new(),
            space_links: Vec::new(),
            embeds: Vec::new(),
            observations: Vec::new(),
            event: None,
            tasks: Vec::new(),
            properties: "{}".to_owned(),
            page_id: None,
        };
        self.db.upsert(path, &facts, &stamp)
    }
}
