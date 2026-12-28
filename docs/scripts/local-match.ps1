# Dwa okna jednej lokalnej gry. Z -Capture oba okna pozostaja ukryte.
# -Devices ustawia trzy bombowce i mysliwiec w fazie aktywacji.
# -Buoys oddaje sterowanie przed rozstawieniem dwoch boi i trzech statkow.
# -RazorCrest wybiera zakryta karte przy rozstawianiu i czeka na decyzje o jej odkryciu.
# -Docking zaczyna od Ghosta z zadokowanym promem w fazie System.
# -Commandos zaczyna od ruchu oddzialu na poczatku aktywacji.
# -Remotes ustawia sonde, roj i trzy statki w fazie systemowej.
# -Detonations zaczyna od wyboru kolejnosci dwoch detonatorow i Blazer Bomb.
# -Obstacles dodaje wybor z obu list XWS, rzut i rozstawienie szesciu przeszkod.
# -FromSetup importuje obie listy ze zwyklymi zasadami i oddaje graczom rozstawienie.
# -Chat sprawdza rozmowe i dwie maty hosta przy roznych ustawieniach graczy.
# -ArcPreview sprawdza podglad luku, anulowanie i przelaczenie na Dorsal Turret.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '../../target/debug/icewing.exe'),
    [string]$Pack = (Join-Path $PSScriptRoot '../../pack'),
    [string]$SessionRoot = (Join-Path $PSScriptRoot '../../scratch/training'),
    [switch]$Capture,
    [switch]$FromSetup,
    [switch]$Chat,
    [switch]$ArcPreview,
    [switch]$Obstacles,
    [switch]$Devices,
    [switch]$Buoys,
    [switch]$Remotes,
    [switch]$RazorCrest,
    [switch]$Docking,
    [switch]$Commandos,
    [switch]$Detonations
)
$ErrorActionPreference = 'Stop'
if (([int]$ArcPreview.IsPresent + [int]$Chat.IsPresent + [int]$FromSetup.IsPresent + [int]$RazorCrest.IsPresent + [int]$Docking.IsPresent + [int]$Commandos.IsPresent + [int]$Buoys.IsPresent + [int]$Remotes.IsPresent + [int]$Devices.IsPresent + [int]$Obstacles.IsPresent + [int]$Detonations.IsPresent) -gt 1) {
    throw 'Choose only one of -ArcPreview, -Chat, -FromSetup, -RazorCrest, -Docking, -Commandos, -Buoys, -Remotes, -Devices, -Obstacles and -Detonations.'
}
$app = (Resolve-Path -LiteralPath $Exe).Path
$packDir = (Resolve-Path -LiteralPath $Pack).Path
$run = Join-Path $SessionRoot ((Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0,8))
$run = (New-Item -ItemType Directory -Path $run).FullName
$ticketFile = Join-Path $run 'ticket.txt'
Write-Output "ICE-Wing   $run"
$players = @{}
$scenario = if ($RazorCrest) { 'training-razor' } elseif ($Docking) { 'training-docking' } elseif ($Commandos) { 'training-commandos' } elseif ($Buoys) { 'training-buoys' } elseif ($Remotes) { 'training-remotes' } elseif ($Detonations) { 'training-detonations' } elseif ($Devices) { 'training-devices' } elseif ($Obstacles) { 'training-obstacles' } else { 'training' }
$seq = if ($RazorCrest) { 7 } elseif ($Docking) { 6 } elseif ($Commandos) { 7 } elseif ($Buoys) { 14 } elseif ($Remotes) { 21 } elseif ($Detonations) { 18 } elseif ($Devices) { 12 } elseif ($Obstacles) { 24 } else { 13 }
if ($FromSetup) {
    $scenario = 'training-live'
    $seq = 5
} elseif ($Chat) {
    $scenario = 'training-chat'
    $seq = 8
} elseif ($ArcPreview) {
    $scenario = 'uip-arc'
    $seq = 6
}
foreach ($role in 'host','guest') {
    $scriptFile = Join-Path $PSScriptRoot "$scenario-$role.ron"
    $dir = Join-Path $run $role
    $options = @('--offline','--no-relay','--bind','127.0.0.1:0','--pack',('"{0}"' -f $packDir),
                 '--data-dir',('"{0}"' -f $dir),'--script',('"{0}"' -f $scriptFile))
    $nickname = if ($role -eq 'host') { 'Aurora' } else { 'Zenith' }
    $options += @('--name',$nickname)
    if ($role -eq 'host') {
        $options += @('--host','--ticket-file',('"{0}"' -f $ticketFile))
    } else {
        $deadline = (Get-Date).AddSeconds(50)
        do {
            if ($players.host.HasExited -or (Get-Date) -gt $deadline) {
                throw "No ticket. See $run\host.err"
            }
            Start-Sleep -Milliseconds 150
            $ticket = Get-Content -Raw -LiteralPath $ticketFile -ErrorAction SilentlyContinue
        } until ($ticket)
        $options += @('--join',$ticket.Trim())
    }
    $launch = @{
        FilePath = $app
        WorkingDirectory = (Split-Path -Parent $app)
        PassThru = $true
        RedirectStandardOutput = "$dir.log"
        RedirectStandardError = "$dir.err"
    }
    if ($Capture) {
        # CapturePlugin czeka tez na koniec skryptu, grafiki i animacje.
        # Gosc potwierdza ostatni wpis jeszcze przy aktywnym hoscie.
        # Obie strony musza zdazyc z PrintHash takze przy kompilacji grafiki.
        # W -Chat oba skrypty czekaja po PrintHash. Zrzucamy oba stoly
        # od razu po skryptach, dopoki obaj gracze sa polaczeni.
        $frame = if ($Chat -or $ArcPreview) { '90' } elseif ($role -eq 'host') { '1200' } else { '1400' }
        $options += @('--size','1280x720','--exit-after',$frame,'--screenshot',('"{0}.png"' -f $dir))
        $launch.WindowStyle = 'Hidden'
    } else {
        $options += '--live'
    }
    $players[$role] = Start-Process @launch -ArgumentList $options
}
if ($Capture) {
    try {
        $expected = $null
        $cli = Join-Path (Split-Path -Parent $app) 'icewing-cli.exe'
        foreach ($role in 'host','guest') {
            $p = $players[$role]
            if (!$p.WaitForExit(120000) -or $p.ExitCode -ne 0) { throw "See $run\$role.err" }
            $p.WaitForExit()
            $line = Get-Content -LiteralPath "$run\$role.log" | Where-Object { $_ -match '^seq=' } | Select-Object -Last 1
            if (!$line -or $line -notmatch ('^seq=' + $seq + ' hash=[0-9a-f]{64}$') -or ($expected -and $expected -ne $line)) {
                throw "Check $run\$role.log ($line)"
            }
            $expected = $line
            Write-Output "$role $line"
            if (Test-Path -LiteralPath $cli -PathType Leaf) {
                $saves = @(Get-ChildItem -LiteralPath "$run/$role/saves" -File -Filter '*.icesave')
                if ($saves.Count -ne 1) { throw "Expected one save for $role in $run" }
                $hash = & $cli hash $saves[0].FullName
                if ($LASTEXITCODE -ne 0 -or $line -cne "seq=$seq hash=$hash") {
                    throw "Replay mismatch for $role in $run ($hash)"
                }
                Write-Output "$role replay OK"
            }
        }
    } finally {
        # Dotyczy tylko procesow automatycznej proby uruchomionych wyzej.
        foreach ($player in $players.Values) {
            if (!$player.HasExited) { $player.Kill(); $player.WaitForExit() }
        }
    }
}
