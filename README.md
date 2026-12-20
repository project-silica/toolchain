# toolchain
Silica native toolchain qualification and bootstrap

Run the host-side compiler audit from this directory in a Silica workshop.
Supply the compiler executables and corresponding clean source checkouts.

```sh
cargo test --locked --offline
cargo run --locked --offline -- ../target/llvm-silica/bin/clang ../llvm-project \
  "$(rustup which --toolchain silica-x86_64 rustc)" ../rust
```

The audit compares reported revisions with Git HEAD. It exercises Clang
vendor normalization and Rust built-in target registration, checks platform
macros or cfg values, compiles the probes for x86-64, AArch64 and RV64, and
checks LLVM IR triples and ELF object headers. Any failure exits nonzero.
Rust needs a matching core library for each target. CI tests the verifier
itself. A successful compiler audit alone cannot establish sysroot integrity,
linker correctness, guest execution or a reproducible bootstrap.

Append `--link` with complete x86-64 and Arm64 sysroots. The audit checks
the interpreter and every shared library in the mixed Rust/C++ PIE's runtime
graph against the expected SONAMEs and dependencies, using ELF64 program
headers. It checks the machine, stack and load permissions, eager binding,
RELRO presence and PIE TLS. The libraries and linker aliases in the Clang
sysroot must match Rust's self-contained copies byte for byte. This does
not establish the provenance of the library contents or exercise the guest
loader. Run guest tests separately.

The same `--link` run also builds a freestanding entry-point probe for all
three architectures. It requires a static executable based at 0x400000,
an entry in file-backed executable memory, a non-executable stack and no
C runtime, interpreter or dynamic table. This is a link test only.
