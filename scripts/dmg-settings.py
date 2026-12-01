# Mise en page du .dmg (dmgbuild) : fond personnalisé, Traverse à gauche, Applications à droite.
import os
app = defines.get("app", "dist/Traverse.app")  # noqa: F821 (fourni par dmgbuild)
bg = defines.get("bg", "build/dmg-bg.tiff")  # noqa: F821

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon_locations = {os.path.basename(app): (170, 205), "Applications": (490, 205)}
background = bg
window_rect = ((200, 140), (660, 428))
default_view = "icon-view"
icon_size = 112
text_size = 13
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
