// Forgot password (docs/06 §3) off the request path: the route only queues the address, and
// one task looks it up and mails a reset link if it has an account. So a known and an
// unknown address take the same path and the same time to answer.

use std::sync::Arc;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::domain::directory::Directory;
use crate::domain::mail::Mail;

// Sign-ins waiting for the mail task; past this, new ones are dropped and logged.
const QUEUE: usize = 64;

#[derive(Clone)]
pub struct SignInQueue {
    sender: mpsc::Sender<String>,
}

impl SignInQueue {
    // The queue and its task, which ends once every sender is dropped and the queue drains.
    pub fn start(directory: Arc<Directory>, mail: Arc<Mail>) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel(QUEUE);
        let task = tokio::spawn(run(receiver, directory, mail));
        (Self { sender }, task)
    }

    // Queues a sign-in for `email`, never waiting.
    pub fn request(&self, email: String) {
        if self.sender.try_send(email).is_err() {
            tracing::warn!("Sign-in queue is full; a sign-in email was dropped");
        }
    }
}

async fn run(mut receiver: mpsc::Receiver<String>, directory: Arc<Directory>, mail: Arc<Mail>) {
    while let Some(email) = receiver.recv().await {
        let directory = Arc::clone(&directory);
        let found = tokio::task::spawn_blocking(move || directory.sign_in_code(&email)).await;
        let login = match found {
            Ok(Ok(Some(login))) => login,
            Ok(Ok(None)) => continue,
            Ok(Err(error)) => {
                tracing::error!(%error, "Couldn't make a sign-in code");
                continue;
            }
            Err(error) => {
                tracing::error!(%error, "Sign-in lookup stopped");
                continue;
            }
        };
        match mail.sign_in(&login.user, &login.code).await {
            Ok(()) => tracing::info!(user = %login.user.name, "Sign-in email sent"),
            Err(error) => tracing::warn!(user = %login.user.name, %error, "Sign-in email failed"),
        }
    }
}
