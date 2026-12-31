# Flüsterpost

Local dictation for macOS and Ubuntu: press a shortcut, speak, and the text appears at the cursor.
Speech recognition runs on the computer. The app has no network code.

Status: first version for Ubuntu, not yet tested on a real desktop. The Mac app does not exist yet.
"Open" marks what is not decided, "To test" what is not proven.

## Installation on Ubuntu

```
sudo apt install ./fluesterpost_VERSION_amd64.deb
log out and in
gnome-extensions enable fluesterpost@gabweb.github.io
Ctrl+Alt+S      the first time, it says where to get the model
```

Update without root: the zip has the extension and the core. It goes to the home folder, before the installed version:

```
gnome-extensions install --force fluesterpost_VERSION.zip
log out and in
```

Back to the version of the `.deb`: delete `~/.local/share/gnome-shell/extensions/fluesterpost@gabweb.github.io`, log out and
in. Do this also before a newer `.deb`, because the copy in the home folder hides it.

Settings: `gnome-extensions prefs fluesterpost@gabweb.github.io`. Problems: `journalctl --user -b -g -i fluesterpost`.

## Goals

- Dictate into any text field, above all into terminal programs such as OpenCode.
- Show the text while the person speaks.
- Fully offline. No account, telemetry or update check.
- Ready-made downloads for people who do not build software.

Not planned: Windows, X11 sessions, other desktops than GNOME, voice commands, changes to the text by an LLM.

## Systems

| | Supported |
|---|---|
| macOS | Apple Silicon. Open: oldest version |
| Ubuntu | 24.04 (GNOME 46), Wayland, x86-64 |

## Behavior

```
shortcut
  model missing               → model window, see "Model"
  no text field has the focus → short message, the microphone stays off
  password field              → the same
  else                        → record, show the preview

while it records
  shortcut, stop button → stop, final text, insert at the cursor
  Esc, X button         → drop the recording; the program with the focus does not get the Esc key

final text
  same focus as at the start  → insert
  focus changed               → insert nothing; keep the text in the preview, with "Copy"
  no speech                   → short message, insert nothing
```

- The shortcut is configurable. Default on both systems: Ctrl+Alt+S (Mac: Control+Option+S), S for speech.
  One hand can press it. Not Ctrl+Alt+Space: macOS uses it to change the input source.
- The language is detected (`auto`), also for mixed German and English.
- Open: maximum length of a recording. Proposal: 10 minutes.

### Text fields

- Some programs do not report their text fields. The user can add a program to a list: the app then always
  accepts it as a text field and pastes the text with Ctrl+V. The message about the missing field shows its name.
- A change to another field in the same window is not noticed: the text goes to the new field.
- A terminal counts as one text field. The app cannot know if the program in it waits for input, or if it asks for
  a password.
- The same is true for the panes of a multiplexer such as Herdr: the text goes to the pane that is active at the end
  of the recording, and the app does not see a change of the pane.

### Inserted text

- Only the final text, because partial words can change. A space follows it, for the next dictation.
- Always one line, without a line break at the end: it never sends a command or a prompt.
- Typed, not pasted, where the system permits it. If only a paste is possible, the app restores the text in
  the clipboard, but not a picture.

### Preview

An overlay above all windows. It never takes the focus. It names the shortcut and Esc, and has a stop and an X button.

```
safe text       bright
rest            darker, because it can still change
new or changed  the word gets brighter from zero
listening       moving dots at the end of the text
long text       only the last 60 words
level           follows the loudness of the voice
```

New text comes for each 0.96 s of speech.

## Model

[Cohere Transcribe 2](https://huggingface.co/CohereLabs/cohere-transcribe-2.0), Apache 2.0, from the page of its maker.
The app does not download it:

```
model window            missing files, address of the page, [Open Model Folder], [Open Model Page]
  page                  → the user downloads the files with the browser
  files in the folder   → the app compares their checksums, then makes 8-bit weights for this CPU
  ready                 → the app offers to delete the downloaded files
```

- Files: `model.safetensors`, `config.json`, `tokenizer.json`; 4.3 GB. Prepared: 2.3 GB. The setup needs 7 GB of free disk.
- The app knows the checksums of one revision. If the page has a newer one, the app refuses it and says so.
- The prepared model is not in the releases: it depends on the CPU, and GitHub accepts at most 2 GiB for a file.

## Privacy and network

- Audio stays in memory and is deleted after the final text.
- Logs contain no audio and no text.
- The app opens no network connection. On Linux, the kernel enforces it, see
  "Processes". Open: the method for macOS.

## Architecture

```
 shortcut, focus, insert, overlay              the same on both systems
+--------------------------------+          +---------------------------------+
| macOS:  native app             |  events  | core (Rust)                     |
| Ubuntu: GNOME Shell extension  | <------> | microphone, Quill, preview      |
+--------------------------------+          | rules, model files, settings    |
                                            +---------------------------------+
```

| | macOS | Ubuntu |
|---|---|---|
| Shortcut | system hotkey | extension |
| Find the text field | Accessibility API | extension, from the input method of GNOME |
| Insert | typed key events, else paste | extension, through the input method |
| Overlay | floating panel | drawn by the extension |
| Permissions | microphone, accessibility | extension enabled by the user |

Ubuntu needs an extension: on Wayland, a normal program can not place a window above others, and GNOME 46 has no
portal for global shortcuts.

### Quill

[Quill](https://github.com/MrFruitDude/quill-asr) (Apache 2.0) is the speech engine. This repo contains no Quill source:
Cargo gets it at a fixed commit and builds it.

- Proposed first commit: `3214181245083fb69a4d678b93f53e7742509781`. It stops endless repeats, which older ones do not.
  Read the code before we use it, and the changes before each new commit.
- Each release contains the `LICENSE` and `NOTICE` of Quill.
- The build breaks if the Quill repo goes away. Open: private mirror.

### Core

The part of the system starts `fluesterpost-core` and keeps it running. Each message is one line of JSON.

```
→ {command: "start", id}      ← {event: "recording", id}      the first sound came
→ {command: "stop"}           ← {event: "level", id, value}   0 to 1, each 0.1 s
→ {command: "cancel"}         ← {event: "partial", id, settled, open}
→ {command: "delete-download"}← {event: "final", id, text}    exactly one after "stop"
                              ← {event: "error", id, message}
                              ← {event: "model", state, message, folder, page,
                                 files: [{name, size, sha256, there}]}
state: missing, incomplete, checking, other, packing, failed, ready
```

- A new `start` or `cancel` drops the recording without a final text. The end of the input ends the core.
- After "stop" it records 0.25 s more, because the shortcut often comes before the last word is out.
- Linux records with `pw-record`, which belongs to PipeWire and is in Ubuntu, else with `parec`.
- Model folder: `~/.local/share/fluesterpost`. While the model is missing, the core looks there each 2 s.

### Processes

Each process gets only what its task needs. The kernel enforces it (seccomp and Landlock), and tests prove it.

```
fluesterpost-core      microphone, messages, model files     no network
 ├─ pw-record          only during a recording               no network
 ├─ core pack          one time: prepares the model          only the model folder; no sockets, no programs
 └─ core engine        Quill: sound in, text out             opens the packed model, then no files, sockets, programs
```

- The core passes on only plain text of the recording that runs, without control characters.
- If the engine stops, the recording fails with a message, and a new engine starts.
- A crash writes no memory to the disk, because it can contain speech.

## Development

```
core/                 Rust: cargo test, cargo clippy --all-targets
core/tests/live.py    plays recordings to the core in real time; needs the model, thus not in CI
ubuntu/extension/     the GNOME extension
ubuntu/               npm ci, npm test, npm run lint, npm run types (against the interfaces of GNOME 46)
packaging/build-deb.sh           the version is in core/Cargo.toml: increase it for each build that somebody installs
packaging/build-zip.sh           for an update without root
```

Open: CI for the checks, and a release from each tag `vVERSION`.

Measured 2026-12-31 on a desktop CPU from 2015, 4 threads, 3 clips of 5 to 19 s, German and mixed: first words after 1.2 to
3.3 s, final text 1.3 to 2.6 s after "stop" (0.25 s of it is the recording). The setup of the model took 67 s, and the first
dictation directly after it is slower.

## Releases

GitHub Actions builds the files for GitHub Releases, with checksums:

| | File | Installation |
|---|---|---|
| macOS | `.dmg` | Open: Apple Developer ID. Without it, the user must allow the app in the system settings |
| Ubuntu | `.deb` with the app and the extension | log out and in once, then enable the extension |

License: Apache 2.0. Open: license of the GNOME extension, which must be compatible with that of GNOME Shell.

## Plan

Ubuntu comes first. The core and the events between it and the system part stay free of Ubuntu details, for the Mac.

```
1  Ubuntu app         written; test on a real desktop
2  First release      Ubuntu
3  macOS app          the same behavior, .dmg
```

To test in step 1: GNOME Terminal, OpenCode in Herdr, Chrome, VS Code, and one XWayland program.
Shortcut, focus and insertion need a test by a person on each system.
