use std::{sync::Arc, time::Duration};

use crate::{JobHandler, JobStore};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct JobScheduler {
    store: JobStore,
    handler: Arc<dyn JobHandler>,
    cancel: CancellationToken,
}

impl JobScheduler {
    pub fn spawn(store: JobStore, handler: Arc<dyn JobHandler>) -> Arc<Self> {
        let cancel = CancellationToken::new();
        let scheduler = Arc::new(Self {
            store,
            handler,
            cancel: cancel.clone(),
        });
        let worker = Arc::clone(&scheduler);
        tokio::spawn(async move { worker.run().await });
        scheduler
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    async fn run(&self) {
        loop {
            if self.cancel.is_cancelled() {
                return;
            }
            match self.store.claim_due() {
                Ok(Some(job)) => {
                    let result = self.handler.handle(&job).await;
                    let error = result.err().map(|error| error.to_string());
                    if let Err(error) = self.store.finish(&job.id, error) {
                        tracing::error!(job = %job.id, %error, "failed to update job state");
                    }
                }
                Ok(None) => {
                    tokio::select! {
                        _ = self.cancel.cancelled() => return,
                        _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "job scheduler claim failed");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    }
}
