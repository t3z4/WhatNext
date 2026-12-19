# Fast inner dev loop on Windows. See docs/DEVELOPMENT.md.
# The PowerShell mirror of scripts/dev.sh, with the same
# commands. No Perl or OpenSSL setup is needed before any of
# them: the SQLCipher crypto provider runs over Windows CNG
# (vendor/openssl-src), so there is no vcpkg install and no
# OPENSSL_* variables to set.
#
# Every command here builds into target-fast/ (already in
# .gitignore), the throwaway dev target dir, with the dev
# profile. The fast loop is for iteration only: gate and
# release evidence always comes from the default target dir
# and the commands in CONTRIBUTING.md section 4, never from
# target-fast.
#
# Usage:
#   scripts/dev.ps1 check [crate]        cargo check -p <crate> (default: gpui-app)
#   scripts/dev.ps1 check-all            cargo check --workspace --all-targets
#   scripts/dev.ps1 run [app args...]    cargo run -p gpui-app --features whatsapp
#   scripts/dev.ps1 test <filter> [crate]  cargo test -p <crate> -- <filter>
#   scripts/dev.ps1 test-one <name> [crate]  one test, --exact
#   scripts/dev.ps1 tests                the full suite via the repo
#                                        runner (scripts/test_app.py)

$ErrorActionPreference = "Continue"
Set-Location (Join-Path $PSScriptRoot "..")
if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path (Get-Location) "target-fast"
}

function Invoke-Cargo {
    param([string[]]$CargoArgs)
    & cargo @CargoArgs
    exit $LASTEXITCODE
}

$cmd = if ($args.Count -ge 1) { $args[0] } else { "" }
$rest = if ($args.Count -ge 2) { @($args[1..($args.Count - 1)]) } else { @() }

switch ($cmd) {
    "check" {
        $crate = if ($rest.Count -ge 1) { $rest[0] } else { "gpui-app" }
        Invoke-Cargo @("check", "-p", $crate, "--all-targets")
    }
    "check-all" {
        Invoke-Cargo @("check", "--workspace", "--all-targets")
    }
    "run" {
        Invoke-Cargo (@("run", "-p", "gpui-app", "--features", "whatsapp") + $rest)
    }
    "test" {
        if ($rest.Count -lt 1) {
            Write-Host "usage: scripts/dev.ps1 test <filter> [crate]"
            exit 2
        }
        $crate = if ($rest.Count -ge 2) { $rest[1] } else { "gpui-app" }
        Invoke-Cargo @("test", "-p", $crate, "--", $rest[0])
    }
    "test-one" {
        if ($rest.Count -lt 1) {
            Write-Host "usage: scripts/dev.ps1 test-one <exact-test-name> [crate]"
            exit 2
        }
        $crate = if ($rest.Count -ge 2) { $rest[1] } else { "gpui-app" }
        Invoke-Cargo @("test", "-p", $crate, "--", "--exact", $rest[0])
    }
    "tests" {
        # The full suite belongs to the repo runner, in the
        # default target dir: unset the fast target so runner
        # numbers stay comparable with the gate's.
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
        if (Get-Command python -ErrorAction SilentlyContinue) {
            & python scripts/test_app.py @rest
        } elseif (Get-Command py -ErrorAction SilentlyContinue) {
            & py -3 scripts/test_app.py @rest
        } else {
            Write-Host "scripts/dev.ps1 tests needs Python on PATH (python or py)"
            exit 2
        }
        exit $LASTEXITCODE
    }
    default {
        Write-Host "usage: scripts/dev.ps1 check [crate] | check-all | run [args] | test <filter> [crate] | test-one <name> [crate] | tests"
        exit 2
    }
}
