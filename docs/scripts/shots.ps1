# Zrzuty skryptu w dwoch rozmiarach (1280x720 i 2560x1440 = skala 150% w aplikacji).
# Uzycie (z korzenia repo lub worktree):
#   docs\scripts\shots.ps1 -Script docs\scripts\uip-base.ron -Name base [-Frames 200] [-Exe <icewing.exe>]
# Wynik: scratch\uip\<Name>-<rozmiar>.png (+ .log); wypisuje kody wyjscia.
param(
    [Parameter(Mandatory = $true)][string]$Script,
    [Parameter(Mandatory = $true)][ValidatePattern('^[A-Za-z0-9_-]+$')][string]$Name,
    [int]$Frames = 200,
    [string]$Exe = "target\debug\icewing.exe",
    [string]$Pack = "pack"
)
$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Set-Location $root
$out = Join-Path $root "scratch\uip"
New-Item -ItemType Directory -Force $out | Out-Null
$fail = 0
foreach ($size in "1280x720", "2560x1440") {
    $dd = Join-Path $out ("dd-$Name-$size-" + [guid]::NewGuid().ToString('N'))
    $png = Join-Path $out "$Name-$size.png"
    $log = Join-Path $out "$Name-$size.log"
    $p = Start-Process -FilePath $Exe -NoNewWindow -Wait -PassThru `
        -RedirectStandardOutput $log -RedirectStandardError "$log.err" `
        -ArgumentList @("--offline", "--data-dir", $dd, "--pack", $Pack, "--script", $Script,
            "--screenshot", $png, "--exit-after", $Frames, "--size", $size)
    "$Name $size exit=$($p.ExitCode) -> $png"
    if ($p.ExitCode -ne 0) { $fail = 1 }
}
exit $fail
