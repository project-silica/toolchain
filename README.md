# toolchain
Silica native toolchain qualification and bootstrap

Run the host-side compiler audit from this directory in a Silica workshop.
Supply the compiler executables and corresponding clean source checkouts.

```sh
cargo test --locked --offline
cargo run --locked --offline -- ../target/llvm-silica/bin/clang ../llvm-project \
  "$(rustup which --toolchain silica-native rustc)" ../rust
```

The audit compares reported revisions with Git HEAD. It exercises Clang
vendor normalization and Rust built-in target registration, checks platform
macros or cfg values, compiles the probes for AMD64, AArch64 and RV64, and
checks LLVM IR triples and ELF object headers. Any failure exits nonzero.
Rust needs a matching core library for each target. CI tests the verifier
itself. A successful compiler audit alone cannot establish sysroot integrity,
linker correctness, guest execution or a reproducible bootstrap.

Append `--link` with complete AMD64 and Arm64 sysroots. The audit checks
the interpreter and every shared library in the mixed Rust/C++ PIE's runtime
graph against the expected SONAMEs and dependencies, using ELF64 program
headers. It links the program twice: with `-pie`, and with no option, which must
give a static PIE that names no interpreter and no library. It checks the machine, stack and load permissions, eager binding,
RELRO presence and PIE TLS. The libraries and linker aliases in the Clang
sysroot must match Rust's self-contained copies byte for byte. This does
not establish the provenance of the library contents or exercise the guest
loader. Run guest tests separately.

The same `--link` run also builds a freestanding entry-point probe for all
three architectures. It requires a static executable based at 0x400000,
an entry in file-backed executable memory, a non-executable stack and no
C runtime, interpreter or dynamic table. This is a link test only.

## Host bootstrap SDK

The build host runs the compilers in this archive. The generated programs
target Silica. Self-hosting requires a separate guest toolchain.

From a clean workshop on an AMD64 host, acquire and check the sources,
then build both hosted targets and the freestanding RISC-V libraries.

```sh
./bootstrap.sh --toolchain
./tools/pin.sh --group core --group toolchain --check
./tools/toolchain.sh --arch all
./tools/test.sh --fresh --arch all --guest hosted --guest toolchain
```

Maintainers can also dispatch `bootstrap.yml` on toolchain main with
the full workshop commit. The workshop commit must be on workshop main
and pin that exact toolchain revision. The workflow builds LLVM, Clang
and LLD, then Rust and the target runtimes. A clean runner checks every
file and link after relocation, repeats the compiler audit and runs the
AMD64 and Arm64 guests. A separate job attests the tested archive and
publishes a prerelease tagged with the workshop revision.

To check a published build, start in the corresponding clean workshop
after the first two commands above. Use GitHub CLI with attestation support
and GNU tar with zstd. Check the signer and both source revisions before
running any program in the archive.

```sh
set -eu
repo=project-silica/toolchain
revision=$(git rev-parse HEAD)
source=$(git -C toolchain rev-parse HEAD)
dir=$(mktemp -d "$PWD/target/bootstrap.XXXXXX")
gh release download "bootstrap-$revision" --repo "$repo" --dir "$dir"
archive=$dir/silica-bootstrap.tar.zst
gh attestation verify "$archive" --bundle "$dir/provenance.jsonl" --repo "$repo" \
  --signer-workflow "$repo/.github/workflows/bootstrap.yml" --deny-self-hosted-runners \
  --source-ref refs/heads/main --source-digest "$source"
tar --zstd --no-same-owner --same-permissions -C "$dir" -xf "$archive"
./toolchain/ci/sdk.sh check "$PWD" "$dir"
```

The unpacked files stay in the private directory. This verification
leaves the active rustup toolchain and installed sysroots in place.

## The SDK that runs on Silica

`native-sdk.yml` builds `rustc`, Cargo, Clang, LLD and `silica-sdk` as
programs of Silica for AMD64 and Arm64. Dispatch it on toolchain main with a
workshop main commit whose `workspace.toml` names a published compiler built from
the `rust` it pins. It builds LLVM, then Rust, then runs the `native_sdk` guest:
inside Silica the SDK compiles Rust and C++, a kernel, a driver, an app and Cargo,
and what it makes must equal what the build host makes, byte for byte. Only then a
separate job attests both archives and publishes them as `sdk-` and the workshop
commit.

`cargosource` makes the Cargo that the guest builds. `gather` puts Cargo's
sources, the crate `libc`, the crates that Silica changes and every published
crate of the lock file into one tree that needs no network. `build` builds that
tree on the host. The guest builds the same tree and compares the two programs.

```sh
tree=$PWD/target/cargo-source
./tools/patched-crates.sh rust/src/tools/cargo/silica/Cargo.lock "$tree/crates"
cd toolchain
cargo run --locked --offline --bin cargosource -- gather \
  ../rust/src/tools/cargo ../mlibc/crates/libc "$tree"
```

## How the workflows get their sources

A workflow checks out this repository and, beside it, a workspace at the commit
of the workshop it was started with. The shared action `workspace` of `.github`
refuses a commit that is not on the workshop's main, clones every repository at
its pin and checks all of them.
The scripts in `ci/` work in the workspace they are given.
