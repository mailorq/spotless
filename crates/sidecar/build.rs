// SPDX-License-Identifier: GPL-3.0-or-later
fn main() {
    // Pins are chosen by the target the binary is built for, which only the build script knows.
    let target = std::env::var("TARGET").expect("cargo sets TARGET for build scripts");
    println!("cargo:rustc-env=SPOTLESS_TARGET={target}");
}
