$ErrorActionPreference='Stop'
$root=(Resolve-Path .lab).Path
$env:KICAD_CONFIG_HOME=Join-Path $root 'settings'
$cfg=Join-Path $env:KICAD_CONFIG_HOME '10.0'
$install=Join-Path $env:LOCALAPPDATA 'Programs\KiCad\10.0'
New-Item -ItemType Directory -Path $cfg -Force | Out-Null
Copy-Item "$install\share\kicad\template\*-lib-table" $cfg
$json=Get-Content "$env:APPDATA\kicad\10.0\kicad_common.json" -Raw | ConvertFrom-Json
$json.api.enable_server=$true
$json | ConvertTo-Json -Depth 80 | Set-Content "$cfg\kicad_common.json" -Encoding ascii
if (Test-Path "$root\editor") { throw 'Use a fresh workspace for the editor copy' }
Copy-Item "$root\source" "$root\editor" -Recurse
Start-Process -FilePath "$install\bin\pcbnew.exe" -ArgumentList ('"'+$root+'\editor\tinytapeout-demo.kicad_pcb"') -WindowStyle Hidden -PassThru | Select-Object Id
