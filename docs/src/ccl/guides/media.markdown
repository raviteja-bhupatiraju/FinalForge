# Animation, Lottie and video

Three kinds of moving pictures: animated images in the `Image` control,
Lottie animations in a `LottieView`, and audio and video in a
`MediaPlayer`. All of them follow one rule: they move only while they are
on screen. A control on a hidden page, or on a minimized window, holds
where it is and costs no CPU; it carries on when it is shown again.

The **Media** page of the Component Gallery has one of each.

## Animated images

An `Image` plays an animated GIF, PNG (APNG) or WebP when `Animate` is
`True`. The file is stored in the form as it is, so it plays in the
designer's saved form exactly as in the program.

| Property / method | What it does |
|---|---|
| `Animate` | Plays the animation (the first frame shows otherwise). |
| `LoopCount` | `0`: as many times as the file says; `-1`: for ever; `n`: n times. |
| `Play`, `Pause`, `Stop` | Start or resume, hold, go back to the first frame. |
| `OnAnimationEnd` | The last loop has played. |

Each frame shows for as long as the file says; a late frame is skipped
rather than slowing the animation down. Animations keep playing when
Windows' animations are turned off: they are content, not decoration.

The decoders are pure Rust and behind features: `image-gif` and
`image-png` (both in `images`), `image-webp`. On Windows a program
without them still plays GIFs through WIC.

From code, `ccl::picture::decode_animation` gives every frame with its
delay and the loop count, and `ccl::codecs::gif::encode_animation`,
`ccl::codecs::png::encode_apng` and `ccl::codecs::webp::encode_animation`
write animations (the gallery makes its spinners that way).

## Lottie

A `LottieView` plays a Lottie animation: the Bodymovin JSON that After
Effects and LottieFiles export. Paste the JSON into `Animation` (or call
`load_from_file`); `AutoPlay`, `Loop` and `Speed` say how it plays,
`Stretch`, `Proportional` and `Center` how it fits, and `OnComplete`
fires at the end of an animation that does not loop. From code, `play`,
`pause`, `stop`, `set_frame` and `set_progress` control it.

The animation is drawn at the screen's resolution, so it is as sharp at
200 % as at 100 %. Shapes, solid and gradient fills and strokes, trim
paths, repeaters, precomps, layer opacity, masks and mattes are drawn;
raster image layers and blend modes other than normal are not yet. With
reduced motion an animation does not start by itself (`play` still
starts it). In the designer an empty `LottieView` shows a small sample
animation.

The feature is `lottie`. It uses [velato](https://github.com/linebender/velato),
Linebender's Lottie model and renderer, without its GPU back end:
velato says what to draw and CCL rasterizes it into the control.

| | Release program, measured |
|---|---|
| Size | about +870 KB (4.19 MB to 5.08 MB for a program with every class) |
| Compile time | about 20 s of CPU, once (velato 12.5 s, serde_json and serde 8 s, peniko and color 1 s); a release build took 13 s longer |

The alternatives were weighed: rlottie needs a C++ compiler and CMake in
every build and is LGPL; vello (velato's own renderer) needs a GPU scene
graph that CCL's native GDI and Cairo canvases do not have; a player of
our own would not handle trim paths, repeaters, precomps and mattes.

## Video and audio

A `MediaPlayer` plays audio and video through the operating system's
media stack: Media Foundation on Windows, GStreamer 1.x on Linux. Nothing
is linked in: Windows' `mfplay.dll` and the GStreamer libraries are
loaded when a file is opened, and a Linux machine without GStreamer gets
a clear message in the control ("Video playback needs GStreamer 1.x
(libgstreamer-1.0.so.0), which is not installed") and an `OnError`
instead of a crash. The feature is `media-player`.

| Property | What it does |
|---|---|
| `FileName` | A file or a URL; it opens when the program runs (never in the designer). |
| `AutoPlay` | Starts playing once the file is open. |
| `Loop` | Starts over at the end (without `OnEnded`). |
| `Volume`, `Muted` | 0 to 100, and mute. |
| `ShowControls` | The transport bar: play/pause, position slider, time, mute. |
| `Stretch` | Fill the control instead of keeping the picture's shape. |

At run time `State` (`msClosed`, `msOpening`, `msStopped`, `msPlaying`,
`msPaused`, `msEnded`, `msError`), `Position` (milliseconds; setting it
seeks), `Duration` and `ErrorText` tell where it is; `play`, `pause`,
`stop`, `seek` and `close` control it from code. Events: `OnEnded`,
`OnError`, `OnPositionChanged`, `OnStateChange`.

The transport bar is drawn by CCL in the style's colors (light, dark,
high contrast). With the focus on the player, Space or K plays and
pauses, Left and Right seek 5 seconds, Home and End go to the ends, Up
and Down change the volume and M mutes. Screen readers hear a pane with
a play button, a position slider and a mute toggle.

The player asks the engine for its position four times a second while it
plays on screen, once a second while it plays hidden (to notice the end),
and not at all while it is paused, stopped or closed.

On Windows the picture goes into a window of its own over the control
(Media Foundation's MFPlay player); Media Foundation needs a sound device
to play, and says so through `OnError` when there is none. On Linux the
GStreamer `playbin` plays the file; until the GTK widgetset hands out
native window handles, the video opens in GStreamer's own window (the
sound plays either way).

Another engine plugs in through the `ccl::media::MediaBackend` trait:
`MediaPlayer::set_backend` for one player, `ccl::media::set_backend_factory`
for all of them (the tests use a fake engine that way).
