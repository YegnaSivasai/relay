//! Tests of Relay's allocation-only patch to the vendored VT parser.
use super::{Handler, Processor, StdSyncHandler, Timeout, SYNC_BUFFER_SIZE, SYNC_RETAIN_BYTES};

#[derive(Default)]
struct Recorder(String);

impl Handler for Recorder {
    fn input(&mut self, c: char) {
        self.0.push(c);
    }
}

#[test]
fn sync_buffer_is_lazy_and_reuses_small_updates() {
    let mut parser = Processor::<StdSyncHandler>::new();
    let mut handler = Recorder::default();
    assert_eq!(parser.state.sync_state.buffer.capacity(), 0);
    parser.advance(&mut handler, b"plain");
    assert_eq!(handler.0, "plain");
    assert_eq!(parser.state.sync_state.buffer.capacity(), 0);

    for _ in 0..2 {
        let previous = handler.0.len();
        parser.advance(&mut handler, b"\x1b[?20");
        parser.advance(&mut handler, b"26h");
        assert!(parser.sync_timeout().pending_timeout());
        assert_eq!(parser.sync_bytes_count(), 0);
        parser.advance(&mut handler, b"buffered");
        assert_eq!(handler.0.len(), previous);
        assert_eq!(parser.sync_bytes_count(), 8);
        parser.advance(&mut handler, b"\x1b[?20");
        assert_eq!(handler.0.len(), previous);
        parser.advance(&mut handler, b"26l");
        assert_eq!(&handler.0[previous..], "buffered");
        assert!(!parser.sync_timeout().pending_timeout());
        assert_eq!(parser.sync_bytes_count(), 0);
        assert!((1..=SYNC_RETAIN_BYTES).contains(&parser.state.sync_state.buffer.capacity()));
    }
}

#[test]
fn sync_buffer_releases_large_allocation_after_chained_update() {
    let mut parser = Processor::<StdSyncHandler>::new();
    let mut handler = Recorder::default();
    let bytes = vec![b'x'; SYNC_RETAIN_BYTES + 8192];
    parser.advance(&mut handler, b"\x1b[?2026h");
    for chunk in bytes.chunks(8192) {
        parser.advance(&mut handler, chunk);
    }
    assert!(handler.0.is_empty());
    assert_eq!(parser.sync_bytes_count(), bytes.len());
    assert!(parser.state.sync_state.buffer.capacity() > SYNC_RETAIN_BYTES);

    // The first update is completed, but the following update is still
    // pending. Its buffered bytes must survive the first completion.
    parser.advance(&mut handler, b"\x1b[?2026l\x1b[?2026hnext");
    assert_eq!(handler.0.len(), bytes.len());
    assert!(parser.sync_timeout().pending_timeout());
    parser.advance(&mut handler, b"\x1b[?2026l");
    assert_eq!(&handler.0[bytes.len()..], "next");
    assert_eq!(parser.sync_bytes_count(), 0);
    assert_eq!(parser.state.sync_state.buffer.capacity(), 0);
    assert!(!parser.sync_timeout().pending_timeout());
}

#[test]
fn sync_buffer_stays_bounded_and_flushes_when_over_limit_or_stopped() {
    let mut parser = Processor::<StdSyncHandler>::new();
    let mut handler = Recorder::default();
    let bytes = vec![b'x'; SYNC_BUFFER_SIZE - 10];
    parser.advance(&mut handler, b"\x1b[?2026h");
    for chunk in bytes.chunks(8191) {
        parser.advance(&mut handler, chunk);
    }
    assert!(handler.0.is_empty());
    assert_eq!(parser.sync_bytes_count(), bytes.len());
    assert!(parser.state.sync_state.buffer.capacity() <= SYNC_BUFFER_SIZE);
    parser.advance(&mut handler, b"1234567890123456");
    assert_eq!(handler.0.len(), bytes.len() + 16);
    assert_eq!(&handler.0[bytes.len()..], "1234567890123456");
    assert_eq!(parser.sync_bytes_count(), 0);
    assert_eq!(parser.state.sync_state.buffer.capacity(), 0);
    assert!(!parser.sync_timeout().pending_timeout());

    parser.advance(&mut handler, b"\x1b[?2026h");
    parser.advance(&mut handler, &bytes[..SYNC_RETAIN_BYTES + 1]);
    parser.stop_sync(&mut handler);
    assert_eq!(handler.0.len(), bytes.len() + 16 + SYNC_RETAIN_BYTES + 1);
    assert_eq!(parser.sync_bytes_count(), 0);
    assert_eq!(parser.state.sync_state.buffer.capacity(), 0);
    assert!(!parser.sync_timeout().pending_timeout());
}
