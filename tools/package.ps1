# Run from any PowerShell directory after cargo build --release --locked.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$dist = (New-Item -ItemType Directory -Force -Path (Join-Path $root 'dist')).FullName
Copy-Item -LiteralPath (Join-Path $root 'target/release/BaconTask.exe') -Destination $dist -Force
$source = Join-Path $dist 'bacon-task-source.zip'
$archive = [IO.Compression.ZipArchive]::new(
    [IO.File]::Create($source), [IO.Compression.ZipArchiveMode]::Create)
try {
    $items = '.cargo', '.github', 'assets', 'docs', 'src', 'tools',
        '.gitignore', 'build.rs', 'Cargo.toml', 'Cargo.lock', 'README.md', 'CONTRIBUTING.md', 'CHANGELOG.md'
    foreach ($item in $items) {
        $path = Get-Item -Force -LiteralPath (Join-Path $root $item)
        $files = if ($path.PSIsContainer) { Get-ChildItem -LiteralPath $path.FullName -Recurse -File -Force } else { $path }
        foreach ($file in $files) {
            if ($file.Extension -in '.bacon', '.tmp', '.pdb', '.exe') { continue }
            $name = $file.FullName.Substring($root.Length + 1).Replace('\','/')
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $file.FullName, "bacon-task/$name",
                [IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
    }
} finally {
    $archive.Dispose()
}
$checksums = foreach ($name in 'BaconTask.exe', 'bacon-task-source.zip') {
    $hash = (Get-FileHash -LiteralPath (Join-Path $dist $name) -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $name"
}
$checksums | Set-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt') -Encoding ascii
$checksums
