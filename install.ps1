# Build a verified Siderite distribution in a new installation directory.
param([string]$Prefix = "$env:LOCALAPPDATA\SideriteServer")
$ErrorActionPreference = 'Stop'
$bin = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath((Join-Path $Prefix 'bin'))
Push-Location -LiteralPath $PSScriptRoot
try {
    cargo run --locked -- install $bin
    if ($LASTEXITCODE -ne 0) {
        throw "Siderite build failed (cargo exit $LASTEXITCODE). The existing installation is unchanged."
    }
    Write-Host "Installed Siderite in $bin"
    Write-Host 'Follow README.md to prepare Minecraft 26.4.1 and start the server.'
} finally {
    Pop-Location
}
