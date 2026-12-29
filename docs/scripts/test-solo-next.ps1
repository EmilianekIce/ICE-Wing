# From the repository root, run ./docs/scripts/test-solo-next.ps1 -Pack pack
param(
    [string]$Exe = 'target\debug\icewing.exe',
    [string]$Pack = 'pack'
)
$ErrorActionPreference = 'Stop'
$out = Join-Path (Resolve-Path .).Path ('scratch\solo-next-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $out | Out-Null

function Invoke-SoloNextStage([string]$Name, [string]$Save) {
    $script = Join-Path $PSScriptRoot "$Name.ron"
    $log = Join-Path $out "$Name.log"
    $parameters = @('--offline', '--no-relay', '--data-dir', "$out\profile", '--pack', $Pack,
        '--script', $script, '--screenshot', "$out\$Name.png", '--exit-after', '75', '--size', '1280x720')
    if ($Save) { $parameters += @('--load', $Save) }
    $quoted = $parameters | ForEach-Object { '"' + $_ + '"' }
    $process = Start-Process -FilePath $Exe -WindowStyle Hidden -PassThru -ArgumentList $quoted `
        -RedirectStandardOutput $log -RedirectStandardError "$log.err"
    if (!$process.WaitForExit(90000)) {
        $process.Kill()
        throw "Timed out in $Name. See $log.err"
    }
    $process.WaitForExit()
    if ($process.ExitCode -ne 0) { throw "$Name failed. See $log.err" }
}

# Scripted guest and local AI are distinct. Resume only this test's new
# squad exchange as a solo match. No concealed dials or rolls exist yet.
Invoke-SoloNextStage 'ui-solo-next-setup'
$source = @(Get-ChildItem "$out\profile\saves\host-*.icesave")
if ($source.Count -ne 1) { throw "Expected one test save in $out" }
$copy = Join-Path $out 'host-ai-cadet-empire-test.icesave'
Copy-Item -LiteralPath $source[0].FullName -Destination $copy
Invoke-SoloNextStage 'ui-solo-next' $copy

# Five PrintHash checkpoints followed by the application's exit hash.
$states = @(Get-Content "$out\ui-solo-next.log" | Where-Object { $_ -match '^seq=\d+ hash=' })
$seq = ($states -replace '^seq=(\d+) .*', '$1') -join ','
if ($seq -ne '11,11,11,12,13,13' -or $states[0] -ne $states[1] -or $states[1] -ne $states[2] `
        -or $states[4] -ne $states[5]) {
    throw "Unexpected bot steps or hash changes ($seq). See $out"
}
"PASS $seq  $out\ui-solo-next.png"
