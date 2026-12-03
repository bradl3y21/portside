#requires -Version 5.1
<#
.SYNOPSIS
  Install Portside, its optional engine sources and the knowledge-hub tooling.

.DESCRIPTION
  The installer is source-first. It clones the Portside repositories (public
  repositories use plain git, private ones use an authenticated gh) or uses
  -ClientSource, then builds the client with Cargo. Engines are cloned
  optionally; -BuildEngines builds llama.cpp when the C++ toolchain is
  available. Generated knowledge packs are never downloaded or committed.

.EXAMPLE
  .\install.ps1
  .\install.ps1 -Engines all -BuildEngines -BuildEdge0 -KnowledgeHub
  .\install.ps1 -ClientSource "C:\src\portside" -SkipBuild -NoShortcut
  .\install.ps1 -Engines edge0 -BuildEdge0 -CudaDir "C:\CUDA\v13.5"
#>
[CmdletBinding()]
param(
    [string]$Prefix = "$env:LOCALAPPDATA\Portside",
    [string]$ClientSource = "",
    [ValidateSet("none", "llama", "edge0", "all")]
    [string]$Engines = "none",
    [switch]$BuildEngines,
    [switch]$BuildEdge0,
    [string]$CudaDir = "",
    [switch]$ForceCpu,
    [switch]$KnowledgeHub,
    [switch]$BuildPacks,
    [switch]$StarterModel,
    [string]$StarterModelRepo = "Qwen/Qwen2.5-Coder-3B-Instruct-GGUF",
    [string]$StarterModelFile = "qwen2.5-coder-3b-instruct-q4_k_m.gguf",
    [string]$Model = "",
    [switch]$NoShortcut,
    [switch]$NoRegistry,
    [switch]$NoSettings,
    [switch]$SkipBuild,
    [switch]$DryRun,
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$ClientRepo = "https://github.com/bradl3y21/portside.git"
$LlamaRepo = "https://github.com/bradl3y21/llama-moe-tier.git"
$LlamaRepoSlug = "bradl3y21/llama-moe-tier"
$LlamaReleaseTag = "engine-v0.1.0"
$LlamaCudaAsset = "llama-moe-tier-win-x64-cuda13.zip"
$LlamaCudaFullAsset = "llama-moe-tier-win-x64-cuda13-full.zip"
$LlamaCudaRuntimeAsset = "cudart-llama-bin-win-cuda-13.5-x64.zip"
$LlamaCudaArchs = @("7.5", "8.6", "8.9", "12.0")
$LlamaCpuAsset = "llama-moe-tier-win-x64-cpu.zip"
$Edge0Repo = "https://github.com/bradl3y21/edge0-strata.git"
$HubRepo = "https://github.com/bradl3y21/portside-knowledge-hub.git"

function Write-Step([string]$Text) {
    Write-Host ""
    Write-Host "==> $Text" -ForegroundColor Cyan
}

function Write-Note([string]$Text) {
    Write-Host "    $Text" -ForegroundColor DarkGray
}

function Fail([string]$Text) {
    throw "Portside install: $Text"
}

function Need([string]$Command, [string]$Hint) {
    if (-not (Get-Command $Command -ErrorAction SilentlyContinue)) {
        Fail "missing $Command. $Hint"
    }
}

function GhAuthReady {
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
        return $false
    }
    gh auth status *> $null
    return ($LASTEXITCODE -eq 0)
}

function GitCanAccess([string]$Repo) {
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        return $false
    }
    $old = $env:GCM_INTERACTIVE
    $env:GCM_INTERACTIVE = "Never"
    try {
        git -c credential.interactive=false ls-remote --exit-code $Repo HEAD *> $null
        return ($LASTEXITCODE -eq 0)
    } finally {
        $env:GCM_INTERACTIVE = $old
    }
}

function Download-RepoZip([string]$Repo, [string]$Dest) {
    $base = $Repo -replace "\.git$", ""
    $name = ($base -split "/")[-1]
    $stamp = [guid]::NewGuid().ToString("N")
    $zip = Join-Path $env:TEMP "portside-$name-$stamp.zip"
    $tmp = Join-Path $env:TEMP "portside-$name-$stamp"
    try {
        Write-Note "downloading $base (zip)"
        Invoke-WebRequest -Uri "$base/archive/refs/heads/main.zip" -OutFile $zip -UseBasicParsing
        Expand-Archive -Path $zip -DestinationPath $tmp -Force
        $root = Join-Path $tmp "$name-main"
        if (-not (Test-Path $root)) {
            $dirs = @(Get-ChildItem $tmp -Directory)
            if ($dirs.Count -eq 1) { $root = $dirs[0].FullName }
            else { Fail "unexpected archive layout for $Repo" }
        }
        New-Item -ItemType Directory -Force -Path $Dest | Out-Null
        Get-ChildItem $root -Force | Move-Item -Destination $Dest -Force
        Set-Content -Path (Join-Path $Dest ".portside-source") -Value $Repo -Encoding ASCII
    } finally {
        Remove-Item $zip -Force -ErrorAction SilentlyContinue
        Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Clone-Repo([string]$Repo, [string]$Dest) {
    if ((Test-Path (Join-Path $Dest ".git")) -or (Test-Path (Join-Path $Dest ".portside-source"))) {
        Write-Note "already installed: $Dest"
        return
    }
    if (Test-Path $Dest) {
        if (-not $Force) {
            Fail "$Dest exists but is not a Portside checkout; use -Force to replace it"
        }
        Remove-Item $Dest -Recurse -Force
    }
    New-Item -ItemType Directory -Force -Path (Split-Path $Dest) | Out-Null
    Write-Note "cloning $Repo"
    if (GitCanAccess $Repo) {
        git clone --quiet $Repo $Dest
        if ($LASTEXITCODE -ne 0) {
            Fail "clone failed: $Repo"
        }
    } elseif (GhAuthReady) {
        gh repo clone $Repo $Dest -- --quiet
        if ($LASTEXITCODE -ne 0) {
            Fail "clone failed: $Repo"
        }
    } else {
        try {
            Download-RepoZip $Repo $Dest
        } catch {
            Fail "cannot access $Repo. If it is private, install GitHub CLI (https://cli.github.com/) and run 'gh auth login'. If it is public, check your network and retry."
        }
    }
}

function Has-Nvidia {
    $smi = Get-Command nvidia-smi -ErrorAction SilentlyContinue
    if (-not $smi) {
        foreach ($path in @(
            "$env:ProgramFiles\NVIDIA Corporation\NVSMI\nvidia-smi.exe",
            "$env:SystemRoot\System32\nvidia-smi.exe"
        )) {
            if (Test-Path $path) {
                $smi = Get-Item $path
                break
            }
        }
    }
    if ($smi) {
        & $smi.Source *> $null
        if ($LASTEXITCODE -eq 0) {
            return $true
        }
    }
    try {
        $gpu = Get-CimInstance Win32_VideoController -ErrorAction Stop |
            Where-Object { $_.Name -match "NVIDIA" } |
            Select-Object -First 1
        return [bool]$gpu
    } catch {
        return $false
    }
}

function Download-ReleaseAsset([string]$Repo, [string]$Tag, [string]$Asset, [string]$OutDir) {
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
    $path = Join-Path $OutDir $Asset
    Remove-Item $path -Force -ErrorAction SilentlyContinue
    if (GhAuthReady) {
        gh release download $Tag -R $Repo -p $Asset -D $OutDir --clobber *> $null
        if ($LASTEXITCODE -eq 0 -and (Test-Path $path)) {
            return $path
        }
    }
    $url = "https://github.com/$Repo/releases/download/$Tag/$Asset"
    try {
        Invoke-WebRequest -Uri $url -OutFile $path -UseBasicParsing
        if (Test-Path $path) {
            return $path
        }
    } catch {
        Write-Note "asset download failed: $Asset"
    }
    return $null
}

function Get-NvidiaComputeCapability {
    $smi = $null
    $cmd = Get-Command nvidia-smi -ErrorAction SilentlyContinue
    if ($cmd) {
        $smi = $cmd.Source
    } else {
        foreach ($path in @(
            "$env:ProgramFiles\NVIDIA Corporation\NVSMI\nvidia-smi.exe",
            "$env:SystemRoot\System32\nvidia-smi.exe"
        )) {
            if (Test-Path $path) {
                $smi = $path
                break
            }
        }
    }
    if (-not $smi) {
        return ""
    }
    $out = & $smi --query-gpu=compute_cap --format=csv,noheader 2>$null |
        Select-Object -First 1
    if ($out) {
        return $out.Trim()
    }
    return ""
}

function Install-LlamaEngine([string]$Root, [switch]$BuildIfMissing) {
    $engine = Join-Path $Root "engines\llama-moe-tier"
    $exe = Join-Path $engine "build\bin\llama-server.exe"
    if (Test-Path $exe) {
        Write-Note "llama.cpp engine already installed"
        return $exe
    }

    $assets = @()
    if ((Has-Nvidia) -and (-not $ForceCpu)) {
        $cc = Get-NvidiaComputeCapability
        if ($cc -and ($LlamaCudaArchs -contains $cc)) {
            $assets += @{ Name = $LlamaCudaAsset; Runtime = $LlamaCudaRuntimeAsset }
        }
        $assets += @{ Name = $LlamaCudaFullAsset; Runtime = "" }
    }
    $assets += @{ Name = $LlamaCpuAsset; Runtime = "" }

    Write-Step "llama.cpp engine"
    foreach ($entry in $assets) {
        $asset = $entry.Name
        Write-Note "downloading $asset"
        $zip = Download-ReleaseAsset $LlamaRepoSlug $LlamaReleaseTag $asset $env:TEMP
        if (-not $zip) {
            continue
        }
        try {
            Expand-Archive -Path $zip -DestinationPath $engine -Force
        } catch {
            Write-Note "could not extract $asset"
        } finally {
            Remove-Item $zip -Force -ErrorAction SilentlyContinue
        }

        if ($entry.Runtime) {
            Write-Note "downloading $($entry.Runtime)"
            $runtimeZip = Download-ReleaseAsset $LlamaRepoSlug $LlamaReleaseTag $entry.Runtime $env:TEMP
            if ($runtimeZip) {
                $runtimeDir = Join-Path $env:TEMP ("portside-cudart-" + [guid]::NewGuid().ToString("N"))
                try {
                    Expand-Archive -Path $runtimeZip -DestinationPath $runtimeDir -Force
                    $binDir = Join-Path $engine "build\bin"
                    New-Item -ItemType Directory -Force -Path $binDir | Out-Null
                    Get-ChildItem $runtimeDir -File -Filter "*.dll" |
                        Copy-Item -Destination $binDir -Force
                } catch {
                    Write-Note "could not extract the CUDA runtime"
                } finally {
                    Remove-Item $runtimeZip -Force -ErrorAction SilentlyContinue
                    Remove-Item $runtimeDir -Recurse -Force -ErrorAction SilentlyContinue
                }
            } else {
                Write-Note "CUDA runtime download failed"
            }
        }

        if (Test-Path $exe) {
            $ok = $false
            try {
                $devices = & $exe --list-devices 2>&1 | Out-String
                $ok = ($LASTEXITCODE -eq 0)
                if ($asset -ne $LlamaCpuAsset) {
                    $ok = $ok -and ($devices -match "CUDA")
                }
            } catch {
                $ok = $false
            }
            if ($ok) {
                Write-Note "engine: $exe"
                return $exe
            }
            Write-Note "$asset did not start or found no CUDA device; trying the next engine"
        } else {
            Write-Note "downloaded asset did not contain build\bin\llama-server.exe"
        }
    }

    Write-Note "prebuilt engine unavailable; falling back to source"
    if ((Test-Path $engine) -and (-not (Test-Path (Join-Path $engine ".git")))) {
        Remove-Item $engine -Recurse -Force
    }
    Clone-Repo $LlamaRepo $engine
    if ($BuildIfMissing) {
        Build-Llama $engine
    }
    if (Test-Path $exe) {
        return $exe
    }
    return ""
}

function Find-Cuda {
    $candidates = @()
    if ($CudaDir) {
        $candidates += $CudaDir
    }
    if ($env:CUDA_PATH) {
        $candidates += $env:CUDA_PATH
    }
    $candidates += (Join-Path $env:USERPROFILE "llama.cpp\cuda\toolkit13")
    $nvcc = Get-Command nvcc -ErrorAction SilentlyContinue
    if ($nvcc) {
        $candidates += (Split-Path (Split-Path $nvcc.Source -Parent) -Parent)
    }
    foreach ($root in @(
        "$env:ProgramFiles\NVIDIA GPU Computing Toolkit\CUDA",
        "$env:LOCALAPPDATA\Programs\NVIDIA GPU Computing Toolkit\CUDA"
    )) {
        if (Test-Path $root) {
            $candidates += @(Get-ChildItem $root -Directory -ErrorAction SilentlyContinue |
                Sort-Object Name -Descending |
                ForEach-Object { $_.FullName })
            $candidates += $root
        }
    }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path (Join-Path $candidate "bin\nvcc.exe"))) {
            return $candidate
        }
    }
    return $null
}

function Ensure-GgmlSource([string]$Src) {
    $ggml = Join-Path $Src "third_party\llama.cpp"
    if (Test-Path (Join-Path $ggml "CMakeLists.txt")) {
        return $ggml
    }
    $tar = Join-Path $Src "third_party\llama-source.tar.gz"
    New-Item -ItemType Directory -Force -Path (Split-Path $ggml) | Out-Null
    Write-Note "downloading the pinned ggml source"
    $url = "https://github.com/ggml-org/llama.cpp/archive/3cf03257f219afbe7334045ff7c6a06ac68c627d.tar.gz"
    $curl = Get-Command curl.exe -ErrorAction SilentlyContinue
    if ($curl) {
        & $curl.Source -L --fail --retry 3 -o $tar $url
    } else {
        Invoke-WebRequest -Uri $url -OutFile $tar -UseBasicParsing
    }
    New-Item -ItemType Directory -Force -Path $ggml | Out-Null
    tar -xf $tar --strip-components=1 -C $ggml
    if ($LASTEXITCODE -ne 0) {
        Write-Note "could not unpack the ggml source"
        return $null
    }
    return $ggml
}

function Build-Edge0Vision([string]$Src, [string]$VsDev, [string]$Cuda, [string]$Ggml) {
    $exe = Join-Path $Src "build-vision\bin\strata-vision.exe"
    if (Test-Path $exe) {
        return
    }
    $visionSrc = Join-Path $Src "tools\vision"
    if (-not (Test-Path (Join-Path $visionSrc "CMakeLists.txt"))) {
        Write-Note "Edge0 vision source not found; skipping"
        return
    }
    $build = Join-Path $Src "build-vision"
    $script = @"
@echo off
call "$VsDev" -arch=x64 >nul || exit /b 1
cmake -S "$visionSrc" -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DLLAMA_DIR="$Ggml" -DSTRATA_VISION_CUDA=ON -DCMAKE_CUDA_COMPILER="$Cuda\bin\nvcc.exe" -DCMAKE_CUDA_ARCHITECTURES=native
if errorlevel 1 exit /b 1
cmake --build "$build" --target strata-vision -j 8
"@
    $tmp = Join-Path $env:TEMP ("portside-vision-" + [guid]::NewGuid().ToString("N") + ".cmd")
    Set-Content -Path $tmp -Value $script -Encoding ASCII
    try {
        & cmd /c $tmp
        if ($LASTEXITCODE -ne 0) {
            Write-Note "Edge0 vision build failed; see $Src\tools\vision"
            return
        }
    } finally {
        Remove-Item $tmp -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path $exe) {
        foreach ($dll in @("cublas64_13.dll", "cublasLt64_13.dll", "cudart64_13.dll")) {
            $from = Join-Path $Cuda "bin\$dll"
            if (-not (Test-Path $from)) {
                $from = Join-Path $Cuda "bin\x64\$dll"
            }
            if (Test-Path $from) {
                Copy-Item $from (Split-Path $exe) -Force
            }
        }
        Write-Note "Edge0 vision built: $exe"
    }
}

function Build-Edge0([string]$Repo, [string]$Src) {
    $strata = Join-Path $Src "build\strata.exe"
    $cuda = Find-Cuda
    if (-not (Test-Path $strata)) {
        if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) {
            Write-Note "CMake not found; skipping the Edge0 build"
            return
        }
        if (-not (Get-Command ninja -ErrorAction SilentlyContinue)) {
            Write-Note "Ninja not found; skipping the Edge0 build"
            return
        }
        $vsdev = Find-VsDevCmd
        if (-not $vsdev) {
            Write-Note "Visual Studio C++ Build Tools not found; skipping the Edge0 build"
            return
        }
        if (-not $cuda) {
            Write-Note "CUDA 13 not found; skipping the Edge0 build"
            return
        }

        $ggml = Ensure-GgmlSource $Src
        if (-not $ggml) {
            return
        }

        $build = Join-Path $Src "build"
        $script = @"
@echo off
call "$vsdev" -arch=x64 >nul || exit /b 1
cmake -S "$Src" -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_CUDA_COMPILER="$cuda\bin\nvcc.exe" -DCMAKE_CUDA_ARCHITECTURES=native -DSTRATA_ENABLE_CUDA=ON -DSTRATA_GGML_DIR="$ggml"
if errorlevel 1 exit /b 1
cmake --build "$build" --target strata -j 8
"@
        $tmp = Join-Path $env:TEMP ("portside-edge0-" + [guid]::NewGuid().ToString("N") + ".cmd")
        Set-Content -Path $tmp -Value $script -Encoding ASCII
        try {
            & cmd /c $tmp
            if ($LASTEXITCODE -ne 0) {
                Write-Note "Edge0 build failed; see $Src\EDGE0.md"
                return
            }
        } finally {
            Remove-Item $tmp -Force -ErrorAction SilentlyContinue
        }
    }

    $py = Join-Path $Src ".venv\Scripts\python.exe"
    if (-not (Test-Path $py)) {
        $uv = Get-Command uv -ErrorAction SilentlyContinue
        if ($uv) {
            Write-Note "creating the Edge0 Python environment with uv"
            Push-Location $Src
            try {
                & $uv.Source venv .venv
                if ($LASTEXITCODE -eq 0) {
                    & $uv.Source pip install --python ".venv\Scripts\python.exe" -r requirements.txt
                }
            } finally {
                Pop-Location
            }
        } elseif (Get-Command python -ErrorAction SilentlyContinue) {
            Write-Note "creating the Edge0 Python environment"
            Push-Location $Src
            try {
                & python -m venv .venv
                if ($LASTEXITCODE -eq 0) {
                    & ".venv\Scripts\python.exe" -m pip install -r requirements.txt
                }
            } finally {
                Pop-Location
            }
        } else {
            Write-Note "Python 3.10+ not found; the Edge0 server environment was not created"
        }
    }

    if (Test-Path $strata) {
        if ($cuda) {
            foreach ($dll in @("cublas64_13.dll", "cublasLt64_13.dll", "cudart64_13.dll")) {
                $from = Join-Path $cuda "bin\$dll"
                if (-not (Test-Path $from)) {
                    $from = Join-Path $cuda "bin\x64\$dll"
                }
                if (Test-Path $from) {
                    Copy-Item $from (Join-Path $Src "build") -Force
                }
            }
        }
        Write-Note "Edge0/Strata built: $strata"
        $vsdev = Find-VsDevCmd
        if ($vsdev -and $cuda) {
            $ggml = Ensure-GgmlSource $Src
            if ($ggml) {
                Build-Edge0Vision $Src $vsdev $cuda $ggml
            }
        }
    }
}

function Find-VsDevCmd {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path $vswhere)) {
        return $null
    }
    $root = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $root) {
        return $null
    }
    $cmd = Join-Path $root "Common7\Tools\VsDevCmd.bat"
    if (Test-Path $cmd) { return $cmd }
    return $null
}

function Build-Llama([string]$Repo) {
    Need "cmake" "Install CMake 3.24 or newer."
    Need "ninja" "Install Ninja."
    $vsdev = Find-VsDevCmd
    if (-not $vsdev) {
        Fail "Visual Studio C++ Build Tools were not found. Install the Desktop development with C++ workload."
    }
    $build = Join-Path $Repo "build"
    $cuda = $env:CUDA_PATH
    if (-not $cuda) {
        $cuda = "C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v13.0"
    }
    $nvcc = Join-Path $cuda "bin\nvcc.exe"
    $cudaFlags = "-DGGML_CUDA=OFF"
    if (Test-Path $nvcc) {
        $cudaFlags = "-DGGML_CUDA=ON -DCMAKE_CUDA_COMPILER=`"$nvcc`" -DCMAKE_CUDA_ARCHITECTURES=native"
    } else {
        Write-Note "CUDA not found; building the CPU server"
    }
    $script = @"
@echo off
call "$vsdev" -arch=x64 >nul || exit /b 1
cmake -S "$Repo" -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DLLAMA_BUILD_SERVER=ON -DLLAMA_BUILD_UI=OFF -DLLAMA_USE_PREBUILT_UI=OFF -DLLAMA_BUILD_TESTS=OFF -DLLAMA_CURL=OFF $cudaFlags
if errorlevel 1 exit /b 1
cmake --build "$build" --target llama-server -j 16
"@
    $tmp = Join-Path $env:TEMP ("portside-build-" + [guid]::NewGuid().ToString("N") + ".cmd")
    Set-Content -Path $tmp -Value $script -Encoding ASCII
    try {
        & cmd /c $tmp
        if ($LASTEXITCODE -ne 0) { Fail "llama.cpp build failed" }
    } finally {
        Remove-Item $tmp -Force -ErrorAction SilentlyContinue
    }
}

function Install-Launcher([string]$Root, [string]$LlamaExe, [string]$Edge0Infer, [string]$Edge0Py, [string]$Edge0Server) {
    $exe = Join-Path $Root "bin\llm-client.exe"
    $lines = @(
        'Set sh = CreateObject("WScript.Shell")',
        ('sh.Environment("PROCESS")("PORTSIDE_HOME") = "' + $Root.Replace('"', '""') + '"')
    )
    if ($LlamaExe) {
        $lines += 'sh.Environment("PROCESS")("LLM_SERVER_EXE") = "' + $LlamaExe.Replace('"', '""') + '"'
    }
    if ($Edge0Infer) {
        $lines += 'sh.Environment("PROCESS")("LLM_EDGE0_INFER_EXE") = "' + $Edge0Infer.Replace('"', '""') + '"'
    }
    if ($Edge0Py) {
        $lines += 'sh.Environment("PROCESS")("LLM_EDGE0_PY") = "' + $Edge0Py.Replace('"', '""') + '"'
    }
    if ($Edge0Server) {
        $lines += 'sh.Environment("PROCESS")("LLM_EDGE0_SERVER") = "' + $Edge0Server.Replace('"', '""') + '"'
    }
    $lines += ('sh.Run """' + $exe.Replace('"', '""') + '"" web", 0, False')
    Set-Content -Path (Join-Path $Root "Portside.vbs") -Value ($lines -join "`r`n") -Encoding ASCII

    $cmd = @(
        '@echo off',
        ('set "PORTSIDE_HOME=' + $Root + '"')
    )
    foreach ($pair in @(
        @($LlamaExe, 'LLM_SERVER_EXE'),
        @($Edge0Infer, 'LLM_EDGE0_INFER_EXE'),
        @($Edge0Py, 'LLM_EDGE0_PY'),
        @($Edge0Server, 'LLM_EDGE0_SERVER')
    )) {
        if ($pair[0]) {
            $cmd += ('if exist "' + $pair[0] + '" set "' + $pair[1] + '=' + $pair[0] + '"')
        }
    }
    $cmd += ('"' + $exe + '" web')
    Set-Content -Path (Join-Path $Root "portside.cmd") -Value ($cmd -join "`r`n") -Encoding ASCII
}

function Set-Shortcut([string]$Root) {
    $start = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    New-Item -ItemType Directory -Force -Path $start | Out-Null
    $lnk = Join-Path $start "Portside.lnk"
    $ws = New-Object -ComObject WScript.Shell
    $sc = $ws.CreateShortcut($lnk)
    $sc.TargetPath = "$env:SystemRoot\System32\wscript.exe"
    $sc.Arguments = '"' + (Join-Path $Root "Portside.vbs") + '"'
    $sc.WorkingDirectory = $Root
    $sc.IconLocation = (Join-Path $Root "bin\llm-client.exe") + ",0"
    $sc.Description = "Portside local coding client"
    $sc.Save()
    Write-Note "shortcut: $lnk"
}

function Write-Uninstaller([string]$Root) {
    $body = @'
param([switch]$PurgeData)
$ErrorActionPreference = "SilentlyContinue"
$start = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Portside.lnk"
Remove-Item $start -Force
Remove-Item "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Portside" -Recurse -Force
Remove-Item $PSScriptRoot -Recurse -Force
if ($PurgeData) {
    Remove-Item "$env:LOCALAPPDATA\llm-client" -Recurse -Force
}
'@
    Set-Content -Path (Join-Path $Root "uninstall.ps1") -Value $body -Encoding UTF8
    $key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Portside"
    New-Item -Path $key -Force | Out-Null
    Set-ItemProperty -Path $key -Name DisplayName -Value "Portside"
    Set-ItemProperty -Path $key -Name DisplayVersion -Value "0.1.0"
    Set-ItemProperty -Path $key -Name Publisher -Value "Portside contributors"
    Set-ItemProperty -Path $key -Name InstallLocation -Value $Root
    Set-ItemProperty -Path $key -Name UninstallString -Value ('powershell.exe -NoProfile -ExecutionPolicy Bypass -File "' + (Join-Path $Root "uninstall.ps1") + '"')
    Set-ItemProperty -Path $key -Name NoModify -Value 1 -Type DWord
    Set-ItemProperty -Path $key -Name NoRepair -Value 1 -Type DWord
}

Write-Step "Portside installer"
Write-Note "prefix: $Prefix"
if ($DryRun) {
    Write-Note "dry run: no files will be changed"
}

if (-not $DryRun) {
    New-Item -ItemType Directory -Force -Path (Join-Path $Prefix "bin"), (Join-Path $Prefix "engines") | Out-Null
}

$client = $ClientSource
if (-not $client) {
    $client = Join-Path $Prefix "src\portside"
    if (-not $DryRun) { Clone-Repo $ClientRepo $client }
}
$exe = Join-Path $client "target\release\llm-client.exe"
if (-not $SkipBuild -and -not $DryRun -and -not (Test-Path $exe)) {
    Need "cargo" "Install Rust from https://rustup.rs/."
    Write-Step "Building the client"
    Push-Location $client
    try {
        & cargo build --release
        if ($LASTEXITCODE -ne 0) { Fail "cargo build --release failed" }
    } finally {
        Pop-Location
    }
}
if (-not (Test-Path $exe)) {
    if ($DryRun) {
        Write-Note "would build: $exe"
    } else {
        Fail "client binary not found: $exe"
    }
}

$llamaExe = ""
$edge0Infer = ""
$edge0Py = ""
$edge0Server = ""

if ($Engines -in @("llama", "all")) {
    if ($DryRun) {
        Write-Note "would install the llama.cpp engine (prebuilt CUDA/CPU, source fallback)"
    } else {
        $llamaExe = Install-LlamaEngine $Prefix -BuildIfMissing:$BuildEngines
        if (-not $llamaExe) {
            Write-Note "llama.cpp engine not installed; see engines\llama-moe-tier\MOE-TIER.md"
        }
    }
}

if ($Engines -in @("edge0", "all")) {
    $repo = Join-Path $Prefix "engines\edge0-strata"
    if (-not $DryRun) {
        Clone-Repo $Edge0Repo $repo
        $engineSrc = Join-Path $repo "edge0-strata"
        if (-not (Test-Path (Join-Path $engineSrc "EDGE0.md"))) {
            $engineSrc = $repo
        }
        if ($BuildEdge0) {
            Build-Edge0 $repo $engineSrc
        }
        $candidate = Join-Path $repo "edge0-infer\build\windows\bin\edge0-infer.exe"
        if (Test-Path $candidate) { $edge0Infer = $candidate }
        $py = Join-Path $engineSrc ".venv\Scripts\python.exe"
        $srv = Join-Path $engineSrc "serve\server.py"
        if (Test-Path $py) { $edge0Py = $py }
        if (Test-Path $srv) { $edge0Server = $srv }
        if (-not (Test-Path (Join-Path $engineSrc "build\strata.exe"))) {
            Write-Note "Edge0/Strata source installed. Build instructions: $engineSrc\EDGE0.md"
        }
    }
}

if ($KnowledgeHub) {
    $hub = Join-Path $Prefix "knowledge-hub"
    if (-not $DryRun) {
        Clone-Repo $HubRepo $hub
        if ($BuildPacks) {
            $starter = Join-Path $hub "tools\build-starter-packs.ps1"
            if ((Test-Path $starter) -and (Get-Command python -ErrorAction SilentlyContinue)) {
                Write-Step "Starter knowledge packs"
                & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $starter
                if ($LASTEXITCODE -ne 0) {
                    Write-Note "starter pack build failed; run $starter later"
                }
            } else {
                Write-Note "Python 3.10+ not found; starter packs were not built"
            }
        }
        $audit = Join-Path $hub "tools\audit_packs.py"
        if ((Test-Path $audit) -and (Get-Command python -ErrorAction SilentlyContinue)) {
            Write-Step "Knowledge-hub audit"
            & python $audit --fail-on-restricted
            Write-Note "the audit is expected to flag restricted local packs; no packs are downloaded"
        }
    }
}

if (-not $DryRun) {
    Write-Step "Installing the client"
    Copy-Item $exe (Join-Path $Prefix "bin\llm-client.exe") -Force
    Install-Launcher $Prefix $llamaExe $edge0Infer $edge0Py $edge0Server
    if (-not $NoRegistry) { Write-Uninstaller $Prefix }
    if (-not $NoShortcut) { Set-Shortcut $Prefix }

    if ($StarterModel) {
        Write-Step "Starter model"
        Write-Note "downloading $StarterModelRepo/$StarterModelFile (~2 GB)"
        & (Join-Path $Prefix "bin\llm-client.exe") get $StarterModelRepo $StarterModelFile
        if ($LASTEXITCODE -ne 0) {
            Write-Note "starter model download failed; choose a model in Portside"
        } else {
            $models = if ($env:LLM_MODELS_DIR) {
                $env:LLM_MODELS_DIR
            } else {
                Join-Path $env:USERPROFILE "models"
            }
            $candidate = Join-Path $models (Join-Path $StarterModelRepo $StarterModelFile)
            if (Test-Path $candidate) {
                $Model = $candidate
                Write-Note "model: $candidate"
            }
        }
    }

    if (-not $NoSettings) {
        $settings = Join-Path $env:LOCALAPPDATA "llm-client\settings.json"
        New-Item -ItemType Directory -Force -Path (Split-Path $settings) | Out-Null
        if ($Model -and (Test-Path $Model)) {
            $cfg = @{}
            if (Test-Path $settings) {
                $cfg = Get-Content $settings -Raw | ConvertFrom-Json -AsHashtable
            }
            $cfg["model"] = (Resolve-Path $Model).Path
            if (-not $cfg.ContainsKey("port")) { $cfg["port"] = "8081" }
            if (-not $cfg.ContainsKey("e_port")) { $cfg["e_port"] = "8000" }
            $cfg | ConvertTo-Json -Depth 6 | Set-Content $settings -Encoding UTF8
            Write-Note "model: $((Resolve-Path $Model).Path)"
        } elseif (-not (Test-Path $settings)) {
            @{ port = "8081"; e_port = "8000"; profile = "auto" } |
                ConvertTo-Json | Set-Content $settings -Encoding UTF8
            Write-Note "settings created; pick a model in Portside"
        }
    }

    Write-Step "Installed"
    Write-Note "run: $Prefix\Portside.vbs or the Start Menu shortcut"
    Write-Note "uninstall: $Prefix\uninstall.ps1"
}

Write-Host ""
Write-Host "Portside installer finished." -ForegroundColor Green
