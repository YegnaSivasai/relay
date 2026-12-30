use super::*;
use std::sync::mpsc;

struct Probe {
    output: mpsc::Sender<u8>,
    gate: Option<mpsc::Receiver<()>>,
}

impl Write for Probe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.output.send(bytes[0]).map_err(io::Error::other)?;
        if let Some(gate) = self.gate.take() {
            gate.recv_timeout(Duration::from_secs(10))
                .map_err(io::Error::other)?;
        }
        Ok(1)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn blocked_pipe_preserves_order_and_other_sessions_progress() -> io::Result<()> {
    let (release, gate) = mpsc::channel();
    let (output, received) = mpsc::channel();
    let (slow, queue) = async_channel::bounded(64);
    start(
        queue,
        Box::new(Probe {
            output: output.clone(),
            gate: Some(gate),
        }),
        Arc::default(),
    )?;
    slow.try_send("ab".into()).unwrap();
    slow.try_send("cd".into()).unwrap();
    let next = || received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(next(), b'a');
    let (fast, queue) = async_channel::bounded(64);
    start(
        queue,
        Box::new(Probe { output, gate: None }),
        Arc::default(),
    )?;
    fast.try_send("xy".into()).unwrap();
    assert_eq!([next(), next()], *b"xy");
    release.send(()).unwrap();
    assert_eq!([next(), next(), next()], *b"bcd");
    Ok(())
}
