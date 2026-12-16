#[cfg(windows)]
#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    ac_host::cli::run(
        ac_host::Endpoint::current()?,
        std::env::args().skip(1).collect(),
    )
    .await
}
#[cfg(not(windows))]
fn main() {
    eprintln!("ac-host requires Windows");
    std::process::exit(1);
}
