use super::{output, Check};
use std::{fs, path::Path, process::Command};

const LOADER: &str = "ld-silica.so";
const LIBS: [&str; 4] = ["libc.so", "libc++.so.1", "libc++abi.so.1", "libunwind.so.1"];

const RUNTIMES: [(&str, &[&str]); 5] = [
    (LOADER, &[]),
    ("libc.so", &[LOADER]),
    ("libunwind.so.1", &["libc.so"]),
    ("libc++abi.so.1", &["libc.so", "libunwind.so.1"]),
    (
        "libc++.so.1",
        &["libc++abi.so.1", "libunwind.so.1", "libc.so"],
    ),
];

fn bytes(data: &[u8], offset: u64, size: u64) -> Result<&[u8], String> {
    let start = usize::try_from(offset).map_err(|_| "bad offset")?;
    let len = usize::try_from(size).map_err(|_| "bad size")?;
    data.get(start..)
        .and_then(|s| s.get(..len))
        .ok_or_else(|| "truncated ELF".into())
}

fn word(record: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(record[at..at + 8].try_into().unwrap())
}
fn half(record: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(record[at..at + 2].try_into().unwrap())
}

fn string(table: &[u8], offset: u64) -> Result<&str, String> {
    let tail = table
        .get(usize::try_from(offset).map_err(|_| "bad string index")?..)
        .ok_or("invalid string index")?;
    let end = tail
        .iter()
        .position(|b| *b == 0)
        .ok_or("unterminated name")?;
    std::str::from_utf8(&tail[..end]).map_err(|e| e.to_string())
}

fn dynamic(table: &[u8], strings: &[u8], name: Option<&str>, expected: &[&str]) -> Check {
    let mut seen = Vec::new();
    let mut soname = None;
    let mut flags = None;
    let mut flags1 = None;
    for entry in table.as_chunks::<16>().0 {
        let value = word(entry, 8);
        match word(entry, 0) {
            0 => {
                if seen.len() != expected.len() || soname != name {
                    return Err(format!("unexpected SONAME {soname:?} or imports {seen:?}"));
                }
                let right = match (name, expected) {
                    (Some(_), _) => matches!(flags, Some(8 | 10)) && flags1 == Some(1),
                    (None, []) => flags.is_none() && flags1 == Some(0x08000000),
                    (None, _) => matches!(flags, Some(8 | 10)) && flags1 == Some(0x08000001),
                };
                if !right {
                    return Err(format!("unexpected dynamic flags {flags:?} {flags1:?}"));
                }
                return Ok(());
            }
            1 => {
                let lib = string(strings, value)?;
                if !expected.contains(&lib) || seen.contains(&lib) {
                    return Err(format!("unexpected dependency {lib:?}"));
                }
                seen.push(lib);
            }
            14 if soname.is_none() => soname = Some(string(strings, value)?),
            30 if flags.is_none() => flags = Some(value),
            0x6ffffffb if flags1.is_none() => flags1 = Some(value),
            21 if name.is_none() && value == 0 => (),
            2..=13 | 16..=20 | 23..=28 | 32..=33 | 0x6ffffef5 | 0x6ffffff9 => (),
            tag => return Err(format!("unexpected dynamic tag {tag:#x}")),
        }
    }
    Err("missing DT_NULL".into())
}

struct Load<'a> {
    addr: u64,
    data: &'a [u8],
}
fn mapped<'a>(loads: &[Load<'a>], addr: u64, len: u64) -> Result<&'a [u8], String> {
    let mut matches = loads
        .iter()
        .filter_map(|l| bytes(l.data, addr.checked_sub(l.addr)?, len).ok());
    let result = matches.next().ok_or("unmapped dynamic data")?;
    if matches.next().is_some() {
        return Err("ambiguous mapping".into());
    }
    Ok(result)
}

enum Image<'a> {
    Task,
    Static,
    Pie,
    Library(&'a str, &'a [&'a str]),
}

fn inspect(file: &[u8], machine: u16, image: Image<'_>) -> Check {
    let h = bytes(file, 0, 64)?;
    let elf_type = if matches!(image, Image::Task) { 2 } else { 3 };
    if &h[..8] != b"\x7fELF\x02\x01\x01\0"
        || half(h, 16) != elf_type
        || half(h, 18) != machine
        || half(h, 54) != 56
    {
        return Err("wrong ELF64 header".into());
    }
    let headers = bytes(file, word(h, 32), 56 * u64::from(half(h, 56)))?;
    let mut loads = Vec::new();
    let mut end = 0;
    let mut entry_in_code = false;
    let mut table = None;
    let (mut interp, mut stack, mut relro, mut tls) = (false, false, false, false);
    for p in headers.as_chunks::<56>().0 {
        let kind = word(p, 0) as u32;
        let flags = word(p, 0) >> 32;
        let addr = word(p, 16);
        let data = bytes(file, word(p, 8), word(p, 32))?;
        match kind {
            1 => {
                if flags & 3 == 3 || word(p, 32) > word(p, 40) {
                    return Err("invalid LOAD permissions or size".into());
                }
                if addr < end {
                    return Err("overlapping or unordered LOAD".into());
                }
                end = addr.checked_add(word(p, 40)).ok_or("LOAD overflow")?;
                entry_in_code |=
                    flags & 1 != 0 && (addr..addr + word(p, 32)).contains(&word(h, 24));
                loads.push(Load { addr, data });
            }
            2 => {
                if table.replace((addr, data)).is_some() {
                    return Err("duplicate DYNAMIC".into());
                }
            }
            3 => {
                if interp || data != b"ld-silica.so\0" {
                    return Err("unexpected interpreter".into());
                }
                interp = true;
            }
            7 => tls = word(p, 40) > 0,
            0x6474e551 => {
                if stack || flags & 1 != 0 {
                    return Err("unsafe stack".into());
                }
                stack = true;
            }
            0x6474e552 => relro = word(p, 40) > 0,
            _ => (),
        }
    }
    let (name, expected) = match image {
        Image::Task => {
            if !stack
                || interp
                || table.is_some()
                || !entry_in_code
                || loads.first().map(|l| l.addr) != Some(0x400000)
            {
                return Err("invalid freestanding task layout".into());
            }
            return Ok(());
        }
        Image::Static => (None, [].as_slice()),
        Image::Pie => (None, LIBS.as_slice()),
        Image::Library(name, imports) => (Some(name), imports),
    };
    let program = name.is_none();
    if !stack
        || !relro
        || interp != matches!(image, Image::Pie)
        || (program && (!tls || !entry_in_code))
    {
        return Err("invalid stack, RELRO, interpreter or TLS".into());
    }
    let (addr, table) = table.ok_or("missing DYNAMIC")?;
    if table.len() % 16 != 0 || mapped(&loads, addr, table.len() as u64)? != table {
        return Err("invalid DYNAMIC mapping".into());
    }
    let mut strtab = None;
    let mut size = None;
    for e in table.as_chunks::<16>().0 {
        match word(e, 0) {
            0 => break,
            5 if strtab.replace(word(e, 8)).is_some() => return Err("duplicate STRTAB".into()),
            10 if size.replace(word(e, 8)).is_some() => return Err("duplicate STRSZ".into()),
            _ => (),
        }
    }
    let strings = mapped(
        &loads,
        strtab.ok_or("missing STRTAB")?,
        size.ok_or("missing STRSZ")?,
    )?;
    dynamic(table, strings, name, expected)
}

fn read(root: &Path, name: &str) -> Result<Vec<u8>, String> {
    let file = root
        .join(name)
        .canonicalize()
        .map_err(|e| format!("{root:?}/{name}: {e}"))?;
    if file.parent() != Some(root) {
        return Err(format!("runtime escaped {root:?}: {file:?}"));
    }
    fs::read(&file).map_err(|e| format!("{file:?}: {e}"))
}

pub fn task(rustc: &Path, dir: &Path, target: &str, machine: u16) -> Check {
    let exe = dir.join("raw.elf");
    let args = output(
        Command::new(rustc)
            .args([
                "--target",
                target,
                "-Cpanic=abort",
                "-Crelocation-model=static",
                "-Clink-self-contained=no",
                "-Clink-arg=--image-base=0x400000",
                "--print",
                "link-args",
                "raw.rs",
                "-o",
            ])
            .arg(&exe),
    )?;
    for forbidden in ["crt1.o", "crti.o", "crtn.o", "\"-lc\"", "ld-silica.so"] {
        if args.contains(forbidden) {
            return Err(format!("unexpected task linker input {forbidden}"));
        }
    }
    inspect(
        &fs::read(exe).map_err(|e| e.to_string())?,
        machine,
        Image::Task,
    )
}

pub fn mixed(clang: &Path, rustc: &Path, dir: &Path, target: &str, machine: u16) -> Check {
    let exe = dir.join("mixed.elf");
    let root = clang
        .canonicalize()
        .map_err(|e| e.to_string())?
        .parent()
        .and_then(Path::parent)
        .ok_or("missing Clang prefix")?
        .join("sysroot")
        .join(target)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let lib = root.join("lib");
    let rust = output(Command::new(rustc).args(["--target", target, "--print", "target-libdir"]))?;
    let rust = Path::new(rust.trim()).join("self-contained");
    for (name, expected) in RUNTIMES {
        let data = read(&lib, name)?;
        inspect(&data, machine, Image::Library(name, expected))
            .map_err(|e| format!("{name}: {e}"))?;
        if let Some(alias) = name.strip_suffix(".1") {
            if read(&lib, alias)? != data || read(&rust, alias)? != data {
                return Err(format!("linker input differs: {alias}"));
            }
        }
        if read(&rust, name)? != data {
            return Err(format!("Rust runtime differs: {name}"));
        }
    }
    for (options, image) in [(&[][..], Image::Static), (&["-pie"][..], Image::Pie)] {
        output(
            Command::new(clang.with_file_name("clang++"))
                .arg(format!("--target={target}"))
                .arg("--sysroot")
                .arg(&root)
                .args(options)
                .args(["-std=c++20", "mixed.cpp"])
                .arg(dir.join("probe.o"))
                .arg("-o")
                .arg(&exe),
        )?;
        inspect(&fs::read(&exe).map_err(|e| e.to_string())?, machine, image)
            .map_err(|e| format!("linked with {options:?}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entries(tags: &[(u64, u64)]) -> Vec<u8> {
        tags.iter()
            .flat_map(|(tag, value)| tag.to_le_bytes().into_iter().chain(value.to_le_bytes()))
            .collect()
    }

    #[test]
    fn loader_must_be_self_contained() {
        let strings = b"ld-silica.so\0libc.so.6\0";
        let check = |tags: &[(u64, u64)]| dynamic(&entries(tags), strings, Some(LOADER), &[]);
        let mut tags = vec![(14, 0), (30, 10), (0x6ffffffb, 1), (0, 0)];
        assert!(check(&tags).is_ok());
        for bad in [
            (1, 13),
            (14, 0),
            (15, 0),
            (21, 0),
            (22, 0),
            (29, 0),
            (30, 12),
            (0x7fffffff, 13),
        ] {
            tags.insert(0, bad);
            assert!(check(&tags).is_err(), "{bad:?}");
            tags.remove(0);
        }
        tags.pop();
        assert!(check(&tags).is_err());
    }

    #[test]
    fn exact_pie_imports_and_flags() {
        let strings = b"libc.so\0libc.so.6\0bad";
        let check = |tags: &[(u64, u64)]| dynamic(&entries(tags), strings, None, &["libc.so"]);
        let mut tags = [(1, 0), (21, 0), (30, 8), (0x6ffffffb, 0x08000001), (0, 0)];
        assert!(check(&tags).is_ok());
        for bad in [(1, 8), (1, 18), (1, u64::MAX), (21, 0)] {
            tags[0] = bad;
            assert!(check(&tags).is_err());
        }
        tags[0] = (1, 0);
        tags[1] = (1, 0);
        assert!(check(&tags).is_err());
        tags[1] = (21, 0);
        tags[3] = (0x6ffffffb, 1);
        assert!(check(&tags).is_err());
    }

    #[test]
    fn a_static_program_names_no_library() {
        let strings = b"libc.so\0";
        let check = |tags: &[(u64, u64)]| dynamic(&entries(tags), strings, None, &[]);
        assert!(check(&[(21, 0), (0x6ffffffb, 0x08000000), (0, 0)]).is_ok());
        assert!(check(&[(1, 0), (0x6ffffffb, 0x08000000), (0, 0)]).is_err());
        assert!(check(&[(14, 0), (0x6ffffffb, 0x08000000), (0, 0)]).is_err());
        assert!(check(&[(30, 8), (0x6ffffffb, 0x08000001), (0, 0)]).is_err());
        assert!(check(&[(21, 0), (0, 0)]).is_err());
    }

    #[test]
    fn raw_task_entry_must_be_executable_file_data() {
        let mut file = [0u8; 192];
        file[..8].copy_from_slice(b"\x7fELF\x02\x01\x01\0");
        file[16] = 2;
        file[18] = 62;
        file[24..32].copy_from_slice(&0x4000b0_u64.to_le_bytes());
        file[32] = 64;
        file[54] = 56;
        file[56] = 2;
        file[64] = 1;
        file[68] = 5;
        file[80..88].copy_from_slice(&0x400000_u64.to_le_bytes());
        file[96] = 192;
        file[104] = 224;
        file[120..124].copy_from_slice(&0x6474e551_u32.to_le_bytes());
        file[124] = 6;
        assert!(inspect(&file, 62, Image::Task).is_ok());
        for (offset, bad) in [(16, 3), (18, 183), (24, 192), (68, 4), (68, 7), (124, 7)] {
            let mut other = file;
            other[offset] = bad;
            assert!(inspect(&other, 62, Image::Task).is_err());
        }
    }

    #[test]
    fn malformed_program_headers_fail_closed() {
        let mut file = [0u8; 120];
        file[..8].copy_from_slice(b"\x7fELF\x02\x01\x01\0");
        file[16] = 3;
        file[18] = 62;
        file[32] = 64;
        file[54] = 56;
        file[56] = 1;
        file[64] = 1;
        for i in 0..file.len() {
            assert!(inspect(&file[..i], 62, Image::Pie).is_err());
        }
        file[72..80].fill(255);
        assert!(inspect(&file, 62, Image::Pie).is_err());
        file[32..40].fill(255);
        assert!(inspect(&file, 62, Image::Pie).is_err());
    }
}
