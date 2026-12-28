Wayfire Engine, made with ♥ by Roney Dsilva
https://github.com/roney492/wayfire-engine

ON LINUX
Run ./valley and ./wayfire in a terminal here. The demo needs a Vulkan driver. The Linux build is
checked automatically and has not been played by a person yet: tell us what goes wrong.

PLAY (Windows)
Double-click valley.exe. Keep it beside the assets and textures folders.
If Windows SmartScreen stops it: "More info", then "Run anyway".
If nothing happens, run  valley.exe 2> error.txt  in a terminal here and read that file.
It needs 64-bit Windows 10 or 11 and a graphics card with Vulkan or DirectX 12.

  W A S D   walk              Shift   run
  Space     jump              mouse   look round
  E         knock at the cabin's door
  Esc       leave

THE WAYFIRE TOOL
wayfire.exe is used from a terminal: wayfire --help
It starts games and lets a coding agent play them. Making a game needs Rust
(https://rustup.rs). Put this folder on your PATH so that an agent finds the tool.

LICENCES
LICENSE   the engine, Apache 2.0
NOTICE    its copyright
OFL.txt   the built-in font, Fira Sans Medium
THIRD-PARTY.txt and THIRD-PARTY-rust-std.html   what others wrote that the programs are built from
The pictures, models and sounds are CC0: see assets/rogue/CC0.txt and
assets/sounds/SOURCES.md.
