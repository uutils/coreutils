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

    let mut mf = File::create(Path::new(&out_dir).join("uutils_map.rs")).unwrap();

    mf.write_all(
        "type UtilityMap<T> = phf::OrderedMap<&'static str, (fn(T) -> i32, fn() -> Command)>;\n\
         \n\
         #[allow(clippy::too_many_lines)]
         #[allow(clippy::unreadable_literal)]
         fn util_map<T: Args>() -> UtilityMap<T> {\n"
            .as_bytes(),
    )
    .unwrap();

    let mut phf_map = phf_codegen::OrderedMap::<&str>::new();
    let mut entries = Vec::new();

    for krate in &crates {
        let map_value = format!("({krate}::uumain, {krate}::uu_app)");
        match krate.as_ref() {
            // 'test' is named uu_test to avoid collision with rust core crate 'test'.
            // It can also be invoked by name '[' for the '[ expr ] syntax'.
            "uu_test" => {
                entries.push(("test", map_value.clone()));
                entries.push(("[", map_value.clone()));
            }
            k if k.starts_with(OVERRIDE_PREFIX) => {
                entries.push((&k[OVERRIDE_PREFIX.len()..], map_value.clone()));
            }
            "false" | "true" => {
                entries.push((
                    krate.as_str(),
                    format!("(r#{krate}::uumain, r#{krate}::uu_app)"),
                ));
            }
            _ => {
                entries.push((krate.as_str(), map_value.clone()));
            }
        }
    }
    entries.sort_by_key(|(name, _)| *name);

    for (name, value) in entries {
        phf_map.entry(name, value);
    }

    write!(mf, "{}", phf_map.build()).unwrap();
    mf.write_all(b"\n}\n").unwrap();

    mf.flush().unwrap();

    #[cfg(feature = "uudoc")]
    write_utils_per_platform(Path::new(&out_dir));
}

/// Save which utilities each platform supports, so that `uudoc` does not need
/// the source tree at runtime.
#[cfg(feature = "uudoc")]
fn write_utils_per_platform(out_dir: &Path) {
    println!("cargo:rerun-if-changed=Cargo.toml");

    let features = package_features();
    let entries = [
        ("unix", ["feat_os_unix"].as_slice()),
        ("windows", &["feat_os_windows"]),
        ("unix_android", &["feat_os_unix_android"]),
        ("linux", &["feat_os_unix", "feat_selinux"]),
    ]
    .map(|(platform, enabled)| {
        let utils = utils_for_features(&features, enabled);
        format!("({platform:?}, &{utils:?})")
    })
    .join(", ");

    let mut file = File::create(out_dir.join("utils_per_platform.rs")).unwrap();
    writeln!(
        file,
        "const UTILS_PER_PLATFORM: &[(&str, &[&str])] = &[{entries}];"
    )
    .unwrap();
}

/// The `[features]` table of this package. With `--no-deps`, cargo only reads
/// the manifests, so this works offline and never downloads a dependency.
#[cfg(feature = "uudoc")]
fn package_features() -> serde_json::Value {
    let output = std::process::Command::new(env::var_os("CARGO").unwrap())
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .expect("failed to run `cargo metadata`");
    assert!(
        output.status.success(),
        "`cargo metadata` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("`cargo metadata` output is not JSON");
    metadata["packages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|package| package["name"] == env!("CARGO_PKG_NAME"))
        .expect("`cargo metadata` does not list this package")["features"]
        .take()
}

/// Follow the features down to the utilities they enable: each utility is an
/// optional dependency, listed as `dep:<name>` (`dep:uu_test` for `test`).
/// Other optional dependencies are listed too, but `uudoc` never looks them up.
#[cfg(feature = "uudoc")]
fn utils_for_features<'a>(features: &'a serde_json::Value, enabled: &[&'a str]) -> Vec<&'a str> {
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = vec!["default"];
    todo.extend(enabled);
    while let Some(feature) = todo.pop() {
        if seen.insert(feature) {
            let implied = features[feature].as_array().into_iter().flatten();
            todo.extend(implied.filter_map(serde_json::Value::as_str));
        }
    }
    seen.into_iter()
        .filter_map(|feature| feature.strip_prefix("dep:"))
        .map(|dep| dep.strip_prefix("uu_").unwrap_or(dep))
        .collect()
}
