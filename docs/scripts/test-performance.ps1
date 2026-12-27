# Porównanie tej samej sceny na wybranym układzie graficznym.
# Uruchamiaj po zakończeniu kompilacji oraz innych testów GUI.
param(
    [string]$Bin = (Join-Path $PSScriptRoot '../../target/debug'),
    [string]$Pack = (Join-Path $PSScriptRoot '../../pack'),
    [string]$OutputRoot = (Join-Path $PSScriptRoot '../../scratch/performance'),
    [string]$Adapter = 'AMD Radeon(TM) Graphics',
    [string]$Size = '1920x1080',
    [ValidateSet('low','medium')][string[]]$Preset = @('low','medium'),
    [ValidateSet('close','wide')][string[]]$View = @('close','wide'),
    [ValidateRange(1,10)][int]$Samples = 3
)
$ErrorActionPreference = 'Stop'
$app = (Resolve-Path -LiteralPath (Join-Path $Bin 'icewing.exe')).Path
$data = (Resolve-Path -LiteralPath $Pack).Path
$out = (New-Item -ItemType Directory -Path (Join-Path $OutputRoot ((Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0,8)))).FullName
Write-Output "ICE-Wing   $out"
$fixtures = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/icewing-core/tests/fixtures/xws')).Path.Replace('\','/')
$old = @($env:WGPU_ADAPTER_NAME, $env:ICEWING_BENCH, $env:RUST_LOG)
try {
    $env:WGPU_ADAPTER_NAME = $Adapter
    $env:ICEWING_BENCH = '1'
    $env:RUST_LOG = 'warn,icewing::scene=info,bevy_render::renderer=info'
    $rows = foreach ($camera in $View) {
        $base = Get-Content -Raw -Encoding utf8 -LiteralPath (Join-Path $PSScriptRoot "ui-scene-$camera.ron")
        if ($base -notmatch 'distance: ([0-9.]+)') {throw 'No camera distance'}
        $distance = $Matches[1]
        foreach ($quality in $Preset) {
            $dir = Join-Path $out "$quality-$camera"
            $source = $base.Replace('../../crates/icewing-core/tests/fixtures/xws',$fixtures).Replace('Setting("graphics.preset", "high")',('Setting("graphics.preset", "'+$quality+'")'))
            [IO.File]::WriteAllText("$dir.ron",$source,[Text.UTF8Encoding]::new($false))
            $options = @('--offline','--no-relay','--bind','127.0.0.1:0','--size',$Size,
                '--data-dir',('"{0}"' -f $dir),'--pack',('"{0}"' -f $data),
                '--script',('"{0}.ron"' -f $dir),'--exit-after',[string](310+300*$Samples),
                '--screenshot',('"{0}.png"' -f $dir))
            $proc = Start-Process -FilePath $app -ArgumentList $options -WindowStyle Hidden -PassThru -RedirectStandardOutput "$dir.log" -RedirectStandardError "$dir.err"
            if (!$proc.WaitForExit(240000)) {
                $proc.Kill()
                $proc.WaitForExit()
                throw "Timeout for $dir"
            }
            $proc.WaitForExit()
            if ($proc.ExitCode -ne 0) {throw "See $dir.err"}
            $log = Get-Content -Encoding utf8 -LiteralPath "$dir.log","$dir.err"
            if (!($log | Select-String 'AdapterInfo' | Select-String -SimpleMatch $Adapter)) {throw "Requested adapter not confirmed in $dir"}
            if (!($log | Select-String '^seq=\d+ hash=') -or !(Test-Path -LiteralPath "$dir.png")) {throw "Missing scene in $dir"}
            $times = @($log | Select-String 'bench: .*Gfx')
            if ($times.Count -lt $Samples) {throw "Missing measurement in $dir"}
            $n = 0
            foreach ($line in ($times | Select-Object -First $Samples)) {
                $medium = ($quality -eq 'medium').ToString().ToLowerInvariant()
                if ($line.Line -notmatch "high: false, medium: $medium, potato: false") {throw "Wrong preset for $dir"}
                if ($line.Line -notmatch '([0-9.]+) ms \(\d+ FPS\).*?([0-9.]+) ms') {throw "Cannot parse $line"}
                $mean = [double]::Parse($Matches[1],[cultureinfo]::InvariantCulture)
                $worst = [double]::Parse($Matches[2],[cultureinfo]::InvariantCulture)
                $n++
                [PSCustomObject]@{Adapter=$Adapter;Size=$Size;Preset=$quality;Camera=$camera;Distance=$distance;Sample=$n;AverageMs=$mean;FPS=[Math]::Round(1000/$mean,1);MaxMs=$worst}
            }
        }
    }
    $rows | Export-Csv -NoTypeInformation -Encoding utf8 -LiteralPath (Join-Path $out 'samples.csv')
    $rows | Format-Table Preset,Camera,Distance,Sample,AverageMs,FPS,MaxMs
} finally {
    $env:WGPU_ADAPTER_NAME,$env:ICEWING_BENCH,$env:RUST_LOG = $old
}
