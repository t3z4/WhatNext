//! WhatNext replacement for the `openssl-src` crate, used
//! through `[patch.crates-io]` in the workspace root.
//!
//! Upstream, this crate builds a vendored OpenSSL from source
//! when `openssl-sys` has its `vendored` feature, which is how
//! `crates/store` gets the crypto provider for its bundled
//! SQLCipher on Windows. Building OpenSSL needs a full Perl
//! for its Configure step, so a Windows machine without Perl
//! (or with only Git's stripped-down Perl) failed `cargo run`
//! before any project code compiled, and the documented fix
//! was installing Strawberry Perl or maintaining a vcpkg
//! OpenSSL by hand.
//!
//! This replacement keeps the exact `Build`/`Artifacts` API
//! the `openssl-sys` build script calls, but instead of
//! compiling OpenSSL it compiles `src/shim.c`: the small
//! OpenSSL API surface SQLCipher's provider calls
//! (AES-256-CBC, HMAC-SHA-1/256/512, PBKDF2-HMAC,
//! RAND_bytes), implemented over Windows CNG (bcrypt), the
//! same arrangement SQLCipher itself uses with CommonCrypto
//! on Apple platforms. The headers under `include/openssl/`
//! declare that surface and nothing else. Algorithms and
//! parameters match the OpenSSL provider, so SQLCipher
//! database files stay interchangeable across platforms and
//! with older Windows builds. Nothing is downloaded and the
//! only runtime dependency is the system `bcrypt.dll`.
//!
//! The patch is inert off Windows: `crates/store` enables the
//! vendored feature only under `cfg(windows)`, and Linux and
//! macOS keep their system crypto provider. Building this
//! crate for a non-Windows target fails with an explanation
//! instead of pretending to provide OpenSSL. A developer who
//! really wants a real OpenSSL can still set
//! `OPENSSL_NO_VENDOR=1` and `OPENSSL_DIR`, which the
//! `openssl-sys` build script honors before it ever calls
//! this crate.
//!
//! Drop the patch when libsqlite3-sys grows a supported
//! custom or CNG provider for its bundled SQLCipher.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Directory holding this crate's shim sources and headers.
/// Upstream this returns the vendored OpenSSL source tree;
/// there is no OpenSSL source here to point at.
pub fn source_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub struct Build {
    out_dir: Option<PathBuf>,
    target: Option<String>,
    host: Option<String>,
}

pub struct Artifacts {
    include_dir: PathBuf,
    lib_dir: PathBuf,
    libs: Vec<String>,
}

impl Build {
    pub fn new() -> Build {
        Build {
            out_dir: env::var_os("OUT_DIR").map(|s| PathBuf::from(s).join("openssl-build")),
            target: env::var("TARGET").ok(),
            host: env::var("HOST").ok(),
        }
    }

    pub fn out_dir<P: AsRef<Path>>(&mut self, path: P) -> &mut Build {
        self.out_dir = Some(path.as_ref().to_path_buf());
        self
    }

    pub fn target(&mut self, target: &str) -> &mut Build {
        self.target = Some(target.to_string());
        self
    }

    pub fn host(&mut self, host: &str) -> &mut Build {
        self.host = Some(host.to_string());
        self
    }

    /// Accepted for API compatibility and ignored: upstream
    /// this points at an OpenSSL installation prefix for
    /// configuration lookup, and there is no OpenSSL here to
    /// configure.
    pub fn openssl_dir<P: AsRef<Path>>(&mut self, _path: P) -> &mut Build {
        self
    }

    /// Exits the process on failure. Use `try_build` to handle
    /// the error.
    pub fn build(&mut self) -> Artifacts {
        match self.try_build() {
            Ok(artifacts) => artifacts,
            Err(error) => panic!("{error}"),
        }
    }

    pub fn try_build(&mut self) -> Result<Artifacts, String> {
        let target = self.target.clone().ok_or_else(|| "TARGET is not set".to_string())?;
        if !target.contains("windows") {
            return Err(format!(
                "the WhatNext openssl-src replacement only provides the \
                 Windows CNG provider for SQLCipher, and target {target} \
                 is not a Windows target. On Linux and macOS, build \
                 without the vendored-openssl feature so SQLCipher uses \
                 the system crypto provider, as crates/store does."
            ));
        }
        let _ = &self.host;
        let out_dir = self.out_dir.clone().ok_or_else(|| "OUT_DIR is not set".to_string())?;
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let include_src = manifest_dir.join("include");
        let include_dir = out_dir.join("include");
        let lib_dir = out_dir.join("lib");
        fs::create_dir_all(include_dir.join("openssl"))
            .map_err(|e| format!("cannot create {}: {e}", include_dir.display()))?;
        fs::create_dir_all(&lib_dir)
            .map_err(|e| format!("cannot create {}: {e}", lib_dir.display()))?;

        // Stage the headers where the openssl-sys build script
        // and the SQLCipher amalgamation expect them:
        // <include_dir>/openssl/*.h.
        let headers = fs::read_dir(include_src.join("openssl"))
            .map_err(|e| format!("cannot read shim headers: {e}"))?;
        for header in headers {
            let header = header.map_err(|e| format!("cannot read shim headers: {e}"))?;
            let path = header.path();
            if path.extension().is_some_and(|ext| ext == "h") {
                println!("cargo:rerun-if-changed={}", path.display());
                fs::copy(&path, include_dir.join("openssl").join(header.file_name()))
                    .map_err(|e| format!("cannot stage {}: {e}", path.display()))?;
            }
        }

        // Archive names follow what the openssl-sys build
        // script looks for: libssl.lib/libcrypto.lib on MSVC,
        // libssl.a/libcrypto.a on the GNU target. The cc crate
        // adds the lib prefix and the platform suffix itself on
        // GNU, and neither on MSVC, hence the different stems.
        let msvc = target.contains("msvc");
        let (crypto_stem, ssl_stem) =
            if msvc { ("libcrypto", "libssl") } else { ("crypto", "ssl") };
        // Match the CRT flavor the final binary links: the
        // release build sets -C target-feature=+crt-static so
        // whatnext.exe imports no VCRUNTIME DLL, and a /MD shim
        // object would drag the dynamic CRT back in.
        let crt_static = msvc
            && env::var("CARGO_CFG_TARGET_FEATURE")
                .is_ok_and(|features| features.split(',').any(|f| f == "crt-static"));

        for (source, stem) in [("shim.c", crypto_stem), ("ssl_dummy.c", ssl_stem)] {
            let source_path = manifest_dir.join("src").join(source);
            println!("cargo:rerun-if-changed={}", source_path.display());
            let mut build = cc::Build::new();
            build.file(&source_path).include(&include_src).out_dir(&lib_dir).static_crt(crt_static);
            build.compile(stem);
        }

        // The shim calls BCrypt* in the system bcrypt library.
        // shim.c also carries an MSVC pragma for it; this link
        // directive is what covers the GNU target.
        println!("cargo:rustc-link-lib=dylib=bcrypt");

        Ok(Artifacts {
            include_dir,
            lib_dir,
            libs: vec![ssl_stem.to_string(), crypto_stem.to_string()],
        })
    }
}

impl Default for Build {
    fn default() -> Build {
        Build::new()
    }
}

impl Artifacts {
    pub fn include_dir(&self) -> &Path {
        &self.include_dir
    }

    pub fn lib_dir(&self) -> &Path {
        &self.lib_dir
    }

    pub fn libs(&self) -> &[String] {
        &self.libs
    }

    pub fn print_cargo_metadata(&self) {
        println!("cargo:rustc-link-search=native={}", self.lib_dir.display());
        for lib in &self.libs {
            println!("cargo:rustc-link-lib=static={lib}");
        }
        println!("cargo:include={}", self.include_dir.display());
        println!("cargo:lib={}", self.lib_dir.display());
        println!("cargo:rustc-link-lib=dylib=bcrypt");
    }
}
