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

1. **The video behind the player.** The GPU alone takes 115 ms, with only 8 draws: it is not what is drawn but how. 16 of
   its 20 passes are of filters, and the player has the blurred copies of the video that melt its edges (`glow_` and
   `Mirrors` in `Source/Artwork.cpp`). Until the video comes the middle frame takes the GPU 13 ms, so the rest of the
   player fits. To know: how much of it is the blur and how much is reading the video. To try: the blur at a smaller size,
   or once for each picture of the video and not for each frame. The CPU also takes 26 ms in the final encoding (`fin`)
   there, and 1 to 3 in the rest.
2. **The sidebar.** The GPU takes 37 ms, twice what a page does.
3. **Pages, up and down.** The GPU is near, 18 ms, but the CPU jumps: analysis from 7 to 22 ms and composition from 2 to 16,
   as new covers and words come in.

The times of `pres` in the log (59 ms with the video) are most likely the wait for the GPU, and not work.

## How it was measured

With the arrows of the remote, over `adb`. Frames from `dumpsys SurfaceFlinger --latency` of the app's `SurfaceView`, without
the pauses of 400 ms or more. The rest from the engine: `setprop debug.morphglass.frame_log 1` and
`logcat -s LIGHTMORPH_ANDROID_FRAME`, which does not make it slower (8.7 with and without). It was one run of each, from 5 to
14 seconds. A long list was not measured: the account has one song.
