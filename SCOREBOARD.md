# Scoreboard: Wayfire Engine against Godot and Unreal

The aim is to beat both. A row counts as won only when it has been measured or can be shown.

Measured 25 December 2026 on a GTX 1650 with 15.3 GB RAM, against Godot 4.6.3, on the same scene: a 512 x 512
ground, four ground textures, six crates, a sun with shadows. Memory means committed memory.
The Godot scene is in [bench/godot](bench/godot), and [bench/measure.ps1](bench/measure.ps1) takes the figures.

| What | Wayfire | Godot | Ahead |
|---|---|---|---|
| Memory, physics-only test with no window | 28 MB | 343 MB (editor program, `--headless`) | Wayfire |
| Memory, game in a window | 424 MB | 883-1,026 MB release build, 917-944 MB editor build | Wayfire |
| Size of the program | 11 MB | 105 MB release build, 172 MB editor | Wayfire |
| Scripted test that reports what is on screen, in text | built in | written by hand for each test | Wayfire |
| Reports things going into each other | built in (over 3 cm for 3 frames) | written by hand | Wayfire |
| Code change to running game | about 3 s for game code, 14 s for engine code | scripts need no compile | Godot |
| Lighting and effects | one sun, shadows within 40 m | global illumination, ambient occlusion, fog, more | Godot |
| Characters and animation | a capsule | skinned characters, IK, ragdolls | Godot |
| Model files | none, shapes and ground only | glTF, FBX and others | Godot |
| Sound, menus, gamepad, saving | none | all | Godot |
| Editor | none | full | Godot |
| Platforms | Windows only tested | desktop, mobile, web | Godot |

**Unreal:** not installed here and not measured. It is far ahead on lighting, geometry detail, animation and tools.

**Read the memory rows with care:** Wayfire Engine does far less than Godot, so its numbers will rise as features are added.
Run these rows again after each one.

## Next rows to take, in order

1. Load glTF models, so rocks and houses appear.
2. Skinned characters and walking animation, so a real character replaces the capsule.
3. Better light: shadows further out, ambient occlusion, grass.
4. Sound and gamepad.
