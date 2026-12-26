#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const LOCK: &str = "silica/Cargo.lock";
const STRIP: &str = "profile.release.strip='symbols'";

fn said(what: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("{}: {e}", what.display())
}

fn run(command: &mut Command) -> Result<Vec<u8>, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let out = command
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("{name}: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("{name}: {}", out.status))
    }
}

fn copy_tracked(from: &Path, to: &Path) -> Result<(), String> {
    let list = run(Command::new("git")
        .arg("-C")
        .arg(from)
        .args(["ls-files", "-z"]))?;
    let list = String::from_utf8(list)
        .map_err(|_| format!("{}: a file name is not UTF-8", from.display()))?;
    for name in list.split_terminator('\0') {
        let (from, to) = (from.join(name), to.join(name));
        if from.is_dir() {
            continue;
        }
        fs::create_dir_all(to.parent().unwrap_or(Path::new("."))).map_err(said(&to))?;
        fs::copy(&from, &to).map_err(said(&from))?;
    }
    Ok(())
}

fn relative(patches: &str, crates: &Path) -> Result<String, String> {
    let absolute = format!("path = \"{}/", crates.display());
    let lines = patches
        .lines()
        .filter(|line| !line.starts_with('[') && !line.is_empty());
    lines
        .map(|line| match line.split_once(&absolute) {
            Some((before, after)) => Ok(format!("{before}path = \"crates/{after}\n")),
            None => Err(format!(
                "a patched crate is not in {}: {line}",
                crates.display()
            )),
        })
        .collect()
}

fn config(patches: &str, registry: bool) -> String {
    let source = "[source.crates-io]\nreplace-with = \"carried\"\n\n\
                  [source.carried]\nlocal-registry = \"registry\"\n\n";
    let source = if registry { source } else { "" };
    format!(
        "[resolver]\nlockfile-path = \"cargo/{LOCK}\"\n\n{source}[patch.crates-io]\n\
         home = {{ path = \"cargo/crates/home\" }}\nlibc = {{ path = \"libc\" }}\n{patches}"
    )
}

#[derive(Debug, PartialEq, Eq)]
struct Crate<'a> {
    name: &'a str,
    version: &'a str,
    checksum: &'a str,
}

fn published(lock: &str) -> Vec<Crate<'_>> {
    let packages = lock.split("[[package]]").skip(1);
    packages
        .filter_map(|package| {
            let field = |key: &str| {
                let line = package
                    .lines()
                    .find_map(|line| line.strip_prefix(key)?.strip_prefix(" = \""))?;
                line.strip_suffix('"')
            };
            Some(Crate {
                name: field("name")?,
                version: field("version")?,
                checksum: field("checksum")?,
            })
        })
        .collect()
}

fn index_path(name: &str) -> String {
    let name = name.to_ascii_lowercase();
    match name.len() {
        1 | 2 => format!("{}/{name}", name.len()),
        3 => format!("3/{}/{name}", &name[..1]),
        _ => format!("{}/{}/{name}", &name[..2], &name[2..4]),
    }
}

fn index_line<'a>(cached: &'a [u8], of: &Crate) -> Option<&'a str> {
    let named = format!("{{\"name\":\"{}\",\"vers\":\"{}\",", of.name, of.version);
    let lines = cached
        .split(|b| *b == 0)
        .filter_map(|line| std::str::from_utf8(line).ok());
    lines
        .filter(|line| line.starts_with(&named))
        .find(|line| line.contains(of.checksum))
}

fn first(places: &[PathBuf], name: &str) -> Result<PathBuf, String> {
    let mut found = places.iter().map(|place| place.join(name));
    found
        .find(|file| file.is_file())
        .ok_or_else(|| format!("Cargo's cache has no {name}"))
}

fn caches(home: &Path, kind: &str, under: &str) -> Result<Vec<PathBuf>, String> {
    let dir = home.join("registry").join(kind);
    let entries = fs::read_dir(&dir).map_err(said(&dir))?;
    Ok(entries
        .filter_map(|entry| Some(entry.ok()?.path().join(under)))
        .collect())
}

fn carry(lock: &str, home: &Path, registry: &Path) -> Result<usize, String> {
    let (archives, indexes) = (caches(home, "cache", "")?, caches(home, "index", ".cache")?);
    let mut lines: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let wanted = published(lock);
    fs::create_dir(registry).map_err(said(registry))?;
    for of in &wanted {
        let name = format!("{}-{}.crate", of.name, of.version);
        let archive = first(&archives, &name)?;
        fs::copy(&archive, registry.join(&name)).map_err(said(&archive))?;
        let index = index_path(of.name);
        let cached = first(&indexes, &index)?;
        let cached = fs::read(&cached).map_err(said(&cached))?;
        let line = index_line(&cached, of)
            .ok_or_else(|| format!("Cargo's index has no {} {}", of.name, of.version))?;
        lines.entry(index).or_default().insert(line.to_string());
    }
    for (index, lines) in lines {
        let file = registry.join("index").join(index);
        fs::create_dir_all(file.parent().unwrap_or(registry)).map_err(said(&file))?;
        let text = lines
            .into_iter()
            .fold(String::new(), |all, line| all + &line + "\n");
        fs::write(&file, text).map_err(said(&file))?;
    }
    Ok(wanted.len())
}

fn gather(sources: &Path, libc: &Path, tree: &Path) -> Result<usize, String> {
    let tree = fs::canonicalize(tree).map_err(said(tree))?;
    let home = env::var_os("CARGO_HOME").map(PathBuf::from);
    let home = home
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".cargo")))
        .ok_or("no CARGO_HOME")?;
    let (cargo, crates) = (tree.join("cargo"), tree.join("crates"));
    let made = crates.join("config.toml");
    let patches = relative(&fs::read_to_string(&made).map_err(said(&made))?, &crates)?;
    copy_tracked(sources, &cargo)?;
    copy_tracked(libc, &tree.join("libc"))?;
    let lock_file = cargo.join(LOCK);
    let lock = fs::read_to_string(&lock_file).map_err(said(&lock_file))?;

    let file = tree.join(".cargo/config.toml");
    fs::create_dir(tree.join(".cargo")).map_err(said(&file))?;
    fs::write(&file, config(&patches, false)).map_err(said(&file))?;
    run(Command::new("cargo")
        .args(["fetch", "--locked", "--quiet"])
        .current_dir(&cargo))?;
    let carried = carry(&lock, &home, &tree.join("registry"))?;
    fs::write(&file, config(&patches, true)).map_err(said(&file))?;
    fs::remove_file(&made).map_err(said(&made))?;
    Ok(carried)
}

struct Compilers {
    rust: PathBuf,
    llvm: PathBuf,
    sysroot: PathBuf,
    target: String,
}

fn only_entry(dir: &Path) -> Result<PathBuf, String> {
    let entries = fs::read_dir(dir).map_err(said(dir))?;
    let entries: Vec<_> = entries.filter_map(Result::ok).collect();
    match entries.as_slice() {
        [one] => Ok(one.path()),
        all => Err(format!(
            "{} has {} entries, not one",
            dir.display(),
            all.len()
        )),
    }
}

fn march(target: &str) -> Result<&'static str, String> {
    match target.split('-').next() {
        Some("amd64") => Ok("x86-64-v3"),
        Some("aarch64") => Ok("armv8-a"),
        _ => Err(format!("no Cargo is built for {target}")),
    }
}

fn flags(with: &Compilers, maps: &[(PathBuf, &str)]) -> Result<(String, String), String> {
    let mut c = format!(
        "--target={} --sysroot={} -march={}",
        with.target,
        with.sysroot.display(),
        march(&with.target)?
    );
    let mut rust = Vec::new();
    for (from, to) in maps {
        let _ = write!(c, " -ffile-prefix-map={}={to}", from.display());
        rust.push(format!("'--remap-path-prefix={}={to}'", from.display()));
    }
    let rust = rust.join(",");
    Ok((c, format!("target.{}.rustflags=[{rust}]", with.target)))
}

fn build(tree: &Path, with: &Compilers, work: &Path) -> Result<PathBuf, String> {
    let absolute = |path: &Path| std::path::absolute(path).map_err(said(path));
    let (tree, work) = (absolute(tree)?, absolute(work)?);
    let (home, out) = (work.join("home"), work.join("target"));
    fs::create_dir_all(&home).map_err(said(&home))?;
    let cargo = |args: &[&str]| {
        let mut command = Command::new(with.rust.join("bin/cargo"));
        command
            .args(args)
            .args(["--locked", "--offline", "--target", &with.target])
            .current_dir(tree.join("cargo"))
            .env("CARGO_HOME", &home)
            .env("CARGO_TARGET_DIR", &out)
            .env("RUSTC", with.rust.join("bin/rustc"))
            .env("RUSTC_WRAPPER", "")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS");
        command
    };
    let unpacked = home.join("registry/src");
    if unpacked.exists() {
        fs::remove_dir_all(&unpacked).map_err(said(&unpacked))?;
    }
    run(&mut cargo(&["fetch"]))?;
    let crates = only_entry(&unpacked)?;
    let maps = [
        (out.clone(), "/built"),
        (tree.clone(), "/source"),
        (crates, "/crates"),
    ];
    let (c, rust) = flags(with, &maps)?;
    let mut command = cargo(&["build", "--release", "--bin", "cargo", "--config", &rust]);
    command.args(["--config", STRIP]);
    let of = with.target.replace('-', "_");
    for (tool, program) in [
        ("CC", "clang"),
        ("CXX", "clang++"),
        ("AR", "llvm-ar"),
        ("RANLIB", "llvm-ranlib"),
    ] {
        command.env(format!("{tool}_{of}"), with.llvm.join("bin").join(program));
    }
    command
        .env(format!("CFLAGS_{of}"), &c)
        .env(format!("CXXFLAGS_{of}"), &c);
    run(&mut command)?;
    Ok(out.join(&with.target).join("release/cargo"))
}

const USAGE: &str = "usage: cargosource gather <Cargo's sources> <libc's sources> <tree with the patched crates in crates/>
       cargosource build <gathered tree> <Rust for Silica> <LLVM> <sysroot> <target> <work directory>";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["gather", cargo, libc, tree] => gather(cargo.as_ref(), libc.as_ref(), tree.as_ref())
            .map(|crates| println!("Cargo's sources and {crates} published crates are in {tree}")),
        ["build", tree, rust, llvm, sysroot, target, work] => {
            let with = Compilers {
                rust: rust.into(),
                llvm: llvm.into(),
                sysroot: sysroot.into(),
                target: target.to_string(),
            };
            build(tree.as_ref(), &with, work.as_ref()).map(|cargo| println!("{}", cargo.display()))
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: cargosource: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCKED: &str = "version = 4\n\n[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"cfg-if\"\nversion = \"1.0.4\"\nsource = \"registry\"\nchecksum = \"77\"\ndependencies = [\n \"a\",\n]\n";

    fn line(vers: &str, sum: &str) -> String {
        format!("{{\"name\":\"cfg-if\",\"vers\":\"{vers}\",\"cksum\":\"{sum}\"}}")
    }

    #[test]
    fn a_patched_crate_is_named_from_where_the_tree_is() {
        let made = "[patch.crates-io]\n\"tar\" = { package = \"tar\", path = \"/w/crates/tar\" }\n";
        let of = relative(made, Path::new("/w/crates")).unwrap();
        assert_eq!(
            of,
            "\"tar\" = { package = \"tar\", path = \"crates/tar\" }\n"
        );
        assert!(relative(made, Path::new("/elsewhere")).is_err());
    }

    #[test]
    fn both_compilers_forget_the_same_directories() {
        let with = |target: &str| Compilers {
            rust: "/r".into(),
            llvm: "/l".into(),
            sysroot: "/s".into(),
            target: target.into(),
        };
        let maps = [(PathBuf::from("/w/target"), "/built")];
        let (c, rust) = flags(&with("aarch64-projectsilica-silica"), &maps).unwrap();
        assert!(
            c.ends_with("-march=armv8-a -ffile-prefix-map=/w/target=/built"),
            "{c}"
        );
        assert!(
            rust.ends_with("rustflags=['--remap-path-prefix=/w/target=/built']"),
            "{rust}"
        );
        assert!(flags(&with("riscv64-projectsilica-silica"), &maps).is_err());
    }

    #[test]
    fn only_published_crates_are_carried() {
        assert_eq!(
            published(LOCKED),
            [Crate {
                name: "cfg-if",
                version: "1.0.4",
                checksum: "77"
            }]
        );
    }

    #[test]
    fn a_crate_is_indexed_where_cargo_looks() {
        let paths = ["a", "ab", "Abc", "cfg-if"].map(index_path);
        assert_eq!(paths, ["1/a", "2/ab", "3/a/abc", "cf/g-/cfg-if"]);
    }

    #[test]
    fn an_index_line_is_of_the_version_and_the_checksum() {
        let cached = format!("etag\0{}\0{}\0", line("1.0.40", "77"), line("1.0.4", "77"));
        let of = |checksum| Crate {
            name: "cfg-if",
            version: "1.0.4",
            checksum,
        };
        assert_eq!(
            index_line(cached.as_bytes(), &of("77")),
            Some(line("1.0.4", "77").as_str())
        );
        assert_eq!(index_line(cached.as_bytes(), &of("88")), None);
    }

    #[test]
    fn what_the_lock_file_names_is_carried_and_nothing_else() {
        let home = env::temp_dir().join(format!("cargosource-{}", std::process::id()));
        let (cache, index) = (
            home.join("registry/cache/x"),
            home.join("registry/index/x/.cache/cf/g-"),
        );
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&index).unwrap();
        for name in ["cfg-if-1.0.4", "cfg-if-1.0.3"] {
            fs::write(cache.join(format!("{name}.crate")), name).unwrap();
        }
        let cached = format!("etag\0{}\0{}\0", line("1.0.3", "66"), line("1.0.4", "77"));
        fs::write(index.join("cfg-if"), cached).unwrap();
        let out = home.join("out");
        let carried = carry(LOCKED, &home, &out);
        let files = |dir: &Path| fs::read_dir(dir).unwrap().count();
        let held = (files(&out), fs::read(out.join("cfg-if-1.0.4.crate")));
        let indexed = fs::read_to_string(out.join("index/cf/g-/cfg-if"));
        let unindexed = carry(&LOCKED.replace("77", "88"), &home, &home.join("other"));
        let absent = carry(&LOCKED.replace("1.0.4", "1.0.5"), &home, &home.join("none"));
        fs::remove_dir_all(&home).unwrap();
        assert_eq!(carried, Ok(1));
        assert_eq!(
            (held.0, held.1.unwrap().as_slice()),
            (2, &b"cfg-if-1.0.4"[..])
        );
        assert_eq!(indexed.unwrap(), line("1.0.4", "77") + "\n");
        assert!(unindexed.unwrap_err().contains("index has no cfg-if 1.0.4"));
        assert!(absent.unwrap_err().contains("no cfg-if-1.0.5.crate"));
    }
}
