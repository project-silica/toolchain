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

Append `--link` with complete x86-64 and Arm64 sysroots. This uses
`clang++` and `llvm-readelf` beside Clang. It links each Rust object into
a C++ PIE using thread-local storage and checks the interpreter, direct
dependencies, eager binding, RELRO and segment permissions. This check
does not execute the resulting binaries or inspect transitive dependencies.
