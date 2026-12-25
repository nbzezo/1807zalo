use tokio::sync::watch;

#[derive(Clone, Debug)]
pub struct FeedPermit {
    pub account: String,
    pub epoch: u64,
    cancelled: watch::Sender<bool>,
}

impl FeedPermit {
    pub fn new(account: String, epoch: u64) -> Self {
        let (cancelled, _) = watch::channel(false);
        Self {
            account,
            epoch,
            cancelled,
        }
    }

    pub fn cancel(&self) {
        self.cancelled.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.cancelled.borrow()
    }

    pub fn matches(&self, current: &Self) -> bool {
        !self.is_cancelled() && self.cancelled.same_channel(&current.cancelled)
    }

    pub fn valid_for(&self, account: &str, epoch: u64) -> bool {
        !self.is_cancelled() && self.account == account && self.epoch == epoch
    }

    pub async fn run<T>(&self, work: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            _ = self.cancelled() => None,
            result = work => Some(result),
        }
    }

    pub async fn cancelled(&self) {
        let mut rx = self.cancelled.subscribe();
        if !*rx.borrow_and_update() {
            let _ = rx.changed().await;
        }
    }
}

pub fn request_permit(
    enabled: bool,
    account: &str,
    epoch: u64,
    current: &mut Option<FeedPermit>,
) -> Option<FeedPermit> {
    if !enabled {
        if let Some(old) = current.take() {
            old.cancel();
        }
        return None;
    }
    if current
        .as_ref()
        .is_some_and(|old| !old.valid_for(account, epoch))
    {
        if let Some(old) = current.take() {
            old.cancel();
        }
    }
    Some(
        current
            .get_or_insert_with(|| FeedPermit::new(account.to_owned(), epoch))
            .clone(),
    )
}
