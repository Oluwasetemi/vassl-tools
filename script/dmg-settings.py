# dmgbuild settings for the macOS disk image: a Finder window showing the app, an arrow and the
# Applications folder. Used by script/bundle-macos.sh, which passes `app`, `background` and `icon`
# with -D. Icon positions must agree with script/dmg-background.swift.
import os.path

# dmgbuild provides `defines` when it runs this file.
app = defines["app"]  # noqa: F821
app_name = os.path.basename(app)

format = "UDZO"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = defines["icon"]  # noqa: F821
# dmgbuild also picks up the @2x file beside this one.
background = defines["background"]  # noqa: F821

window_rect = ((200, 160), (660, 420))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False

arrange_by = None
icon_size = 128
text_size = 13
icon_locations = {app_name: (170, 240), "Applications": (490, 240)}
