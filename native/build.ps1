param([Parameter(ValueFromRemainingArguments = $true)][string[]]$CargoArgs)

$ErrorActionPreference = 'Stop'
$previous = @{}
foreach ($name in 'CARGO_HOME', 'RUSTUP_HOME', 'PATH', 'CARGO_TARGET_DIR', 'CARGO_HTTP_MULTIPLEXING') {
    $previous[$name] = [Environment]::GetEnvironmentVariable($name)
}

Push-Location -LiteralPath $PSScriptRoot
try {
    $base = "$env:LOCALAPPDATA\KiZplayer\build"
    if (Test-Path -LiteralPath "$base\cargo\bin\cargo.exe") {
        $env:CARGO_HOME = "$base\cargo"
        $env:RUSTUP_HOME = "$base\rustup"
        $env:PATH = "$env:CARGO_HOME\bin;$env:PATH"
    }
    $env:CARGO_TARGET_DIR = "$base\target"
    $env:CARGO_HTTP_MULTIPLEXING = 'false'
    if (!$CargoArgs) { $CargoArgs = @('build', '--locked', '--release') }
    & cargo.exe @CargoArgs
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    if ($CargoArgs[0] -eq 'build' -and $CargoArgs -contains '--release') {
        Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\kizplayer.exe" -Destination '..\KiZPlayer-NEO.exe' -Force
    }
} finally {
    Pop-Location
    foreach ($name in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previous[$name])
    }
}
