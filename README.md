<p align="center"><img src="assets/logo.svg" width="112" alt=""></p>
<h1 align="center">Wordsplice</h1>
<p align="center">Edit podcasts by editing the words.</p>
<p align="center">
  <a href="https://github.com/fabwaseem/wordsplice/actions/workflows/ci.yml"><img src="https://github.com/fabwaseem/wordsplice/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/fabwaseem/wordsplice/releases"><img src="https://img.shields.io/github/v/release/fabwaseem/wordsplice" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-AGPL--3.0--only-68402A" alt="Licence: AGPL-3.0-only"></a>
</p>

![A transcript on brown tape. White and yellow slashes mark the joins, and a panel lists three joins that need an ear.](docs/screenshots/joins.png)

Wordsplice is a podcast editor for Windows where the transcript is the tape. Cut a word and its sound goes with it. It then says which of the joins might be heard, and plays only those, so you do not have to listen to the whole episode again.

Everything happens on your computer. There is no account and no upload.

## What it does

- **Turns speech into words** with Whisper models that run on your computer.
- **Cuts, moves and restores words.** Your recording itself is never changed.
- **Judges every join.** Each cut is placed where it is hardest to hear. Press F8 to hear only the doubtful ones, and approve them, try another place or bring the words back.
- **Tidies up.** Filler words, long pauses, repeats and second attempts are listed for you to tick.
- **Records** a microphone and the sound of the computer as separate tracks.
- **Mixes** voices and music, with ducking, fades, volume curves and chapters.
- **Cleans up voices** and sets the loudness to -16 or -14 LUFS with a true peak limit.
- **Exports** WAV, FLAC, MP3 and M4A, transcript, subtitles, chapters, show notes and short video clips, or everything in one folder.

| Tidy lists what could go | Clean-up for each voice |
|---|---|
| ![A list of filler words and long pauses with ticked boxes](docs/screenshots/tidy.png) | ![Presets, sliders and an equaliser for one voice](docs/screenshots/voices.png) |

![The export window with formats and text files](docs/screenshots/export.png)

The pictures show the sample episode. Its voices are generated.

## Get it

Download the installer from [Releases](https://github.com/fabwaseem/wordsplice/releases). It is not signed, so Windows warns before it starts. The [guide](docs/GUIDE.md) shows how to check the file, and explains the first steps.

| System | Status |
|---|---|
| Windows 10 22H2 and Windows 11, 64-bit | Supported. Finding words needs a processor with AVX2 |
| Linux | Not supported yet; contributions are welcome |
| macOS | Not supported yet; contributions are welcome |

Playing, recording and the MP3, M4A and MP4 encoders use parts of Windows. Those are what a port has to replace.

## Good to know

- This is a first release. It was tested with generated English speech. Real rooms, accents and other languages are untested, and no outside person has tried it yet.
- The judge of joins misses some. In our tests it found about half of the badly placed cuts, and more than eight in ten with Strict turned on. Listen before you publish.
- Only words that the speech model wrote down can be cut. Whisper leaves out some ums.

## Privacy

No telemetry. Recordings and transcripts never leave your computer. The app goes online only to download a speech model you choose, from huggingface.co. Links open in your browser when you click them.

## Build it

You need Rust 1.95 or newer, Node 24 with pnpm, Visual Studio Build Tools with C++, and CMake.

```powershell
pnpm install
pnpm tauri dev
```

`pnpm tauri build` makes the installer. The [guide](docs/GUIDE.md#development) lists the checks.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). For questions, see [SUPPORT.md](SUPPORT.md). Report security problems [privately](SECURITY.md).

## Licence

Copyright (C) 2026 [Waseem Anjum](https://fabwaseem.com/). Free software under [AGPL-3.0-only](LICENSE), without any warranty. The parts made by others are listed in [THIRD-PARTY.txt](src-tauri/THIRD-PARTY.txt).
