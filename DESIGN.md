# Wordsplice design

A tape-editing bench. For decades spoken radio was edited by marking tape with a red grease pencil, cutting it with a razor blade in a steel block and joining the ends with white splicing tape. Wordsplice puts words on that tape.

## Signature

**The transcript is tape.** Every line of the script is a strip of oxide-brown tape lying on a cream bench, with the words on it in cream. Where something was removed, the strip has a slanted white splice, as a real 45 degree join looks. Words marked for removal carry a red grease-pencil stroke. Play, and a steel head runs along the strip.

Everything else stays quiet: flat cream surfaces, steel for things you press, no gradients for decoration, no cards.

## Joins

A splice is white where the app expects nobody to hear it, and yellow under a grease-pencil dot where a person should listen. Colour is never the only sign: the dot, the words in the panel and the name read to screen readers say the same. Listening through shows one join at a time with the reasons for doubt and one key for each answer.

## Colour

| Token | Day bench | Night bench | Used for |
|---|---|---|---|
| bench | `#E9DABB` | `#1B130E` | The surface everything lies on |
| tray | `#F5EAD3` | `#271C15` | Panels, dialogs, menus |
| ink | `#2B1810` | `#F3E4CB` | Text |
| ink-2 | `#6B4E3A` | `#BFA88C` | Quieter text |
| oxide | `#68402A` | `#5E3B28` | Tape |
| tape-ink | `#FFF3DC` | `#F8E9CF` | Words on tape |
| steel | `#C5CBCC` | `#3B4346` | Transport, cutting block, buttons |
| steel-ink | `#1F2A2E` | `#E4EAEA` | Text on steel |
| grease | `#BE1E14` | `#FF7A66` | Cuts, and only cuts |
| splice | `#F4F7F6` | `#E3E9E9` | Joins |

Red never means "error" or "delete this file" alone: those carry words. The recording light is the one other red thing.
Voices are told apart by name and by a coloured leader (the plastic end of a tape): blue `#2F6690`, green `#4F7A3A`, plum `#7B4B86`, ochre `#A66A00`.

## Type

Bricolage Grotesque only, bundled through `@fontsource-variable`, OFL. Its narrow, slightly irregular letters look like labels on tape boxes.

| Role | Size / line | Weight |
|---|---|---|
| Script on tape | 17 / 42 (user can choose 15 to 21) | 480 |
| Panel title | 16 / 22 | 650 |
| Body, controls | 13 / 18 | 450 |
| Small | 12 / 16 | 450 |
| Clock | 28 / 32 | 600, tabular |

Sentence case everywhere. No all-caps labels.

## Space, shape, size

- 4 px grid. Controls 28 px (small), 32 px (normal). Toolbar 44 px, title bar 36 px.
- Radius: 2 px on tape and timeline pieces (tape is cut, not moulded), 5 px on steel buttons and fields, 8 px on dialogs.
- Left aligned throughout. Numbers right aligned with tabular figures.
- One shadow, for things that lie above the bench: menus and dialogs.

## Motion

120 to 200 ms, ease-out, only where something changed place: a splice closing, a panel opening, a message arriving. Typing, selecting and playing never animate. With reduced motion everything is instant.

## Layout

```
title bar      project, saved or not, window buttons
tool strip     add, cut, restore, undo, chapter, find       export
script on tape                              | panel: Joins, Tidy, Voices, Music, Notes
transport: clock, play, speed               loudness
timeline: chapters, one lane a voice, music lanes, cuts as red marks
```

Smallest window 900x600. The side panel can be resized and hidden, the timeline hidden. Lanes are 34 px, and 56 px when the window is 1100 px tall or more.

## High contrast

With a Windows contrast theme the panels take the system colours, chosen things the system highlight, and buttons get outlines. Tape, waveforms and splices keep their own colours, because there they carry meaning, and each strip gets an outline.
