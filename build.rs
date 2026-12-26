// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (vars) krate mangen tldr

use std::env;
use std::fs::File;
use std::io::Write;
use std::path::Path;

pub fn main() {
    const ENV_FEATURE_PREFIX: &str = "CARGO_FEATURE_";
    const FEATURE_PREFIX: &str = "feat_";
    const OVERRIDE_PREFIX: &str = "uu_";

    // Do not rebuild build script unless the script itself or the enabled features are modified
    // See <https://doc.rust-lang.org/cargo/reference/build-scripts.html#change-detection>
    println!("cargo:rerun-if-changed=build.rs");

    // Check for tldr.zip when building uudoc to warn users once at build time
    // instead of repeatedly at runtime for each utility
    println!("cargo:rerun-if-changed=docs/tldr.zip");
    if env::var("CARGO_FEATURE_UUDOC").is_ok() && !Path::new("docs/tldr.zip").exists() {
        println!(
            "cargo:warning=No tldr archive found, so the documentation will not include examples."
        );
        println!("cargo:warning=To include examples, download the tldr archive:");
        println!(
            "cargo:warning=  curl -L https://github.com/tldr-pages/tldr/releases/latest/download/tldr.zip -o docs/tldr.zip"
        );
    }

    if let Ok(profile) = env::var("PROFILE") {
        println!("cargo:rustc-cfg=build={profile:?}");
    }

    let mut crates = Vec::new();

    let out_dir = env::var("OUT_DIR").unwrap();

    let target_os = env::var_os("CARGO_CFG_TARGET_OS").unwrap();
    let target_vendor = env::var_os("CARGO_CFG_TARGET_VENDOR").unwrap();
    for (key, val) in env::vars() {
        if val == "1" && key.starts_with(ENV_FEATURE_PREFIX) {
            let krate = key[ENV_FEATURE_PREFIX.len()..].to_lowercase();
            // Allow this as we have a bunch of info in the comments
            #[allow(clippy::match_same_arms)]
            match krate.as_ref() {
                "chcon" | "runcon" if !(target_os == "linux" || target_os == "android") => {
                    continue;
                }
                "pinky" | "who"
                    if !(target_vendor == "apple"
                        || target_os == "cygwin"
                        || target_os == "freebsd"
                        || target_os == "linux"
                        || target_os == "netbsd") =>
                {
                    continue;
                }
                "default" | "macos" | "unix" | "windows" | "selinux" | "smack" | "zip"
                | "clap_complete" | "clap_mangen" | "fluent_syntax" | "json" | "openssl" => {
                    continue;
                }
                "nightly" | "test_unimplemented" | "expensive_tests" | "test_risky_names" => {
                    continue;
                } // crate-local custom features
                "uudoc" => continue, // is not a utility
                "test" => continue, // over-ridden with 'uu_test' to avoid collision with rust core crate 'test'
                s if s.starts_with(FEATURE_PREFIX) => continue, // crate feature sets
                _ => {}             // util feature name
            }
            crates.push(krate);
        }
    }
    crates.sort();

    // The dispatcher needs entry points only. Keep documentation builders
    // out of the runtime map, including in builds that also produce uudoc.
    let mut entries = Vec::new();
    for krate in &crates {
        let name = krate.strip_prefix(OVERRIDE_PREFIX).unwrap_or(krate);
        entries.push((name, krate));
        if krate == "uu_test" {
            entries.push(("[", krate));
        }
    }
    entries.sort_by_key(|(name, _)| *name);

    let out = Path::new(&out_dir);
    let names: Vec<_> = entries.iter().map(|(name, _)| *name).collect();
    std::fs::write(out.join("uutils_list.txt"), names.join(", ")).unwrap();

    let mut mains = phf_codegen::OrderedMap::<&str>::new();
    let mut commands = phf_codegen::OrderedMap::<&str>::new();
    for (name, krate) in entries {
        mains.entry(name, format!("r#{krate}::uumain"));
        let command = match name {
            "true" | "false" => format!("|| status_command({name:?}, \"{name}-about\")"),
            _ => format!("r#{krate}::uu_app"),
        };
        commands.entry(name, command);
    }
    writeln!(
        File::create(out.join("uutils_map.rs")).unwrap(),
        "{}",
        mains.build()
    )
    .unwrap();
    writeln!(
        File::create(out.join("uudoc_map.rs")).unwrap(),
        "{}",
        commands.build()
    )
    .unwrap();
}
