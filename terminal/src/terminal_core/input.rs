use std::{
    io::{self, Write},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::runtime::Runtime;

pub(super) fn start(
    receiver: async_channel::Receiver<String>,
    mut writer: Box<dyn Write + Send>,
    closing: Arc<AtomicBool>,
) -> io::Result<()> {
    // Isolate blocking pipe writes from SSH and parser work. Only active
    // sessions need blocking workers, which retire after a short idle period.
    static POOL: OnceLock<io::Result<Runtime>> = OnceLock::new();
    let pool = POOL
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_keep_alive(Duration::from_secs(2))
                .thread_name("relay-conpty-input")
                .build()
        })
        .as_ref()
        .map_err(|error| io::Error::new(error.kind(), error.to_string()))?;
    pool.spawn(async move {
        // Await ownership of the writer before dequeuing the next message.
        // A blocked pipe occupies one blocking worker, never the scheduler.
        while let Ok(text) = receiver.recv().await {
            let closing = closing.clone();
            let result = tokio::task::spawn_blocking(move || {
                if closing.load(Ordering::Relaxed) || writer.write_all(text.as_bytes()).is_err() {
                    return None;
                }
                Some(writer)
            })
            .await;
            let Ok(Some(returned)) = result else {
                break;
            };
            writer = returned;
        }
    });
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/conpty_input.rs"]
mod tests;
