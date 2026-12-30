// The build script of librespot, without the git that a vendored copy has none of.
// The values go to `src/version.rs`, whose names must stay.

use rand::Rng;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // The copy upstream comes from a git commit of its own; this one keeps that version's.
    println!("cargo:rustc-env=VERGEN_GIT_SHA=4b3ea68");
    println!("cargo:rustc-env=VERGEN_BUILD_DATE=2025-11-10");
    println!("cargo:rustc-env=VERGEN_GIT_COMMIT_DATE=2025-11-10T00:00:00Z");
    let build_id: String = rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(8)
        .map(char::from)
        .collect();
    println!("cargo:rustc-env=LIBRESPOT_BUILD_ID={build_id}");
}
