#requires -Version 7
<#
Collects the PC app, APK and user guides into dist/HDMI-Data-<version>.zip.
Uses the local build output by default; CI passes its own paths.
#>
param(
    [string]$Exe = "$PSScriptRoot/../target/release/hdmi-data.exe",
    [string]$Apk = "$PSScriptRoot/../apps/android/app/build/outputs/apk/release/app-release.apk"
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$version = [regex]::Match((Get-Content "$root/Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$out = "$root/dist/HDMI-Data-$version"
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item $Exe "$out/HDMI Data.exe"
Copy-Item $Apk "$out/HDMI Data.apk"

# Embed the images so each guide is a single file
foreach ($guide in @{ from = 'user-guide.html'; to = 'User guide.html' }, @{ from = 'user-guide.vi.html'; to = 'Hướng dẫn.html' }) {
    $html = [regex]::Replace((Get-Content "$root/docs/$($guide.from)" -Raw), 'src="(img/[^"]+)"', {
        param($m)
        'src="data:image/png;base64,' + [Convert]::ToBase64String([IO.File]::ReadAllBytes("$root/docs/$($m.Groups[1].Value)")) + '"'
    })
    Set-Content "$out/$($guide.to)" $html -Encoding utf8 -NoNewline
}
Compress-Archive -Path $out -DestinationPath "$out.zip" -Force
Copy-Item "$out/HDMI Data.exe" "$root/dist/HDMI-Data-$version-windows-x64.exe"
Copy-Item "$out/HDMI Data.apk" "$root/dist/HDMI-Data-$version-android-arm64.apk"
Get-ChildItem "$root/dist" -File | Select-Object Name, Length
