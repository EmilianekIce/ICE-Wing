# Uruchom po cargo build -p icewing-app -p icewing-cli.
# Kazdy skrypt korzysta z nowego profilu. Sprawdzamy tez replay bez paczki.
param(
    [string]$Bin = (Join-Path $PSScriptRoot '../../target/debug'),
    [string]$Pack = (Join-Path $PSScriptRoot '../../pack'),
    [string]$OutputRoot = (Join-Path $PSScriptRoot '../../scratch/device-check'),
    [string]$Size = '1280x720',
    [string[]]$Only = @(),
    [switch]$RemotesOnly,
    [switch]$AllBot,
    [ValidateRange(1,10000)][int]$Frames = 1200
)
$ErrorActionPreference = 'Stop'
$app = (Resolve-Path -LiteralPath (Join-Path $Bin 'icewing.exe')).Path
$cli = (Resolve-Path -LiteralPath (Join-Path $Bin 'icewing-cli.exe')).Path
$data = (Resolve-Path -LiteralPath $Pack).Path
$out = Join-Path $OutputRoot ((Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0,8))
$out = (New-Item -ItemType Directory -Path $out).FullName
Write-Output "ICE-Wing   $out"
$cases = @(Get-ChildItem -LiteralPath $PSScriptRoot -File -Filter 'uip-device*.ron' | Sort-Object Name)
if ($AllBot -and $RemotesOnly) { throw 'Choose either -AllBot or -RemotesOnly' }
if ($AllBot -or ($Only.Count -gt 0 -and !$RemotesOnly)) {
    # Pomijamy sceny bez zapisu oraz pary host/guest wymagające osobnych procesów.
    $cases = @(Get-ChildItem -LiteralPath $PSScriptRoot -File -Filter 'uip-*.ron' | Where-Object {
        $source = (Get-Content -LiteralPath $_.FullName -Encoding utf8) -replace '//.*$', '' -join "`n"
        $source -match '\bbot\s*:\s*true\b' -and $source -match '\bPrintHash\b'
    } | Sort-Object Name)
    if (!$cases) { throw 'No bot scripts with PrintHash' }
} elseif ($RemotesOnly) {
    $cases = foreach ($name in 'buoy','probe','swarm','commandos') {
        Get-Item -LiteralPath (Join-Path $PSScriptRoot "uip-device-$name.ron")
    }
} else {
    if (!$cases) { throw 'No device scripts' }
    foreach ($name in 'uip-ability-ahsoka-hondo.ron','uip-ability-granted-card.ron','uip-ability-choice.ron','uip-docking.ron','uip-emergency.ron','uip-razor.ron','uip-razor-choice.ron') {
        $cases += Get-Item -LiteralPath (Join-Path $PSScriptRoot $name)
    }
}
if ($Only.Count -gt 0) {
    $cases = @($cases | Where-Object { $_.BaseName -in $Only })
    if ($cases.Count -ne $Only.Count) { throw 'Unknown or duplicate test case' }
}
foreach ($case in $cases) {
    $dir = Join-Path $out $case.BaseName
    $options = @('--offline','--no-relay','--bind','127.0.0.1:0','--size',$Size,
        '--data-dir',('"{0}"' -f $dir),'--pack',('"{0}"' -f $data),
        '--script',('"{0}"' -f $case.FullName),'--exit-after',[string]$Frames,
        '--screenshot',('"{0}.png"' -f $dir))
    $process = Start-Process -FilePath $app -ArgumentList $options -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput "$dir.log" -RedirectStandardError "$dir.err"
    if (!$process.WaitForExit(120000)) {
        $process.Kill()
        $process.WaitForExit()
        throw "Script timed out. Check $dir.log and $dir.err"
    }
    if ($process.ExitCode -ne 0) { throw "See $dir.err" }
    $process.WaitForExit()
    $line = Get-Content -LiteralPath "$dir.log" | Where-Object { $_ -match '^seq=' } | Select-Object -Last 1
    if ($line -notmatch '^seq=\d+ hash=([0-9a-f]{64})$') { throw "No final hash in $dir.log" }
    $expected = $Matches[1]
    $saves = @(Get-ChildItem -LiteralPath "$dir/saves" -File -Filter '*.icesave')
    if ($saves.Count -ne 1 -or !(Test-Path -LiteralPath "$dir.png")) { throw "Missing save or screenshot for $dir" }
    $hash = & $cli hash $saves[0].FullName
    if ($LASTEXITCODE -ne 0 -or $hash -cne $expected) { throw "Replay mismatch for $dir ($hash)" }
    Write-Output "$($case.Name) $line replay OK"
}
