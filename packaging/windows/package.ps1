# Zips the release exe. Usage: package.ps1 <exe> <output zip>
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Zip)
$ErrorActionPreference = "Stop"
$stage = Join-Path ([System.IO.Path]::GetTempPath()) ("s3c-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $stage | Out-Null
Copy-Item $Exe (Join-Path $stage "S3 Commander.exe")
if (Test-Path $Zip) { Remove-Item $Zip }
Compress-Archive -Path (Join-Path $stage "S3 Commander.exe") -DestinationPath $Zip
Remove-Item -Recurse -Force $stage
