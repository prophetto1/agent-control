fn main() {
    // Refresh the embedded catalog when files are added or removed on stable Rust.
    println!("cargo:rerun-if-changed=agents");
}
