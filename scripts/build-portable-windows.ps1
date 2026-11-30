param(
    [Parameter(Mandatory = $true)][string]$PayloadDirectory,
    [Parameter(Mandatory = $true)][string]$Output
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.IO.Compression
$payload = (Resolve-Path $PayloadDirectory).Path
$outputPath = [IO.Path]::GetFullPath($Output)
$temporary = Join-Path ([IO.Path]::GetTempPath()) ('meeting-portable-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $temporary | Out-Null
try {
    $required = @(
        'live-meeting-notes.exe', 'runtime/node.exe', 'runtime/main.cjs',
        'runtime/native/meeting-speech-worker.exe',
        'models/nemotron-speech-streaming-en-0.6b/encoder.int8.onnx',
        'models/nemotron-speech-streaming-en-0.6b/decoder.int8.onnx',
        'models/nemotron-speech-streaming-en-0.6b/joiner.int8.onnx',
        'models/nemotron-speech-streaming-en-0.6b/tokens.txt', 'webview2/msedgewebview2.exe'
    )
    foreach ($name in $required) { if (!(Test-Path (Join-Path $payload $name))) { throw "Missing portable runtime file: $name" } }
    $worker = [IO.File]::ReadAllBytes((Join-Path $payload 'runtime/native/meeting-speech-worker.exe'))
    if ($worker.Length -lt 2 -or $worker[0] -ne 0x4d -or $worker[1] -ne 0x5a) { throw 'Portable native speech worker is not a Windows executable.' }
    $archive = Join-Path $temporary 'payload.zip'
    $zip = [IO.Compression.ZipFile]::Open($archive, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in Get-ChildItem $payload -File -Recurse -Force) {
            $name = $file.FullName.Substring($payload.Length + 1).Replace('\', '/')
            if ($name -match '(^|/)([.]env([.].*)?|settings[.]json|credentials[^/]*[.]json|auth[^/]*[.]json)$') { continue }
            if ($name -match '(^|/)(python|ffmpeg|torch)(/|$)') { throw "Obsolete speech runtime file in payload: $name" }
            if ($name -match '(^|/)(__pycache__|[.]locks)/') { continue }
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file.FullName, $name, [IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
    } finally { $zip.Dispose() }
    $hash = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    $source = Join-Path $temporary 'PortableLauncher.cs'
    $template = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'PortableLauncher.cs'))
    [IO.File]::WriteAllText($source, $template.Replace('__PAYLOAD_HASH__', $hash))
    New-Item -ItemType Directory ([IO.Path]::GetDirectoryName($outputPath)) -Force | Out-Null
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    $icon = Join-Path $PSScriptRoot '../src-tauri/icons/icon.ico'
    & $compiler /nologo /target:winexe /platform:x64 /optimize+ "/out:$outputPath" "/win32icon:$icon" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll "/resource:$archive,payload.zip" $source
    if ($LASTEXITCODE -ne 0) { throw 'Portable launcher compilation failed.' }
    $checksum = (Get-FileHash $outputPath -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText($outputPath + '.sha256', $checksum + '  ' + [IO.Path]::GetFileName($outputPath) + "`n")
    Write-Output "Built $outputPath"
} finally { Remove-Item $temporary -Recurse -Force }
