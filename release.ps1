# Publie une version : tag → build CI Windows → release dans NeyRoxWZ/traverse (public).
# La version Mac est ajoutée ensuite depuis un Mac : ./scripts/build-mac.sh --publish
# Usage : .\release.ps1 (utilise la version de Cargo.toml)
$ErrorActionPreference = "Stop"
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$tag = "v$version"

git tag $tag
git push origin main $tag

Write-Host "Attente du build $tag…"
Start-Sleep -Seconds 10
$run = gh run list --workflow build.yml --branch $tag --limit 1 --json databaseId --jq ".[0].databaseId"
gh run watch $run --exit-status
Write-Host "Windows publié : https://github.com/NeyRoxWZ/traverse/releases/tag/$tag"
Write-Host "Reste la version Mac : sur le Mac, git pull && ./scripts/build-mac.sh --publish"
