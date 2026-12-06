param(
    [string]$AppDir = (Join-Path $PSScriptRoot 'Tinglu'),
    [string]$ModelPath = (Join-Path $PSScriptRoot 'Tinglu/models/ggml-tiny-q5_1.bin')
)
$ErrorActionPreference = 'Stop'
$AppDir = (Resolve-Path -LiteralPath $AppDir).Path
$report = Join-Path $PSScriptRoot 'verification.txt'
$log = New-Object 'System.Collections.Generic.List[string]'
function Record([string]$line) { $log.Add($line); Write-Host $line }
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class TrayProbe {
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
    [StructLayout(LayoutKind.Sequential)] struct IconId { public uint size; public IntPtr hwnd; public uint id; public Guid guid; }
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int l,t,r,b; }
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref IconId id, out Rect rect);
    public static bool HasIcon(IntPtr hwnd) { var id = new IconId {size = (uint)Marshal.SizeOf(typeof(IconId)), hwnd=hwnd, id=1}; Rect rect; return Shell_NotifyIconGetRect(ref id,out rect)>=0; }
}
'@
$dir = Join-Path ([IO.Path]::GetTempPath()) ('tinglu-verify-' + [guid]::NewGuid())
$proc=$null
$worker=$null
$failed=$false
try {
    # Isolate the test instance from any active dictation session.
    Copy-Item -LiteralPath $AppDir -Destination $dir -Recurse
    $exe = Join-Path $dir 'Voice.exe'
    $proc = Start-Process $exe -WorkingDirectory $dir -PassThru
    $null=$proc.Handle
    $timeout=[Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 100
        $proc.Refresh()
        if ($proc.HasExited) { throw "GPUI host exited ($($proc.ExitCode))" }
        $hwnd = $proc.MainWindowHandle
    } until (($proc.MainWindowTitle -eq 'Voice' -and [TrayProbe]::HasIcon($hwnd)) -or $timeout.Elapsed.TotalSeconds -gt 15)
    if ($proc.MainWindowTitle -ne 'Voice' -or ![TrayProbe]::HasIcon($hwnd)) { throw 'GPUI main window or tray icon missing' }
    Record 'PASS GPUI window and Explorer tray icon'
    [void][TrayProbe]::PostMessage($hwnd,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    Start-Sleep -Milliseconds 350
    if ($proc.HasExited -or [TrayProbe]::IsWindowVisible($hwnd)) { throw 'WM_CLOSE did not leave a hidden running window' }
    $proc.Refresh(); $cpu=$proc.TotalProcessorTime
    Start-Sleep -Seconds 2
    $proc.Refresh()
    Record ('Tray idle working set {0:N1} MiB; CPU time over 2 s {1:N0} ms' -f ($proc.WorkingSet64 / 1MB),($proc.TotalProcessorTime-$cpu).TotalMilliseconds)
    [void][TrayProbe]::PostMessage($hwnd,0x8001,[IntPtr]1,[IntPtr]0x202)
    Start-Sleep -Milliseconds 350
    if (![TrayProbe]::IsWindowVisible($hwnd)) { throw 'Tray click did not restore window' }
    [void][TrayProbe]::PostMessage($hwnd,0x111,[IntPtr]3,[IntPtr]::Zero)
    if (!$proc.WaitForExit(5000) -or $proc.ExitCode -ne 0) { throw 'Tray exit failed' }
    Record 'PASS close-to-tray, restore original window, exit'
    $model = Join-Path $dir 'verify-model.bin'
    Copy-Item -LiteralPath $ModelPath -Destination $model
    if ((Get-FileHash $model).Hash -ne '818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7') { throw 'Model checksum mismatch' }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'verify\jfk.wav') -Destination (Join-Path $dir 'input.wav')
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $worker=Start-Process (Join-Path $dir 'engine\whisper-cli.exe') -WorkingDirectory $dir -WindowStyle Hidden -ArgumentList '-m verify-model.bin -f input.wav -of result -l en -t 4 -ng -nt -otxt -bs 1 -bo 1' -PassThru
    $null=$worker.Handle
    if (!$worker.WaitForExit(180000) -or $worker.ExitCode -ne 0) { throw 'Local recognizer failed' }
    $text=[IO.File]::ReadAllText((Join-Path $dir 'result.txt')).Trim()
    if ($text -notmatch 'country' -or $text -notmatch 'ask') { throw "Unexpected transcript: $text" }
    Record ("PASS local WAV ({0:N2} s): {1}" -f $clock.Elapsed.TotalSeconds,$text)
    Record 'PASS'
} catch {
    $failed=$true; Record ("FAIL " + $_.Exception.Message)
} finally {
    foreach ($p in @($proc,$worker)) { if($null -ne $p -and !$p.HasExited){$p.Kill();$p.WaitForExit()} }
    $log | Set-Content -LiteralPath $report -Encoding UTF8
    if (Test-Path -LiteralPath $dir) {Remove-Item -LiteralPath $dir -Recurse -Force}
}
if ($failed) {exit 1}
