param([Parameter(Mandatory = $true)][string]$Executable)
$ErrorActionPreference = 'Stop'
$executablePath = (Resolve-Path $Executable).Path
$start = New-Object Diagnostics.ProcessStartInfo
$start.FileName = $executablePath
$start.Arguments = '--verify-portable'
$start.UseShellExecute = $false
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$app = [Diagnostics.Process]::Start($start)
$output = $app.StandardOutput.ReadToEndAsync()
$errors = $app.StandardError.ReadToEndAsync()
if (!$app.WaitForExit(600000)) { $app.Kill(); throw 'Portable extraction timed out.' }
if ($app.ExitCode -ne 0) { throw ('Portable extraction failed: ' + $errors.Result) }
$directory = $output.Result.Trim()
if (!$directory -or !(Test-Path (Join-Path $directory '.complete'))) { throw 'Portable cache marker is missing.' }
$private = Get-ChildItem $directory -File -Recurse -Force | Where-Object { $_.Name -match '^[.]env([.]|$)' }
if ($private) { throw 'Public portable contains private API defaults.' }
$model = Join-Path $directory 'models/nemotron-speech-streaming-en-0.6b'
foreach ($file in @('encoder.int8.onnx', 'decoder.int8.onnx', 'joiner.int8.onnx', 'tokens.txt')) {
    if (!(Test-Path (Join-Path $model $file))) { throw "Portable model file is missing: $file" }
}
$env:MEETING_SPEECH_WORKER = Join-Path $directory 'runtime/native/meeting-speech-worker.exe'
$env:MEETING_MODEL_CACHE = $model
$env:MEETING_RUNTIME_DIR = Join-Path $directory 'runtime'
$temporary = Join-Path ([IO.Path]::GetTempPath()) ('meeting-portable-verify-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $temporary | Out-Null
$env:MEETING_DATA_DIR = Join-Path $temporary 'profile'
try {
    $sample = Join-Path $temporary 'jfk.wav'
    Invoke-WebRequest https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/samples/jfk.wav -OutFile $sample -UseBasicParsing
    & (Join-Path $directory 'runtime/node.exe') (Join-Path $PSScriptRoot 'native-smoke.cjs') $sample
    if ($LASTEXITCODE -ne 0) { throw 'Packaged native speech failed.' }
    $guiStart = New-Object Diagnostics.ProcessStartInfo
    $guiStart.FileName = $executablePath
    $guiStart.UseShellExecute = $false
    $guiStart.RedirectStandardOutput = $true
    $guiStart.RedirectStandardError = $true
    $guiStart.EnvironmentVariables['MEETING_DATA_DIR'] = $env:MEETING_DATA_DIR
    $launcher = [Diagnostics.Process]::Start($guiStart)
    $guiErrors = $launcher.StandardError.ReadToEndAsync()
    try {
        & (Join-Path $env:WINDIR 'System32/WindowsPowerShell/v1.0/powershell.exe') -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'verify-portable-ui.ps1') -LauncherProcessId $launcher.Id
        if ($LASTEXITCODE -ne 0) { throw 'Packaged GUI startup failed.' }
    } catch {
        Write-Output ('[portable-check] Launcher: ' + (@{exited=$launcher.HasExited;title=$launcher.MainWindowTitle;handle=$launcher.MainWindowHandle.ToInt64()} | ConvertTo-Json -Compress))
        foreach ($child in Get-CimInstance Win32_Process -Filter ("ParentProcessId = " + $launcher.Id)) {
            Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue | Select-Object ProcessName,MainWindowTitle,MainWindowHandle | ConvertTo-Json -Compress | Write-Output
        }
        throw
    } finally {
        foreach ($child in Get-CimInstance Win32_Process -Filter ("ParentProcessId = " + $launcher.Id)) {
            $process = Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue
            if ($process) { [void]$process.CloseMainWindow(); if (!$process.WaitForExit(15000)) { $process.Kill() } }
        }
        if (!$launcher.WaitForExit(15000)) { $launcher.Kill(); $launcher.WaitForExit() }
        if ($guiErrors.Result) { Write-Output ('[portable-check] ' + $guiErrors.Result) }
    }
    Write-Output ('Portable extraction and native speech passed: ' + $directory)
} finally { Remove-Item $temporary -Recurse -Force }
