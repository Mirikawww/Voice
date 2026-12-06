# Build the native host and assemble the Windows installer from this checkout.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    # Stage the Whisper CPU binaries from the official Windows x64 release.
    $whisperFiles = @{
        'ggml-base.dll' = '3EEFA9A256A7EF4774EC07D553CCECB771498A92000D0DB7AB3443D79B795E86'
        'ggml-cpu.dll' = '91240F9A352783312430E3B5D816621675AFD2DFB9DF28161BEA235C4B7F1CE3'
        'ggml.dll' = '4F681CCA3014879E623B9B44F69B0864A9DDD530C32CE05C106105F4EEC0897A'
        'whisper-cli.exe' = 'DC1648751878E91ACB5CFAA69BD85CFF64EDE44497A108844AD9D4F106CB14E8'
        'whisper.dll' = '4155EDB6868810B56423CB0089FEE85F4E8739FB86053B269F4E7C6350EC61FF'
    }
    $engine = Join-Path $PSScriptRoot 'Tinglu/engine'
    $null = New-Item -ItemType Directory -Force -Path $engine
    $missingWhisper = @($whisperFiles.Keys | Where-Object {
        $path = Join-Path $engine $_
        !(Test-Path -LiteralPath $path -PathType Leaf) -or (Get-FileHash -LiteralPath $path).Hash -ne $whisperFiles[$_]
    })
    if ($missingWhisper.Count) {
        $whisperCache = Join-Path $PSScriptRoot 'work/whisper-1.8.2'
        $null = New-Item -ItemType Directory -Force -Path $whisperCache
        $whisperArchive = Join-Path $whisperCache 'whisper-bin-x64.zip'
        $whisperHash = 'B1514EBC099765E39FA37EB780B92A140A94C86BB0B3B3D98226B38825979732'
        if (!(Test-Path -LiteralPath $whisperArchive) -or (Get-FileHash -LiteralPath $whisperArchive).Hash -ne $whisperHash) {
            $url = 'https://github.com/ggml-org/whisper.cpp/releases/download/v1.8.2/whisper-bin-x64.zip'
            curl.exe --fail --silent --show-error --location --retry 2 --output "$whisperArchive.part" $url
            if ($LASTEXITCODE -or (Get-FileHash -LiteralPath "$whisperArchive.part").Hash -ne $whisperHash) { throw 'Whisper runtime download or checksum failed.' }
            Move-Item -Force -LiteralPath "$whisperArchive.part" -Destination $whisperArchive
        }
        $whisperMembers = @($missingWhisper | ForEach-Object { "Release/$_" })
        tar.exe -xf $whisperArchive -C $whisperCache @whisperMembers
        if ($LASTEXITCODE) { throw 'Whisper runtime extraction failed.' }
        foreach ($name in $missingWhisper) {
            $path = Join-Path $whisperCache "Release/$name"
            if ((Get-FileHash -LiteralPath $path).Hash -ne $whisperFiles[$name]) { throw "Invalid Whisper runtime file: $name" }
            Copy-Item -LiteralPath $path -Destination $engine -Force
        }
    }

    # Use the app-local redistributables provided by Visual Studio Build Tools.
    $crtFiles = 'msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll'
    $missingCrt = @($crtFiles | Where-Object { !(Test-Path -LiteralPath (Join-Path $engine $_) -PathType Leaf) })
    if ($missingCrt.Count) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
        if (!(Test-Path -LiteralPath $vswhere)) { throw 'Install Visual Studio 2022 C++ Build Tools with the x64 VC++ redistributable files.' }
        $crt = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'VC/Redist/MSVC/**/x64/Microsoft.VC143.CRT/msvcp140.dll' |
            Where-Object { $_ -match '[\\/]MSVC[\\/][^\\/]+[\\/]x64[\\/]' } | Select-Object -First 1
        if (!$crt) { throw 'Visual Studio x64 VC143 redistributable files were not found.' }
        foreach ($name in $missingCrt) {
            Copy-Item -LiteralPath (Join-Path (Split-Path $crt) $name) -Destination $engine
        }
    }

    # Stage the pinned Windows speech runtime; model weights are downloaded by the app.
    $runtime = 'sherpa-onnx-v1.13.8-win-x64-shared-MD-Release-no-tts'
    $archiveHash = '876e6b89b8cf84a3a1b375a397507f2cfe9c227c2a945411a11a668475fcb5d3'
    $files = @{
        'onnxruntime.dll' = '422D776AB0E3218260F7F628FCB84606AAA5C21116F720C8619A6DA5E0B2E0F9'
        'onnxruntime_providers_shared.dll' = '0190137DEE4933261C065C5D030C3568A68C7AA43CAD942B4726A07011738BC2'
        'sherpa-onnx-offline.exe' = '0608526313741CE9D0CF26386E77E7A4DE565E7BC1E12AF75FDBCFD5258DE927'
        'sherpa-onnx-c-api.dll' = '5616605DC07FFBCF1CD6A001C2C76E826B9E1710E0FE17DFC3412DE3A28DF6A5'
    }
    $runtimeDir = Join-Path $PSScriptRoot 'Tinglu/sherpa'
    $missing = @($files.Keys | Where-Object {
        $path = Join-Path $runtimeDir $_
        !(Test-Path -LiteralPath $path -PathType Leaf) -or (Get-FileHash -LiteralPath $path).Hash -ne $files[$_]
    })
    if ($missing.Count) {
        $cache = Join-Path $PSScriptRoot 'work/sherpa'
        $null = New-Item -ItemType Directory -Force -Path $cache,$runtimeDir
        $archive = Join-Path $cache "$runtime.tar.bz2"
        if (!(Test-Path -LiteralPath $archive) -or (Get-FileHash -LiteralPath $archive).Hash -ne $archiveHash) {
            $url = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.8/$runtime.tar.bz2"
            curl.exe --fail --silent --show-error --location --retry 2 --output "$archive.part" $url
            if ($LASTEXITCODE -or (Get-FileHash -LiteralPath "$archive.part").Hash -ne $archiveHash) { throw 'Sherpa runtime download or checksum failed.' }
            Move-Item -Force -LiteralPath "$archive.part" -Destination $archive
        }
        $members = @($files.Keys | ForEach-Object {
            if ($_ -eq 'sherpa-onnx-c-api.dll') { "$runtime/lib/$_" } else { "$runtime/bin/$_" }
        })
        tar.exe -xf $archive -C $cache @members
        if ($LASTEXITCODE) { throw 'Sherpa runtime extraction failed.' }
        foreach ($member in $members) {
            $path = Join-Path $cache $member
            $name = Split-Path $member -Leaf
            if ((Get-FileHash -LiteralPath $path).Hash -ne $files[$name]) { throw "Invalid Sherpa runtime file: $name" }
            Copy-Item -LiteralPath $path -Destination $runtimeDir -Force
        }
    }
    cargo build --locked --release
    if ($LASTEXITCODE) { throw 'Rust release build failed.' }
    Copy-Item -LiteralPath target/release/Voice.exe -Destination Tinglu/Voice.exe -Force
    $compiler = Get-Command makensis.exe -ErrorAction SilentlyContinue
    $makensis = if ($compiler) { $compiler.Source } else { Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe' }
    $null = New-Item -ItemType Directory -Force dist
    & $makensis /V2 installer/Tinglu.nsi
    if ($LASTEXITCODE) { throw 'NSIS build failed.' }
    Get-Item dist/Voice-Setup-2.6.2-x64.exe | Select-Object FullName, Length
} finally { Pop-Location }