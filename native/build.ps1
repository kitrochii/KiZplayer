param([Parameter(ValueFromRemainingArguments=$true)][string[]]$CargoArgs)
$ErrorActionPreference="Stop"
Set-Location $PSScriptRoot
$base="$env:LOCALAPPDATA\KiZplayer\build"
if(Test-Path "$base\cargo\bin\cargo.exe"){
    $env:CARGO_HOME="$base\cargo"
    $env:RUSTUP_HOME="$base\rustup"
    $env:PATH="$env:CARGO_HOME\bin;$env:PATH"
}
$env:CARGO_TARGET_DIR="$base\target"
$env:CARGO_HTTP_MULTIPLEXING="false"
if(!$CargoArgs){ $CargoArgs=@('build','--release') }
& cargo.exe @CargoArgs
if($LASTEXITCODE){exit $LASTEXITCODE}
if($CargoArgs[0] -eq 'build' -and $CargoArgs -contains '--release'){
    Copy-Item "$env:CARGO_TARGET_DIR\release\kizplayer.exe" "..\KiZplayer.exe" -Force
}
