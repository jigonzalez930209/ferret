# smithay-clipboard, for Ferret

The [original](https://github.com/smithay/smithay-clipboard) 0.7.3, which egui uses for text on
Wayland, with one change: it does not open a `wl_data_device` of its own.

GNOME tells only one device of each program what is dragged over it and what is copied: the last
one that was made. With this one, the `winit` of Ferret (`vendor/winit`) got nothing, and files of
other programs could be neither dropped nor pasted. The text now goes through that of `winit`, and
only the selection of the middle button is still done here.

`scripts/desktop/check.py share` sees it.
