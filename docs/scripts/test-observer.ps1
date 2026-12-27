# Lokalna próba po cargo build -p icewing-app. Podaj gotową partię z kilkoma akcjami.
# ./docs/scripts/test-observer.ps1 -Save 'scratch/mecz/host.icesave' -Pack 'pack'
# Używamy tylko powtórki, bez sesji graczy, OBS i połączeń z usługami.
param(
    [Parameter(Mandatory = $true)][string]$Save,
    [string]$Pack = (Join-Path $PSScriptRoot '../../pack'),
    [string]$Exe = (Join-Path $PSScriptRoot '../../target/debug/icewing.exe'),
    [ValidateSet('1280x720', '1920x1080', '2560x1440')][string]$Size = '1280x720',
    [string]$OutputRoot = (Join-Path $PSScriptRoot '../../scratch/observer-check')
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$app = (Resolve-Path -LiteralPath $Exe).Path
$archive = (Resolve-Path -LiteralPath $Save).Path
$data = (Resolve-Path -LiteralPath $Pack).Path
$dir = Join-Path $OutputRoot ([guid]::NewGuid().ToString('N'))
$dir = (New-Item -ItemType Directory -Path $dir).FullName
Write-Output "ICE-Wing Observer   $dir"

function Assert-ObserverMat([string]$Path) {
    # Poprzednio egui rysowało komplet etykiet na jednolitym tle zamiast stołu.
    # Sprawdzamy szczegóły w 64 częściach maty, z pominięciem pasów HUD.
    # Test nie wymaga konkretnych kolorów, pozycji statków ani zgodności piksel w piksel.
    $image = [System.Drawing.Bitmap]::new($Path)
    try {
        if ("$($image.Width)x$($image.Height)" -ne $Size) { throw "Zły rozmiar obrazu $Path" }
        $side = $image.Height * 0.70
        $left = 0.5 * ($image.Width - $side)
        $top = $image.Height * 0.472 - $side * 0.5
        $tiles = 0
        for ($row = 0; $row -lt 8; $row++) {
            for ($col = 0; $col -lt 8; $col++) {
                $colors = [System.Collections.Generic.HashSet[int]]::new()
                for ($i = 0; $i -lt 25; $i++) {
                    $x = [int]($left + ($col * 5 + $i % 5 + 0.5) * $side / 40)
                    $y = [int]($top + ($row * 5 + [Math]::Floor($i / 5) + 0.5) * $side / 40)
                    [void]$colors.Add($image.GetPixel($x, $y).ToArgb())
                }
                if ($colors.Count -ge 8) { $tiles++ }
            }
        }
        if ($tiles -lt 48) { throw "Brak tekstury stołu lub zasłonięty kadr ($tiles/64) w $Path" }
        Write-Output "$([IO.Path]::GetFileName($Path))   $tiles/64"
    } finally {
        $image.Dispose()
    }
}

function Test-ObserverFrame([string]$Frame) {
    $env:ICEWING_OBSERVER_FRAME = if ($Frame -eq 'last') { $null } else { $Frame }
    $out = Join-Path $dir $Frame
    $options = @('--observe-save', ('"{0}"' -f $archive), '--offline',
        '--pack', ('"{0}"' -f $data), '--data-dir', ('"{0}-profile"' -f $out),
        '--size', $Size, '--screenshot', ('"{0}.png"' -f $out), '--exit-after', '40')
    $proc = Start-Process -FilePath $app -ArgumentList $options -PassThru -WindowStyle Hidden `
        -RedirectStandardOutput "$out.log" -RedirectStandardError "$out.err"
    if (!$proc.WaitForExit(90000)) {
        $proc.Kill()
        $proc.WaitForExit()
        throw "Przekroczony czas, sprawdź $out.err"
    }
    $proc.WaitForExit()
    if ($proc.ExitCode -ne 0 -or !(Test-Path -LiteralPath "$out.png")) {
        throw "Błąd obserwatora, sprawdź $out.err"
    }
    Assert-ObserverMat "$out.png"
}

$originalFrame = $env:ICEWING_OBSERVER_FRAME
try {
    Test-ObserverFrame 'last'
    # Dobieramy klatki z jawnego indeksu zdarzeń tego zapisu. Próba obejmuje
    # również pierwsze wystawienie celu i rozstawienie przeszkód, jeśli są w partii.
    $events = @(foreach ($line in Get-Content -LiteralPath "$dir/last.log") {
        if ($line -match '^observer (\d+) (\w+) ') {
            [pscustomobject]@{ Frame = [int]$Matches[1]; Kind = $Matches[2] }
        }
    })
    if ($events.Count -lt 2) { throw 'Wybierz zapis z przynajmniej dwoma publicznymi zdarzeniami.' }
    $frames = @(0, $events[0].Frame)
    $frames += $events | Where-Object Kind -eq 'Setup' | Select-Object -Last 1 -ExpandProperty Frame
    foreach ($kind in 'Move', 'Attack', 'Damage') {
        $frames += $events | Where-Object Kind -eq $kind | Select-Object -First 1 -ExpandProperty Frame
    }
    foreach ($frame in ($frames | Sort-Object -Unique)) {
        if ($null -ne $frame) { Test-ObserverFrame $frame }
    }
} finally {
    $env:ICEWING_OBSERVER_FRAME = $originalFrame
}
