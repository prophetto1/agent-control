// SPDX-License-Identifier: Apache-2.0
// Adapted from CCCC 1080769930c8, cccc-runtime/src/{terminal_response_writer,
// pty_input}.rs. AC serializes control replies and tracked writes on a single
// bounded worker per PTY. See THIRD_PARTY.md and third-party/cccc/LICENSE.

use crate::PtyError;
use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::thread;
use std::time::Duration;
use tokio::sync::oneshot;

const CAPACITY: usize = 64;
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Progress {
    written: AtomicUsize,
    cancelled: AtomicBool,
}

enum Frame {
    Response(Vec<u8>),
    Input(Vec<u8>, Arc<Progress>, Box<dyn FnOnce() + Send>),
    Stop,
}

#[derive(Clone)]
pub(super) struct Responses {
    tx: SyncSender<Frame>,
    stopped: Arc<AtomicBool>,
}

impl Responses {
    /// A stalled writer must never prevent draining the pseudoconsole.
    pub(super) fn enqueue(&self, bytes: Vec<u8>) {
        if !self.stopped.load(Ordering::Acquire)
            && self.tx.try_send(Frame::Response(bytes)).is_err()
        {
            // Lost control output means we cannot safely accept more input.
            self.stopped.store(true, Ordering::Release);
        }
    }
}

pub(super) struct InputWriter {
    queue: Responses,
    uncertain: bool,
}

// Set the guard before yielding. Abandoning a future cannot permit another
// write to race a syscall that has already entered the OS.
struct Pending<'a> {
    progress: Arc<Progress>,
    owner: &'a mut InputWriter,
}

impl Pending<'_> {
    fn finish(self, flushed: bool) -> Result<(), PtyError> {
        if flushed {
            self.owner.uncertain = false;
            Ok(())
        } else {
            Err(PtyError::InputUnconfirmed {
                written: self.progress.written.load(Ordering::Acquire),
            })
        }
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.progress.cancelled.store(true, Ordering::Release);
    }
}

impl InputWriter {
    pub(super) fn start(mut sink: impl Write + Send + 'static) -> io::Result<(Self, Responses)> {
        let (tx, rx) = mpsc::sync_channel(CAPACITY);
        let stopped = Arc::new(AtomicBool::new(false));
        let queue = Responses {
            tx,
            stopped: stopped.clone(),
        };
        thread::Builder::new()
            .name("ac-pty-writer".into())
            .spawn(move || {
                while let Ok(frame) = rx.recv() {
                    if stopped.load(Ordering::Acquire) {
                        break;
                    }
                    match frame {
                        Frame::Stop => break,
                        Frame::Response(data) => {
                            if sink.write_all(&data).and_then(|_| sink.flush()).is_err() {
                                break;
                            }
                        }
                        Frame::Input(data, progress, confirm) => {
                            if write_tracked(&mut sink, &data, &progress, &stopped).is_err() {
                                break;
                            }
                            confirm();
                        }
                    }
                }
                stopped.store(true, Ordering::Release);
            })?;
        Ok((
            Self {
                queue: queue.clone(),
                uncertain: false,
            },
            queue,
        ))
    }

    fn submit(
        &mut self,
        data: &str,
        confirm: impl FnOnce() + Send + 'static,
    ) -> Result<Pending<'_>, PtyError> {
        if self.uncertain || self.queue.stopped.load(Ordering::Acquire) {
            return Err(PtyError::InputUnavailable);
        }
        let progress = Arc::new(Progress::default());
        let frame = Frame::Input(
            data.as_bytes().to_vec(),
            progress.clone(),
            Box::new(confirm),
        );
        self.queue
            .tx
            .try_send(frame)
            .map_err(|_| PtyError::InputUnavailable)?;
        self.uncertain = true;
        Ok(Pending {
            progress,
            owner: self,
        })
    }

    pub(super) fn write(&mut self, data: &str) -> Result<(), PtyError> {
        let (tx, rx) = mpsc::sync_channel(1);
        let pending = self.submit(data, move || {
            let _ = tx.send(());
        })?;
        pending.finish(rx.recv_timeout(WRITE_TIMEOUT).is_ok())
    }

    pub(super) async fn write_async(&mut self, data: &str) -> Result<(), PtyError> {
        let (tx, rx) = oneshot::channel();
        let pending = self.submit(data, move || {
            let _ = tx.send(());
        })?;
        let flushed = matches!(tokio::time::timeout(WRITE_TIMEOUT, rx).await, Ok(Ok(())));
        pending.finish(flushed)
    }

    pub(super) fn stop(&self) {
        self.queue.stopped.store(true, Ordering::Release);
        let _ = self.queue.tx.try_send(Frame::Stop);
    }
}

impl Drop for InputWriter {
    fn drop(&mut self) {
        self.stop();
    }
}

fn write_tracked(
    sink: &mut impl Write,
    mut data: &[u8],
    progress: &Progress,
    stopped: &AtomicBool,
) -> io::Result<()> {
    while !data.is_empty() {
        if stopped.load(Ordering::Acquire) || progress.cancelled.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        match sink.write(&data[..data.len().min(4096)]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(count) => {
                progress.written.fetch_add(count, Ordering::Release);
                data = &data[count..];
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    sink.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    // A pipe that accepts one chunk, then holds the OS write open until
    // released. Disconnecting the observation channel proves worker exit.
    struct PausedSink {
        observed: mpsc::Sender<Vec<u8>>,
        release: mpsc::Receiver<()>,
    }

    impl Write for PausedSink {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.observed.send(data.to_vec()).unwrap();
            self.release.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct Fixture {
        input: InputWriter,
        responses: Responses,
        observed: mpsc::Receiver<Vec<u8>>,
        release: mpsc::Sender<()>,
    }

    fn paused() -> Fixture {
        let (tx, observed) = mpsc::channel();
        let (release, rx) = mpsc::channel();
        let (input, responses) = InputWriter::start(PausedSink {
            observed: tx,
            release: rx,
        })
        .unwrap();
        Fixture {
            input,
            responses,
            observed,
            release,
        }
    }

    const WAIT: Duration = Duration::from_secs(3);

    #[tokio::test(start_paused = true)]
    async fn blocked_input_times_out_without_more_chunks_or_a_retry() {
        let mut f = paused();
        let data = "x".repeat(8192);
        let mut pending = Box::pin(f.input.write_async(&data));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(pending.as_mut().poll(&mut cx), Poll::Pending));
        assert_eq!(f.observed.recv_timeout(WAIT).unwrap().len(), 4096);
        tokio::time::advance(WRITE_TIMEOUT).await;
        assert!(matches!(
            pending.await,
            Err(PtyError::InputUnconfirmed { written: 0 })
        ));
        assert!(matches!(
            f.input.write("retry"),
            Err(PtyError::InputUnavailable)
        ));
        f.release.send(()).unwrap();
        assert_eq!(
            f.observed.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[tokio::test]
    async fn abandoned_keys_waiting_behind_a_cursor_reply_are_never_sent() {
        let mut f = paused();
        f.responses.enqueue(b"cursor".to_vec());
        assert_eq!(f.observed.recv_timeout(WAIT).unwrap(), b"cursor");
        let mut pending = Box::pin(f.input.write_async("operator input"));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        drop(pending);
        assert!(matches!(
            f.input.write_async("retry").await,
            Err(PtyError::InputUnavailable)
        ));
        f.release.send(()).unwrap();
        assert_eq!(
            f.observed.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn full_response_queue_stops_input_without_blocking_the_reader() {
        let mut f = paused();
        f.responses.enqueue(vec![1]);
        assert_eq!(f.observed.recv_timeout(WAIT).unwrap(), [1]);
        for _ in 0..=CAPACITY {
            f.responses.enqueue(vec![2]);
        }
        assert!(f.responses.stopped.load(Ordering::Acquire));
        assert!(matches!(
            f.input.write("operator"),
            Err(PtyError::InputUnavailable)
        ));
        f.input.stop();
        f.release.send(()).unwrap();
        assert_eq!(
            f.observed.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn partial_and_unflushed_writes_keep_the_confirmed_byte_count() {
        struct BrokenSink(usize);
        impl Write for BrokenSink {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                let accepted = self.0.min(data.len());
                self.0 -= accepted;
                Ok(accepted)
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }
        for bytes in [0, 2, 5] {
            let (mut input, _) = InputWriter::start(BrokenSink(bytes)).unwrap();
            assert!(
                matches!(input.write("input"), Err(PtyError::InputUnconfirmed { written }) if written == bytes)
            );
            assert!(matches!(
                input.write("again"),
                Err(PtyError::InputUnavailable)
            ));
        }
    }
}
