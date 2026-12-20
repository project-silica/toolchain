use super::{output, Check};
use std::{path::Path, process::Command};

const LIBS: [&str; 4] = ["libc.so", "libc++.so.1", "libc++abi.so.1", "libunwind.so.1"];

fn dependencies(report: &str) -> Check {
    let mut seen = Vec::new();
    for line in report.lines() {
        if line.contains("(RPATH)") || line.contains("(RUNPATH)") || line.contains("(TEXTREL)") {
            return Err(line.into());
        }
        if line.contains("(NEEDED)") {
            let name = line
                .trim()
                .split_once("Shared library: [")
                .and_then(|(_, s)| s.strip_suffix(']'))
                .ok_or("unreadable dependency")?;
            if !LIBS.contains(&name) || seen.contains(&name) {
                return Err(format!("unexpected dependency {name}"));
            }
            seen.push(name);
        }
    }
    if seen.len() != LIBS.len() {
        return Err(format!("incomplete dependency set {seen:?}"));
    }
    Ok(())
}

pub fn mixed(clang: &Path, dir: &Path, target: &str) -> Check {
    let exe = dir.join("mixed.elf");
    output(
        Command::new(clang.with_file_name("clang++"))
            .arg(format!("--target={target}"))
            .args(["-std=c++20", "mixed.cpp"])
            .arg(dir.join("probe.o"))
            .arg("-o")
            .arg(&exe),
    )?;
    let report = output(
        Command::new(clang.with_file_name("llvm-readelf"))
            .args(["-W", "-l", "-d"])
            .arg(exe),
    )?;
    dependencies(&report)?;
    for required in [
        "[Requesting program interpreter: ld-silica.so]",
        "BIND_NOW",
        "NOW PIE",
    ] {
        if !report.contains(required) {
            return Err(format!("missing {required}"));
        }
    }
    for kind in ["TLS", "GNU_RELRO", "GNU_STACK", "LOAD"] {
        if !report
            .lines()
            .any(|l| l.split_whitespace().next() == Some(kind))
        {
            return Err(format!("missing {kind}"));
        }
    }
    for line in report.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if matches!(fields.first(), Some(&"LOAD" | &"GNU_STACK")) {
            if fields.len() < 8 {
                return Err("truncated segment".into());
            }
            let flags = fields[6..fields.len() - 1].join("");
            if flags.contains('E') && (flags.contains('W') || fields[0] == "GNU_STACK") {
                return Err(line.into());
            }
        }
    }
    Ok(())
}

#[test]
fn dependencies_fail_closed() {
    let report = LIBS
        .map(|name| format!("(NEEDED) Shared library: [{name}]"))
        .join("\n");
    assert!(dependencies(&report).is_ok());
    for bad in [
        "(NEEDED) Shared library: [libc.so.6]",
        "(NEEDED) broken",
        "(RUNPATH) /lib",
        "(TEXTREL)",
    ] {
        assert!(dependencies(&format!("{report}\n{bad}")).is_err());
    }
    assert!(dependencies("").is_err());
}
