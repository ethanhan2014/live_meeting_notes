param(
    [Parameter(Mandatory = $true)][string]$AppDirectory,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$app = (Resolve-Path $AppDirectory).Path
$destination = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path $destination) { throw 'Use an empty output directory for the portable runtime.' }
New-Item -ItemType Directory $destination | Out-Null
$downloads = Join-Path ([IO.Path]::GetTempPath()) ('meeting-runtime-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $downloads | Out-Null
function Download([string]$Url, [string]$Name, [string]$Hash) {
    $file = Join-Path $downloads $Name
    Invoke-WebRequest -Uri $Url -OutFile $file -UseBasicParsing
    if ((Get-FileHash $file -Algorithm SHA256).Hash.ToLowerInvariant() -ne $Hash) { throw "Download checksum failed: $Name" }
    return $file
}
try {
    Copy-Item (Join-Path $app 'live-meeting-notes.exe') $destination
    Copy-Item (Join-Path $app 'runtime') $destination -Recurse
    Copy-Item (Join-Path $app 'models') $destination -Recurse
    if (Test-Path (Join-Path $app 'WebView2Loader.dll')) { Copy-Item (Join-Path $app 'WebView2Loader.dll') $destination }
    $model = Join-Path $destination 'models/nemotron-speech-streaming-en-0.6b'
    foreach ($file in @('encoder.int8.onnx', 'decoder.int8.onnx', 'joiner.int8.onnx', 'tokens.txt')) {
        if (!(Test-Path (Join-Path $model $file))) { throw "Missing portable model file: $file" }
    }
    if (!(Test-Path (Join-Path $destination 'runtime/native/meeting-speech-worker.exe'))) { throw 'Missing portable native speech worker.' }
    $webviewCab = Download 'https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/4fe269a2-de5a-488b-b6a0-9d9a42d641b8/Microsoft.WebView2.FixedVersionRuntime.158.0.4370.45.x64.cab' 'webview2.cab' 'a7d41bc8b51f5594130113c8e218742a2762fbc74c4ee4c2a4e59b9ec172aff5'
    $webviewUnpacked = Join-Path $downloads 'webview2'
    New-Item -ItemType Directory $webviewUnpacked | Out-Null
    & (Join-Path $env:WINDIR 'System32/expand.exe') '-F:*' $webviewCab $webviewUnpacked | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Could not extract the fixed WebView2 runtime.' }
    Move-Item (Get-ChildItem $webviewUnpacked -Directory | Select-Object -First 1).FullName (Join-Path $destination 'webview2')
    $env:MEETING_SPEECH_WORKER = Join-Path $destination 'runtime/native/meeting-speech-worker.exe'
    $env:MEETING_MODEL_CACHE = $model
    $env:MEETING_RUNTIME_DIR = Join-Path $destination 'runtime'
    $sample = Join-Path $downloads 'jfk.wav'
    Invoke-WebRequest 'https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/samples/jfk.wav' -OutFile $sample -UseBasicParsing
    & (Join-Path $destination 'runtime/node.exe') (Join-Path $PSScriptRoot 'native-smoke.cjs') $sample
    if ($LASTEXITCODE -ne 0) { throw 'Bundled native speech verification failed.' }
    Write-Output "Prepared portable runtime: $destination"
} finally { Remove-Item $downloads -Recurse -Force }
