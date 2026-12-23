# Builds target\installer\Snapz-<version>-Setup.exe. Needs Rust and Inno Setup 6
# (winget install JRSoftware.InnoSetup).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 not found. Install it with: winget install JRSoftware.InnoSetup' }
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value

# No Visual C++ runtime needed on the user's PC, and no paths of the build machine in the exe.
$flags = '-Ctarget-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$root=snapz"
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location $root
try {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
    cargo build --release --locked --target-dir "$root\target"
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    & $iscc /Qp "/DAppVersion=$version" "$PSScriptRoot\snapz.iss"
    if ($LASTEXITCODE) { throw 'Inno Setup failed' }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    Pop-Location
}
Get-Item "$root\target\installer\Snapz-$version-Setup.exe"
