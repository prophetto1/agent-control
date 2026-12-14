//! A hung `hermes gateway attach` must time out and kill the child.

use std::time::{Duration, Instant};

use hc_core::{Error, attach_with_timeout};

#[tokio::test]
async fn attach_times_out() {
    let started = Instant::now();
    let result = attach_with_timeout(
        env!("CARGO_BIN_EXE_fake_slow_cli"),
        Duration::from_millis(200),
    )
    .await;

    assert!(
        matches!(result, Err(Error::Timeout("hermes gateway attach"))),
        "unexpected result: {result:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "timeout took {:?}",
        started.elapsed()
    );
}
