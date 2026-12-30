use crate::utils::Storage;
use dashmap::DashMap;
use std::{path::Path, sync::Arc};
use tokio::sync::{RwLock, mpsc};
pub struct BgDeleteService {
    storage: Storage,
    lock: Arc<DashMap<String, Arc<RwLock<()>>>>,
}

impl BgDeleteService {
    pub fn new(storage: Storage, lock: Arc<DashMap<String, Arc<RwLock<()>>>>) -> Self {
        BgDeleteService { storage, lock }
    }

    async fn delete_blob_job(&self, id: String) -> Result<(), std::io::Error> {
        let guard = self
            .lock
            .entry(id.clone())
            .or_insert_with(|| Arc::new(RwLock::new(())))
            .clone();
        let _write_guard = guard.write().await;

        let dest = Path::new(&self.storage.finish_dir).join(id.clone());
        tokio::fs::remove_dir_all(dest).await?;
        drop(_write_guard);
        self.lock.remove(&id);
        Ok(())
    }

    pub async fn bg_delete_blob_job(&self, mut rc: mpsc::UnboundedReceiver<String>) {
        while let Some(id) = rc.recv().await {
            if let Err(e) = self.delete_blob_job(id).await {
                eprintln!("Error deleting blob: {:?}", e);
            }
        }
    }
}
