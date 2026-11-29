//! Rebuild when the dashboard bundle embedded into the binary changes.

fn main() {
    println!("cargo::rerun-if-changed=../../apps/dashboard/dist");
}
