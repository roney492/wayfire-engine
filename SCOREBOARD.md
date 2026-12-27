# Scoreboard: Wayfire Engine against Godot and Unreal

The aim is to beat both. A row counts as won only when it has been measured or can be shown.

Measured 25 December 2026 on a GTX 1650 with 15.3 GB RAM. Memory means committed memory.
The Godot scene is in [bench/godot](bench/godot), and [bench/measure.ps1](bench/measure.ps1) takes the figures.

## Against Godot, on the same scene

A 512 x 512 ground, four ground textures, six crates, a sun with shadows, against Godot 4.6.3. These were
measured on the engine's first version (commit d19031b) and have not been repeated since the engine grew.

| What | Wayfire | Godot | Ahead |
|---|---|---|---|
| Memory, physics-only test with no window (27 December) | 90 MB, up from 28 MB as features arrived | 363 MB (editor program, `--headless`) | Wayfire |
| Memory, game in a window | 424 MB | 883-1,026 MB release build, 917-944 MB editor build | Wayfire |

## The valley as it is now

About 1.2 million triangles at the start: thousands of trees and rocks, grass, water and an animated character.
Godot has not been measured on this scene.

| What | Wayfire |
|---|---|
| Game in a 1280x720 window (1600x900 pixels at 125% screen scaling) | 60 fps (vsync), 871-932 MB |
| First frame, when meshes and pictures are loaded | 1.3-1.4 s, before the splash screen; the clock now starts as the window is made, not yet re-measured |
| A frame drawn with no window (`stats`), 4 samples a pixel as the window draws | 13-17 ms at 1280x720, 15-17 ms at 1600x900, 18-21 ms at 1920x1080, over five runs on a PC in use (the 6-7 ms written before was 1 sample a pixel) |
| Memory, physics-only test with no window (27 December) | 140 MB |
| Memory, test with `look` or `shot` | 591 MB |
| Light that comes off things (27 December), the same frame without and with it, the card otherwise idle | 9.5 and 12.4 ms at 1280x720, 13.2 and 17.3 ms at 1920x1080; of that the rays take 1.8 ms at either size |
| Its memory (27 December) | none in a physics-only test (147 MB without and with it); a test with a picture commits 673-679 MB without and 723-747 MB with it |

## Features

| What | Wayfire | Godot | Ahead |
|---|---|---|---|
| Size of the program | 14 MB | 105 MB release build, 172 MB editor | Wayfire |
| Scripted test that reports what is on screen and what a frame costs, in text | built in, sound included | written by hand for each test | Wayfire |
| Reports the player or a loose thing going into something | built in (over 3 cm for 3 frames), and a posed character's hands and head into bodies and things; what pops, floats or is waded into | written by hand | Wayfire |
| Code change to running game | about 11 s for game code, 45 s for engine code | scripts need no compile | Godot |
| Lighting and effects | sun and sky light, light that comes off what it falls on (one kind, always worked out as the game runs; leaves, glass, people and glows throw none), normal maps, roughness, metalness and glow, shadows to 220 m, ambient occlusion, haze, anti-aliasing, lamps indoors, glass, day and night | global illumination, reflections, bloom and more | Godot |
| Characters and animation | skinned characters posed by the game on the graphics card (the example game retargets a recorded walk and run that are not in the repo, and fits the legs to slopes); no glTF animation playback | blend trees, IK, ragdolls | Godot |
| Model files | glTF | glTF, FBX and others | Godot |
| Sound and gamepad | named sounds placed left or right, loops, one gamepad | mixing buses, effects, 3D audio, many pads | Godot |
| Menus, HUD and saving | text, rectangles and pictures; a game lays out its own menus and writes its own save | UI controls, themes, layout editor | Godot |
| Editor | none | full | Godot |
| Platforms | Windows; Android tried on one phone; Linux only in automatic checks | desktop, mobile, web | Godot |

**Unreal:** not installed here and not measured. It is far ahead on lighting, geometry detail, animation and tools.

## Next rows to take, in order

1. Ragdolls and other joints, blending between animations.
2. More model formats and platforms.
3. Reflections of the scene, bloom, and glows that light what is round them.
4. Memory: bring the window back down as features arrive.
