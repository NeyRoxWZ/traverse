cask "traverse" do
  version "0.6.25"
  sha256 "0d730c86fb59523dab8f1f02b04f3685514c8e0eac793449000dba8cedb8c80e"

  url "https://github.com/NeyRoxWZ/traverse/releases/download/v#{version}/Traverse-macos.dmg"
  name "Traverse"
  desc "Share a mouse and keyboard between computers"
  homepage "https://neyroxwz.github.io/traverse/"

  auto_updates true
  depends_on macos: ">= :ventura"

  app "Traverse.app"
end
