mod link;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

type Check = Result<(), String>;
const ARCHES: [(&str, u16); 3] = [("amd64", 62), ("aarch64", 183), ("riscv64", 243)];

fn output(cmd: &mut Command) -> Result<String, String> {
    let r = cmd.output().map_err(|e| format!("{cmd:?}: {e}"))?;
    if !r.status.success() {
        return Err(format!("{cmd:?}: {}", String::from_utf8_lossy(&r.stderr)));
    }
    String::from_utf8(r.stdout).map_err(|e| e.to_string())
}

fn revision(repo: &str, version: &str, rust: bool) -> Check {
    let rev = output(Command::new("git").args(["-C", repo, "rev-parse", "HEAD"]))?;
    let rev = rev.trim();
    let found = if rust {
        version.lines().any(|l| l == format!("commit-hash: {rev}"))
    } else {
        version
            .lines()
            .next()
            .is_some_and(|s| s.ends_with(&format!(" {rev})")))
    };
    if !found {
        return Err(format!("{repo} expected {rev}, got {version}"));
    }
    if !output(Command::new("git").args(["-C", repo, "status", "--porcelain"]))?.is_empty() {
        return Err(format!("{repo} has local changes"));
    }
    println!("{repo} {rev}");
    Ok(())
}

fn identity(config: &str, rust: bool) -> Check {
    if rust {
        for flag in [
            "target_os=\"silica\"",
            "target_vendor=\"projectsilica\"",
            "target_pointer_width=\"64\"",
        ] {
            if !config.lines().any(|l| l == flag) {
                return Err(format!("missing {flag}"));
            }
        }
        if config
            .lines()
            .any(|l| matches!(l, "unix" | "windows") || l.starts_with("target_family="))
        {
            return Err("foreign Rust family".into());
        }
    } else {
        for flag in [
            "__silica__ 1",
            "__SIZEOF_POINTER__ 8",
            "__SIZEOF_LONG__ 8",
            "__LP64__ 1",
        ] {
            if !config
                .lines()
                .any(|l| l.strip_prefix("#define ") == Some(flag))
            {
                return Err(format!("missing {flag}"));
            }
        }
        for name in config
            .lines()
            .filter_map(|l| l.strip_prefix("#define ")?.split_whitespace().next())
        {
            if matches!(
                name.trim_matches('_'),
                "linux" | "unix" | "gnu_linux" | "hermit" | "APPLE" | "WIN32" | "POSIX_VERSION"
            ) {
                return Err(format!("foreign macro {name}"));
            }
        }
    }
    Ok(())
}

fn artifact(ir: &str, obj: &[u8], target: &str, machine: u16) -> Check {
    let mut triples = ir.lines().filter(|l| l.starts_with("target triple"));
    if triples.next() != Some(format!("target triple = \"{target}\"").as_str())
        || triples.next().is_some()
    {
        return Err("wrong LLVM IR triple".into());
    }
    if obj.len() < 64
        || &obj[..7] != b"\x7fELF\x02\x01\x01"
        || obj[16..18] != [1, 0]
        || obj[18..20] != machine.to_le_bytes()
    {
        return Err("expected little-endian ELF64 relocatable for target".into());
    }
    Ok(())
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn probe(dir: &Path, compiler: &Path, rust: bool, target: &str, machine: u16) -> Check {
    let mut cmd = Command::new(compiler);
    cmd.arg(format!("--target={target}"));
    let ir = dir.join("probe.ll");
    let obj = dir.join("probe.o");
    let config = if rust {
        let targets = output(Command::new(compiler).args(["--print", "target-list"]))?;
        if !targets.lines().any(|t| t == target)
            || targets
                .lines()
                .filter(|t| t.split('-').nth(2) == Some("silica"))
                .any(|t| {
                    !ARCHES
                        .iter()
                        .any(|(arch, _)| t == format!("{arch}-projectsilica-silica"))
                })
        {
            return Err("missing built-in target or provisional Silica target registered".into());
        }
        let cfg = output(cmd.args(["--print", "cfg"]))?;
        output(
            Command::new(compiler)
                .args([
                    "--target",
                    target,
                    "--crate-type=lib",
                    "--emit=llvm-ir,obj",
                    "--out-dir",
                ])
                .arg(dir)
                .arg("probe.rs"),
        )?;
        cfg
    } else {
        let macros = output(cmd.args(["-dM", "-E", "probe.c"]))?;
        for (args, file) in [(&["-S", "-emit-llvm"][..], &ir), (&["-c"][..], &obj)] {
            output(
                Command::new(compiler)
                    .args(["-target", target])
                    .args(args)
                    .args(["probe.c", "-o"])
                    .arg(file),
            )?;
        }
        macros
    };
    identity(&config, rust)?;
    if !rust {
        let swapped = target.replace("-projectsilica-silica", "-silica-projectsilica");
        let normalized = output(
            Command::new(compiler)
                .arg(format!("--target={swapped}"))
                .arg("-print-target-triple"),
        )?;
        if normalized.trim() != target {
            return Err(format!("unexpected normalization: {normalized}"));
        }
    }
    artifact(
        &fs::read_to_string(ir).map_err(|e| e.to_string())?,
        &fs::read(obj).map_err(|e| e.to_string())?,
        target,
        machine,
    )
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let link = args.len() == 5 && args[4] == "--link";
    if args.len() != 4 && !link {
        eprintln!("usage: silica-qualify CLANG LLVM_SOURCE RUSTC RUST_SOURCE [--link]");
        return ExitCode::FAILURE;
    }
    let mut failed = false;
    for (i, rust) in [(0, false), (2, true)] {
        let compiler = Path::new(&args[i]);
        let report = |result: Check, label: &str| {
            if let Err(e) = result {
                eprintln!("FAIL {compiler:?} {label}: {e}");
                true
            } else {
                println!("PASS {compiler:?} {label}");
                false
            }
        };
        let v = output(Command::new(compiler).arg(if rust { "-vV" } else { "--version" }));
        failed |= report(
            v.and_then(|v| revision(args[i + 1].to_str().ok_or("invalid repo path")?, &v, rust)),
            "source",
        );
        for (arch, machine) in ARCHES {
            let target = format!("{arch}-projectsilica-silica");
            let path = env::temp_dir().join(format!("silica-{}-{arch}-{i}", std::process::id()));
            if let Err(e) = fs::create_dir(&path) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            let dir = Scratch(path);
            let result = probe(&dir.0, compiler, rust, &target, machine);
            if result.is_ok() && link && rust {
                failed |= report(
                    link::task(compiler, &dir.0, &target, machine),
                    &format!("{target} freestanding link"),
                );
            }
            if result.is_ok() && link && rust && arch != "riscv64" {
                failed |= report(
                    link::mixed(Path::new(&args[0]), compiler, &dir.0, &target, machine),
                    &format!("{target} mixed link"),
                );
            }
            failed |= report(result, &target);
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_foreign() {
        let macros = "#define __silica__ 1\n#define __SIZEOF_POINTER__ 8\n#define __SIZEOF_LONG__ 8\n#define __LP64__ 1";
        assert!(identity(&macros.replace("POINTER__ 8", "POINTER__ 4"), false).is_err());
        assert!(identity(&macros.replace("LONG__ 8", "LONG__ 4"), false).is_err());
        assert!(identity(macros, false).is_ok());
        assert!(identity(&format!("{macros}\n#define __unix__ 1"), false).is_err());
        let cfg =
            "target_os=\"silica\"\ntarget_vendor=\"projectsilica\"\ntarget_pointer_width=\"64\"";
        assert!(identity(&cfg.replace("64", "32"), true).is_err());
        assert!(identity(cfg, true).is_ok());
        assert!(identity(&cfg.replace("projectsilica", "unknown"), true).is_err());
        assert!(identity(&format!("{cfg}\nunix"), true).is_err());
    }
    #[test]
    fn reject_mismatch() {
        let ir = "target triple = \"aarch64-projectsilica-silica\"";
        let target = "aarch64-projectsilica-silica";
        let mut obj = [0; 64];
        obj[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        obj[16] = 1;
        obj[18] = 183;
        assert!(artifact(ir, &obj, target, 183).is_ok());
        assert!(artifact(ir, &obj, target, 62).is_err());
        assert!(artifact(ir, &obj[..19], target, 183).is_err());
        assert!(artifact(&ir.replace("projectsilica", "unknown"), &obj, target, 183).is_err());
    }
}
