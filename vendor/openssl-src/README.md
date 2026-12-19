# openssl-src replacement: SQLCipher over Windows CNG

This directory replaces the crates.io `openssl-src` crate
through `[patch.crates-io]` in the workspace root. It exists
so a Windows build needs no Perl, no vcpkg, and no OpenSSL
install: `cargo run -p gpui-app --features whatsapp` works on
a machine with only Rust and the Visual Studio C++ workload
(plus CMake for the protocol library's other native
dependencies).

## Why

`crates/store` encrypts the chat archive with SQLCipher
(`rusqlite` feature `bundled-sqlcipher-vendored-openssl` on
Windows). Upstream, the vendored half of that feature builds
OpenSSL from source, and OpenSSL's Configure step needs a
full Perl. Without Strawberry Perl the Windows build died in
the `openssl-src` build script before any project code
compiled; Git for Windows' stripped-down Perl is not enough
either. The documented alternatives were installing Perl or
maintaining a vcpkg OpenSSL and pointing `OPENSSL_*`
variables at it, both manual prerequisites for a step the
developer should not have to think about.

The options considered:

- A different SQLCipher crypto provider. SQLCipher ships
  OpenSSL, CommonCrypto (Apple), LibTomCrypt, and NSS
  providers. The bundled SQLCipher in libsqlite3-sys 0.30
  (SQLCipher 4.5.7) selects its provider at compile time with
  no custom-provider hook (that arrived in SQLCipher 4.7),
  and libsqlite3-sys exposes no way to select LibTomCrypt or
  to inject its headers and library from this workspace.
  Vendoring all of libsqlite3-sys to change one define meant
  carrying a 9.6 MB amalgamation in this repository.
- A prebuilt OpenSSL downloaded by a build script, hash
  verified. Workable, but the available static MSVC builds
  are tens of megabytes per clean build, their CRT flavor
  (/MD versus the /MT the release build links) is not
  guaranteed to match, and the build would trust a third
  party's binary for the archive encryption.
- Replacing SQLCipher with a different store encryption.
  Rejected: existing archives are SQLCipher databases and
  must keep opening.
- Implementing the provider over Windows CNG. Chosen.

## What this is

SQLCipher's OpenSSL provider calls a small, fixed API
surface: AES-256-CBC with padding disabled, HMAC with
SHA-1/SHA-256/SHA-512, PBKDF2-HMAC, and `RAND_bytes`.
`src/shim.c` implements exactly that surface over Windows
CNG (`bcrypt.dll`, part of Windows), the same arrangement
SQLCipher itself uses with CommonCrypto on Apple platforms.
`include/openssl/` declares that surface and nothing else, so
code that tried to use more of OpenSSL would fail to compile
instead of silently linking a partial provider. `src/lib.rs`
keeps the `Build`/`Artifacts` API the `openssl-sys` build
script calls, stages the headers, and compiles the shim into
the `libcrypto` archive that build script expects, plus an
inert `libssl` archive because the vendored link line names
both. Nothing is downloaded; the only runtime dependency
beyond the CRT is the system `bcrypt.dll`, so the shipped
exe still imports Windows system DLLs only.

The headers declare the OpenSSL 1.1.1 API level, so SQLCipher
takes its `HMAC_CTX` branch instead of the OpenSSL 3
`EVP_MAC` branch; both compute the same HMAC. That version
number is an API declaration, not a claim that OpenSSL is
present: `PRAGMA cipher_provider_version` answers "WhatNext
CNG provider (SQLCipher OpenSSL API shim, no OpenSSL)".
`PRAGMA cipher_provider` still answers "openssl" because
that string is compiled into SQLCipher's provider.

Algorithms and parameters are identical to the OpenSSL
provider's, so database files are interchangeable with the
Linux build (system OpenSSL), the macOS build (CommonCrypto
through the Security framework), and Windows builds made
before this provider existed. Existing archives open
unchanged; no migration runs.

## Scope and escape hatch

The patch is inert off Windows: `crates/store` enables the
vendored feature only under `cfg(windows)`. The GNU Windows
cross-check from a Linux host compiles the same shim with
mingw-w64, which ships `bcrypt.h` and `libbcrypt`. Building
this crate for a non-Windows target fails with an
explanation rather than pretending to provide OpenSSL.

A developer who really wants a real OpenSSL can set
`OPENSSL_NO_VENDOR=1` and `OPENSSL_DIR`; the `openssl-sys`
build script honors that before it ever calls this crate.
That path needs the OpenSSL install (and, to build one from
source, Perl) it always needed, and is not the supported
default.

Drop this patch when libsqlite3-sys grows a supported custom
or CNG provider for its bundled SQLCipher, or when the store
stops using SQLCipher on Windows.
