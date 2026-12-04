param(
    [Parameter(Mandatory=$true)][string]$WasmtimeArchive,
    [Parameter(Mandatory=$true)][string]$PythonArchive,
    [Parameter(Mandatory=$true)][string]$CCompiler,
    [string]$Output = 'target/python-plugin-runtime'
)
$ErrorActionPreference = 'Stop'
$wasmtime = (Resolve-Path -LiteralPath $WasmtimeArchive).Path
$python = (Resolve-Path -LiteralPath $PythonArchive).Path
if ((Get-FileHash -LiteralPath $wasmtime).Hash -ne '223AA083396C4501783E0013237620BC62AFB37E0C695F7DEEA727123D649E2C' -or
    (Get-FileHash -LiteralPath $python).Hash -ne 'B8A63559C56760BBDC310DEDB74FD69D10BCBAFAE26B705BEA0AD353AD256888') {
    throw 'Unexpected Wasmtime C API v51.0.0 or CPython WASI v3.15.2 archive digest'
}
$workspace = Split-Path $PSScriptRoot
$scratch = New-Item -ItemType Directory -Path (Join-Path $workspace "target/plugin-runtime-source-$([guid]::NewGuid())")
$pythonSrc = New-Item -ItemType Directory -Path (Join-Path $scratch.FullName 'python')
$bundle = New-Item -ItemType Directory -Path $Output -Force
$lib = New-Item -ItemType Directory -Path (Join-Path $bundle.FullName 'lib') -Force
& tar.exe -xf $wasmtime -C $scratch.FullName
if ($LASTEXITCODE -ne 0) { throw 'Could not extract pinned Wasmtime SDK' }
& tar.exe -xf $python -C $pythonSrc.FullName
if ($LASTEXITCODE -ne 0) { throw 'Could not extract pinned CPython WASI SDK' }
$cApi = Join-Path $scratch.FullName 'wasmtime-v51.0.0-x86_64-windows-c-api'
$compile = @('-O2', '-Wall', '-Wextra', '-Werror', '-municode', '-I', (Join-Path $cApi 'include'),
    (Join-Path $workspace 'components/python-wasi/guest.c'), (Join-Path $cApi 'lib/wasmtime.dll.lib'),
    '-o', (Join-Path $bundle.FullName 'vesper-python-guest.exe'))
& $CCompiler @compile
if ($LASTEXITCODE -ne 0) { throw 'Could not build the WASI guest launcher' }
Copy-Item -LiteralPath (Join-Path $cApi 'lib/wasmtime.dll') -Destination $bundle.FullName
Copy-Item -LiteralPath (Join-Path $pythonSrc.FullName 'python.wasm') -Destination $bundle.FullName
Copy-Item -LiteralPath (Join-Path $cApi 'LICENSE') -Destination (Join-Path $bundle.FullName 'Wasmtime-LICENSE')
Copy-Item -LiteralPath (Join-Path $pythonSrc.FullName 'LICENSE') -Destination (Join-Path $bundle.FullName 'Python-LICENSE')
@'
import sys
import zipfile
from pathlib import Path

root = Path(sys.argv[1]) / "lib/python3.15"
with zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_STORED) as archive:
    for file in sorted(root.rglob("*")):
        if file.is_file() and "__pycache__" not in file.parts and "test" not in file.relative_to(root).parts:
            archive.write(file, file.relative_to(root).as_posix())
'@ | py -3 - $pythonSrc.FullName (Join-Path $lib.FullName 'python315.zip')
if ($LASTEXITCODE -ne 0) { throw 'Could not package the Python guest standard library' }
if ((Get-FileHash -LiteralPath (Join-Path $lib.FullName 'python315.zip')).Hash -ne
    '824EF833A837CBA9703C7DF794B33D8060CC7CC3A54D78E68A50206B71E942A2') {
    throw 'Packed Python standard library checksum does not match the runtime manifest'
}
