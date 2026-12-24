# Wordsplice guide

## Install

1. Download the installer from [Releases](https://github.com/fabwaseem/wordsplice/releases).
2. If the release has a `SHA256SUMS.txt`, compare it with the result of this command:

   ```powershell
   Get-FileHash .\Wordsplice_0.1.0_x64-setup.exe
   ```

3. Start the installer. It is not signed, so Windows may say that it protected your PC. Choose **More info**, then **Run anyway**, if the checksum matches.

It installs for your account only. If Windows lacks WebView2, the installer gets it from Microsoft.

## Your first episode

To look around first, open the sample episode on the first screen.

1. **Bring in the recording.** Press Ctrl+I or drop files on the window. One file for each person works best. Ctrl+R records instead.
2. **Get a speech model.** The app asks once. "Quick, English" is a good start. You can already play and cut while the words are being found.
3. **Cut.** Select words and press Delete. Ctrl+Z takes it back. Press X to see the cut words and R to restore them.
4. **Tidy.** The Tidy panel lists filler words, long pauses and repeats. Untick what should stay, then press Ctrl+Enter.
5. **Hear the doubtful joins.** Press F8. Enter approves a join, T tries another place, B brings the words back. Strict asks about more joins. Shift+F8 plays all of them.
6. **Add music and chapters.** Music has a panel of its own. Press C to start a chapter.
7. **Export.** Press Ctrl+E. "Everything, in a folder" makes the audio, transcript, subtitles, chapters and show notes together.

For the next episode, choose "Start the next episode". It keeps the voices, music, loudness and links.

Press F1 for all shortcuts and Ctrl+K to search every command.

## Your data

Projects, sounds and speech models are in `%LOCALAPPDATA%\app.wordsplice.desktop`, unless you choose another folder in Settings. They are not encrypted.

The app saves as you work and keeps versions. To move a project to another computer, save it as a project file.

Nothing is sent anywhere. The app goes online only when you download a speech model. The files come from huggingface.co and are checked before use.

## Questions

**Which languages work?** The app offers English models and models for many languages. Only English was tested, and the list of filler words is made for English.

**A filler word was not found.** The speech model sometimes leaves out an um. It cannot be cut by its word then.

**A word is cut a little early or late.** Click it and press E to move its edges.

**Can it separate people who talk at once?** Not on one track. Record a track for each person.

**My player shows no chapters in the M4A file.** Some players read another kind of chapter. The chapter list is exported beside the file.

**Does it look for updates?** No. New versions are on the Releases page.

## Development

The app is Rust with Tauri 2 in `src-tauri`, and React with TypeScript in `src`. Sound, transcription and the judge of joins are in `src-tauri/src/core`. Projects are kept in SQLite. Everything that belongs to Windows is in `src-tauri/src/platform`.

| Check | Command |
|---|---|
| Types, lint, unit tests | `pnpm typecheck`, `pnpm lint`, `pnpm test` |
| Rust, in `src-tauri` | `cargo clippy --all-targets -- -D warnings`, `cargo test` |
| Copyright headers | `node scripts/headers.mjs` |
| Licences of everything shipped | `node scripts/licences.mjs`, after changing dependencies |
| The real app | `pnpm dev`, then `cargo build` in `src-tauri`, then `pnpm e2e` |

Tests that need speech read it from `.fixtures`, which is not in the repository. `scripts/make-speech.py` makes it with Kokoro. No real person was recorded.

Debug builds never open a real microphone. They play `track0.wav` and `track1.wav` from the folder in `WORDSPLICE_FIXTURE_DIR`.

| Variable | Effect |
|---|---|
| `WORDSPLICE_DATA_DIR` | Use another data folder |
| `WORDSPLICE_QUIET` | Play without a sound device |
| `WORDSPLICE_LOG` | Log filter, such as `wordsplice_lib=debug` |
| `WORDSPLICE_DIALOG_DIR` | Answer file dialogs from this folder, in debug builds |

`whisper-rs-sys` is in `src-tauri/vendor`, so a build needs no LLVM and whisper.cpp is optimised under Visual C++.
