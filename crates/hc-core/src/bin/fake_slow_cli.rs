//! Test-only CLI that ignores its arguments and sleeps.
//! Used by the attach-timeout test; the command sets `kill_on_drop`.

fn main() {
    std::thread::sleep(std::time::Duration::from_secs(5));
}
