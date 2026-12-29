param(
    [switch]$SkipBuild,
    [string]$OutDir = "dist/windows"
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if ([string]::IsNullOrWhiteSpace($env:RUNE_BIN)) {
        $cmd = Get-Command rune -ErrorAction SilentlyContinue
        if (-not $cmd) {
            throw "rune CLI not found. Set RUNE_BIN or put rune on PATH (see distribution/README.md)."
        }
        $env:RUNE_BIN = $cmd.Source
    }
    $rune = $env:RUNE_BIN
    if (-not (Test-Path $rune)) { throw "RUNE_BIN does not exist: $rune" }

    if (-not $SkipBuild) {
        cargo build --release -p hlam -p hlam-cli
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    }

    $bin = Join-Path (Join-Path $root "target") "release/hlam.exe"
    $cli = Join-Path (Join-Path $root "target") "release/hlam-cli.exe"
    if (-not (Test-Path $bin)) { throw "Binary not found: $bin" }
    if (-not (Test-Path $cli)) { throw "CLI binary not found: $cli" }

    # hlam-cli.exe is packaged beside hlam.exe in the portable directory, zip and setup payload.
    & $rune bundle --manifest-path Cargo.toml --bin-path $bin `
        --resource "${cli}:hlam-cli.exe" `
        --format win-dir,win-zip,win-setup --out-dir $OutDir
    if ($LASTEXITCODE -ne 0) { throw "rune bundle failed" }

    $winDirCli = Join-Path $OutDir "hlam-windows-x86_64/hlam-cli.exe"
    if (-not (Test-Path $winDirCli)) { throw "hlam-cli.exe missing from portable directory: $winDirCli" }

    $artifacts = @(
        (Join-Path $OutDir "hlam-windows-x86_64.zip"),
        (Join-Path $OutDir "hlam-windows-x86_64-setup.exe")
    )
    $lines = foreach ($a in $artifacts) {
        if (-not (Test-Path $a)) { throw "Expected artifact missing: $a" }
        $hash = (Get-FileHash $a -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $(Split-Path -Leaf $a)"
    }
    Set-Content -Path (Join-Path $OutDir "SHA256SUMS.txt") -Value $lines -Encoding ascii
    Write-Host "Windows artifacts written to $OutDir"
} finally {
    Pop-Location
}
