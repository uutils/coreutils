// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.
// spell-checker:ignore armv mipsel
use uutests::at_and_ucmd;
use uutests::new_ucmd;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_unexpected_numeric_operand_is_verbatim() {
    for arg in ["007", "1e3", "1.50"] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .arg(arg)
            .fails_with_code(1)
            .stderr_contains(format!("unexpected argument '{arg}' found"));
    }
}

#[test]
fn test_uname() {
    new_ucmd!().succeeds();
}

#[test]
fn test_uname_compatible() {
    new_ucmd!().arg("-a").succeeds();
}

#[rstest::rstest]
fn test_uname_all_omits_unknown_fields(
    #[values("-a", "--all", "-A", "--all-labeled")] all: &str,
    #[values("-p", "-i", "-pi")] unknown: &str,
) {
    let expected = new_ucmd!().arg(all).succeeds();
    for args in [[all, unknown], [unknown, all]] {
        new_ucmd!()
            .args(&args)
            .succeeds()
            .stdout_only(expected.stdout_str());
    }
}

#[rstest::rstest]
#[case::all("-a")]
#[case::all_labeled("--all-labeled")]
#[case::kernel_name("-s")]
#[case::machine("--machine")]
#[case::processor("-p")]
fn test_uname_repeated_option(#[case] arg: &str) {
    let expected = new_ucmd!().arg(arg).succeeds();
    new_ucmd!()
        .args(&[arg, arg])
        .succeeds()
        .stdout_only(expected.stdout_str());
}

#[test]
fn test_uname_name() {
    new_ucmd!().arg("-n").succeeds();
}

#[test]
fn test_uname_processor() {
    let result = new_ucmd!().arg("-p").succeeds();
    let processor = result.stdout_str().trim();

    // Verify it's non-empty
    assert!(!processor.is_empty());

    let machine = new_ucmd!().arg("-m").succeeds().stdout_move_str();
    let machine = machine.trim();

    // The processor (-p) should be a mapped version of the machine (-m)
    // following the logic in src/uu/uname/src/uname.rs
    let expected = match machine {
        // ARM architectures
        "arm64" | "aarch64" | "arm" | "armv7l" | "armv8l" | "armv7" | "armv8" => "arm",
        // x86 architectures
        "x86_64" | "amd64" => "x86_64",
        "i386" | "i486" | "i586" | "i686" => "i386",
        // PowerPC architectures
        "ppc" | "ppc64" | "ppc64le" | "ppc32" => "powerpc",
        // RISC-V architectures
        "riscv32" | "riscv64" => "riscv",
        // SPARC
        "sparc" | "sparc64" => "sparc",
        // MIPS
        "mips" | "mipsel" | "mips64" | "mips64el" => "mips",
        _ => "unknown",
    };

    assert_eq!(processor, expected);
}

#[test]
fn test_uname_hardware_platform() {
    new_ucmd!()
        .arg("-i")
        .succeeds()
        .stdout_str_apply(str::trim_end)
        .stdout_only("unknown");
}

#[test]
fn test_uname_machine() {
    new_ucmd!().arg("-m").succeeds();
}

#[test]
fn test_uname_kernel_version() {
    new_ucmd!().arg("-v").succeeds();
}

#[test]
fn test_uname_kernel() {
    let (_, mut ucmd) = at_and_ucmd!();

    // Under the WASI runner the binary under test is the wasm guest, which
    // reports "WASI" regardless of the host OS.
    #[cfg(wasi_runner)]
    ucmd.arg("-o").succeeds().stdout_is("WASI\n");

    #[cfg(all(target_os = "linux", not(wasi_runner)))]
    {
        let result = ucmd.arg("-o").succeeds();
        assert!(result.stdout_str().to_lowercase().contains("linux"));
    }

    #[cfg(all(not(target_os = "linux"), not(wasi_runner)))]
    ucmd.arg("-o").succeeds();
}

#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
fn test_uname_operating_system() {
    #[cfg(target_os = "android")]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("Android\n");
    #[cfg(target_vendor = "apple")]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("Darwin\n");
    #[cfg(target_os = "freebsd")]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("FreeBSD\n");
    #[cfg(target_os = "fuchsia")]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("Fuchsia\n");
    #[cfg(all(target_os = "linux", any(target_env = "gnu", target_env = "")))]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("GNU/Linux\n");
    #[cfg(all(target_os = "linux", not(any(target_env = "gnu", target_env = ""))))]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("Linux\n");
    #[cfg(target_os = "netbsd")]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("NetBSD\n");
    #[cfg(target_os = "openbsd")]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("OpenBSD\n");
    #[cfg(target_os = "redox")]
    new_ucmd!()
        .arg("--operating-system")
        .succeeds()
        .stdout_is("Redox\n");
    #[cfg(windows)]
    {
        let result = new_ucmd!().arg("--operating-system").succeeds();
        println!("{:?}", result.stdout_str());
        assert!(result.stdout_str().starts_with("MS/Windows"));
    }
}

#[test]
fn test_uname_help() {
    new_ucmd!()
        .arg("--help")
        .succeeds()
        .stdout_contains("system information");
}

#[test]
fn test_uname_output_for_invisible_chars() {
    // let re = regex::Regex::new("[^[[:print:]]]").unwrap(); // matches invisible (and emojis)
    let re = regex::Regex::new("[^[[:print:]]\\p{Other_Symbol}]").unwrap(); // matches invisible (not emojis)
    let result = new_ucmd!().arg("--all").succeeds();
    assert_eq!(re.find(result.stdout_str().trim_end()), None);
}

#[test]
fn test_uname_all_labeled() {
    let result = new_ucmd!().arg("-A").succeeds();
    let stdout = result.stdout_str();
    // One labeled "Label: value" line per item. Like GNU, an unknown processor or
    // hardware platform is omitted, and we never determine either one.
    assert_eq!(stdout.lines().count(), 6);
    for label in [
        "Kernel name: ",
        "Node name: ",
        "Kernel release: ",
        "Kernel version: ",
        "Machine: ",
        "Operating system: ",
    ] {
        assert!(stdout.contains(label), "missing {label:?}");
    }
    assert!(!stdout.contains("Processor:"));
    assert!(!stdout.contains("Hardware platform:"));
}

#[test]
fn test_uname_all_labeled_long_flag() {
    let short = new_ucmd!().arg("-A").succeeds();
    new_ucmd!()
        .arg("--all-labeled")
        .succeeds()
        .stdout_is(short.stdout_str());
}

#[cfg(feature = "json")]
#[test]
fn test_uname_json() {
    let node_name = new_ucmd!().arg("-n").succeeds().stdout_move_str();
    let machine = new_ucmd!().arg("-m").succeeds().stdout_move_str();
    let expected = format!(
        "{{\"node_name\":\"{}\",\"machine\":\"{}\"}}\n",
        node_name.trim_end(),
        machine.trim_end()
    );
    new_ucmd!()
        .args(&["--output-format=json", "-mn"])
        .succeeds()
        .stdout_only(expected);
}
