# Uruchom po cargo build -p icewing-cli. Każda próba ma własne profile i zapisy.
param(
    [ValidateSet('e10b', 'e10c', 'e10c2', 'p133', 'mission', 'obstacles', 'devices')]
    [string]$Scenario = 'e10c2',
    [string]$Exe = 'target/debug/icewing-cli.exe'
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
Push-Location $root
try {
    $cli = (Resolve-Path -LiteralPath $Exe).Path
    $dir = 'scratch/session-' + [guid]::NewGuid().ToString('N')
    New-Item -ItemType Directory -Path $dir | Out-Null
    Write-Output "Katalog próby $dir"
    $common = @('--offline', '--no-pack', '--no-relay', '--bind', '127.0.0.1:0', '--timeout', '40')
    $peers = @{}
    foreach ($role in 'host', 'guest') {
        $options = if ($role -eq 'host') {
            @('host', '--ticket-file', "$dir/ticket.txt")
        } else {
            $deadline = (Get-Date).AddSeconds(20)
            do {
                if ($peers.host.HasExited -or (Get-Date) -gt $deadline) {
                    throw "Brak ticketu. Sprawdź $dir/host.err"
                }
                Start-Sleep -Milliseconds 100
                $ticket = Get-Content -Raw -LiteralPath "$dir/ticket.txt" -ErrorAction SilentlyContinue
            } until ($ticket)
            @('join', $ticket.Trim())
        }
        $options += $common + @('--script', "docs/scripts/$Scenario-cli-$role.ron",
            '--save', "$dir/$role.icesave", '--data-dir', "$dir/$role-data")
        $peers[$role] = Start-Process -FilePath $cli -ArgumentList $options -PassThru -WindowStyle Hidden `
            -RedirectStandardOutput "$dir/$role.log" -RedirectStandardError "$dir/$role.err"
    }
    # Dwa ataki w p133. W każdym obie strony zamykają okno przed neutralizacją.
    $seq = @{ e10b = 12; e10c = 37; e10c2 = 23; p133 = 48; mission = 13; obstacles = 18; devices = 19 }[$Scenario]
    $expected = $null
    foreach ($role in 'host', 'guest') {
        $proc = $peers[$role]
        if (!$proc.WaitForExit(50000) -or $proc.ExitCode -ne 0) {
            throw "Błąd procesu $role. Sprawdź $dir/$role.err"
        }
        $proc.WaitForExit()
        $line = Get-Content -LiteralPath "$dir/$role.log" -Tail 1
        if ($line -notmatch "^seq=$seq hash=([0-9a-f]{64})$") {
            throw "Nieoczekiwany wynik $role ($line)"
        }
        $hash = $Matches[1]
        $replay = & $cli hash "$dir/$role.icesave"
        if ($LASTEXITCODE -ne 0 -or $replay -ne $hash -or ($expected -and $expected -ne $hash)) {
            throw "Rozbieżność stanu lub zapisu $role"
        }
        $expected = $hash
    }
    Write-Output "Host, gość i oba zapisy zgodne. $line"
} finally {
    Pop-Location
}
