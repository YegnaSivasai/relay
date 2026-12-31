use super::{TransferCancelled, TransferProgress};
use std::time::Duration;

#[tokio::test]
async fn cancellation_interrupts_blocked_io_and_stays_set() {
    let progress = TransferProgress::default();
    let worker = progress.clone();
    let (ready, started) = tokio::sync::oneshot::channel();
    let transfer = tokio::spawn(async move {
        worker
            .interruptible(async {
                ready.send(()).unwrap();
                std::future::pending::<anyhow::Result<()>>().await
            })
            .await
    });
    started.await.unwrap();
    progress.cancel();
    let error = tokio::time::timeout(Duration::from_secs(1), transfer)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(error.is::<TransferCancelled>());
    assert!(
        progress
            .interruptible(async { Ok(()) })
            .await
            .unwrap_err()
            .is::<TransferCancelled>()
    );
}
