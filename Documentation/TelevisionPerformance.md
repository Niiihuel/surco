# How fast Surco is on a television

What to polish in the engine, with what each frame took on a real and slow television, to compare with later.

- **2026-12-30**, Surco `a7d93b3` of GitHub (32 bits, release), Morphglass `54b31c2`, Lightmorph `7dbcee8`.
- Philco 4K (KTC, `merak`), Android 14, Mali-G52, 1.8 GB, only `armeabi-v7a`. The window is 1920×1080 at 60 Hz: 16.7 ms a frame.

| What moves | Frames a second | Frame, middle / 95% | GPU, middle / 95% | Passes | Draws |
|---|---|---|---|---|---|
| Welcome, the word that is written | 29–31 | 33 / 50 ms | not measured | | |
| Home, along a row | **45** | 17 / 33 ms | 14 / 31 ms | 4 | 27 |
| Home, up and down | **28** | 33 / 67 ms | 18 / 24 ms | 8 | 59 |
| Sidebar, opens and closes | **24** | 33 / 67 ms | 37 / 40 ms | 10 | 92 |
| Player opens, until its video is here and after | **23** | 17 / 133 ms | 13 / 128 ms | 3–45 | 9–103 |
| Player closes (10 frames only) | **12** | 100 / 167 ms | 96 / 171 ms | 32 | 85 |
| Player, with its video | **8.7** | 117 / 117 ms | 115 / 116 ms | 20 | 8 |
| Player, with its video and the words | **7.7** | 133 / 150 ms | 128 / 132 ms | 46 | 41 |
| Nothing moves | 0 | | | | |

The menus together (rows, pages, sidebar and a short list) are at **34** a second, and the player with its video at **8.3**.

## What to look at, the most first

1. **The video behind the player.** What costs is each pass of a filter, about 4 ms, and not its size. See below what was
   taken away. What is left is the dark copy of the video (`glow_` in `Source/Artwork.cpp`): 8 passes for half a megapixel,
   30 ms. Without it the player goes at 24 a second, but the video ends in a line. To draw it 8, 12 or 16 times smaller, and
   not 4, takes as many passes. To try in the engine: fewer passes for a blur of a small layer, and its colors in the last.
2. **The sidebar.** The GPU takes 37 ms, twice what a page does.
3. **Pages, up and down.** The GPU is near, 18 ms, but the CPU jumps: analysis from 7 to 22 ms and composition from 2 to 16,
   as new covers and words come in.

The times of `pres` in the log (59 ms with the video) are most likely the wait for the GPU, and not work.

## The video of the player, by parts

The same song with its words, 8 seconds of each, 2026-12-30, on the same television.

| What is drawn | Frames a second | GPU, middle | Passes |
|---|---|---|---|
| All, as in `a7d93b3` | 8.0 | 125 ms | 22 |
| Without the mirror images that the video covers | 11.8 | 85 ms | 15 |
| And without the blur of the whole stage | **14.0** | 71 ms | 14 |
| And without the dark copy (it looks bad: not done) | 24.0 | 41 ms | 4 |
| What was kept, with the edges of the size that a computer has | **13.4** | 75 ms | |

A long name that moves in the bar of a page that is still: 60 a second, 12 ms of GPU.

## How it was measured

With the arrows of the remote, over `adb`. Frames from `dumpsys SurfaceFlinger --latency` of the app's `SurfaceView`, without
the pauses of 400 ms or more. The rest from the engine: `setprop debug.morphglass.frame_log 1` and
`logcat -s LIGHTMORPH_ANDROID_FRAME`, which does not make it slower (8.7 with and without). It was one run of each, from 5 to
14 seconds. A long list was not measured: the account has one song.
