//! Editor-scoped cancellation with admission shared across editor generations.
use std::sync::Arc;
use tokio::sync::{watch, Semaphore};

pub struct ImageWork {
    current: ImagePermit,
}

#[derive(Clone, Debug)]
pub struct ImagePermit {
    cancelled: watch::Sender<bool>,
    admission: Arc<Semaphore>,
}

impl Default for ImageWork {
    fn default() -> Self {
        Self {
            current: ImagePermit::new(Arc::new(Semaphore::new(1))),
        }
    }
}

impl ImageWork {
    pub fn permit(&self) -> ImagePermit {
        self.current.clone()
    }

    pub fn reset(&mut self) {
        self.current.cancelled.send_replace(true);
        self.current = ImagePermit::new(self.current.admission.clone());
    }
}

impl Drop for ImageWork {
    fn drop(&mut self) {
        self.current.cancelled.send_replace(true);
    }
}

impl ImagePermit {
    fn new(admission: Arc<Semaphore>) -> Self {
        let (cancelled, _) = watch::channel(false);
        Self {
            cancelled,
            admission,
        }
    }

    pub fn is_cancelled(&self) -> bool {
        *self.cancelled.borrow()
    }

    pub fn previews<T, E>(
        &self,
        paths: Vec<String>,
        mut decode: impl FnMut(&str) -> Result<T, E>,
    ) -> (Vec<(String, T)>, bool) {
        let mut images = Vec::new();
        let mut failed = false;
        for relative in paths.into_iter().take(crate::note_image::MAX_PREVIEWS) {
            if self.is_cancelled() {
                break;
            }
            match decode(&relative) {
                Ok(image) => images.push((relative, image)),
                Err(_) => failed = true,
            }
        }
        (images, failed)
    }

    /// Keep admission inside the blocking task: dropping an await cannot stop a decoder.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Self) -> T + Send + 'static,
    ) -> Option<T> {
        let mut cancelled = self.cancelled.subscribe();
        if *cancelled.borrow_and_update() {
            return None;
        }
        let admission = tokio::select! {
            biased;
            _ = cancelled.changed() => return None,
            result = self.admission.clone().acquire_owned() => result.ok()?,
        };
        let permit = self.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _admission = admission;
            if permit.is_cancelled() {
                return None;
            }
            let result = work(&permit);
            (!permit.is_cancelled()).then_some(result)
        })
        .await
        .ok()
        .flatten();
        if self.is_cancelled() {
            None
        } else {
            result
        }
    }
}
