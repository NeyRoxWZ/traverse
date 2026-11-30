# Publie une version : tag → build CI Windows → release publique dans traverse-releases.
# La version Mac est ajoutée ensuite depuis le Mac : ./scripts/build-mac.sh --publish
# Usage : .\release.ps1            (utilise la version de Cargo.toml)
$ErrorActionPreference = "Stop"
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$tag = "v$version"
$public = "NeyRoxWZ/traverse-releases"

git tag $tag
git push origin main $tag

Write-Host "Attente du build $tag…"
Start-Sleep -Seconds 10
$run = gh run list --workflow build.yml --branch $tag --limit 1 --json databaseId --jq ".[0].databaseId"
gh run watch $run --exit-status

$dist = Join-Path $env:TEMP "traverse-dist-$tag"
Remove-Item -Recurse -Force $dist -ErrorAction SilentlyContinue
gh release download $tag --repo NeyRoxWZ/traverse --dir $dist
$files = Get-ChildItem -Recurse -File $dist | ForEach-Object { $_.FullName }
$need = "Traverse-windows-x64.exe", "Traverse-windows-x64.exe.sha256"
$missing = $need | Where-Object { -not (Test-Path (Join-Path $dist $_)) }
if ($missing) { throw "Fichiers manquants : $($missing -join ", ")" }
gh release create $tag @files --repo $public --title "Traverse $tag" --notes "Traverse $tag"
Write-Host "Publié : https://github.com/$public/releases/tag/$tag"
