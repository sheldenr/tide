# Tide

A local Rust Strudel live-coding REPL and audio synth/sampler built with `eframe`/`egui`.

Write Strudel patterns, evaluate them live, load local WAV sample folders, and play music completely offline on your machine.

## Features

- **Local Strudel REPL**: Supports Strudel mini-notation (`[]`, `<>`, `{}%n`, `@`, `|`, `!`, `?`, `(k,n,o)`, `..`), JS pattern functions (`stack`, `seq`, `cat`, `arrange`, `pick`, `irand`, `choose`), pattern chains (`.fast()`, `.slow()`, `.rev()`, `.jux()`, `.scale()`, `.trans()`, `.chop()`, `.slice()`, `.ply()`, `.struct()`, `.mask()`, `.lpf()`, `.hpf()`, `.gain()`, `.postgain()`), and multi-channel REPL labels (`$:`, `DRUMS:`, and `_`-muted labels like `_$:`).
- **Built-in Audio Engine**: Real-time stereo synthesis (`bd`, `sd`, `hh`, `oh`, `cp`, `rim`, `tom`, `cowbell`, `sine`, `saw`, `square`, `tri`, `fm`) plus local WAV sample playback with filtering (`lpf`/`hpf`), panning, envelopes, slicing, and playback speed.
- **Editor & Workspace UI**: Multi-tab code editor with syntax highlighting, live oscilloscope, command palette, file explorer, console output, and multiple built-in themes.

## Install

### Linux & macOS

Run the install script (installs Rust if missing, builds `tide` into `~/.cargo/bin/tide`, adds a `.desktop` entry on Linux, and checks audio/Node dependencies):

```bash
./install.sh
```

### Windows (PowerShell)

Run the PowerShell installer (builds `tide.exe` into `%USERPROFILE%\.cargo\bin\tide.exe` and creates a Start Menu shortcut):

```powershell
.\install.ps1
```

### Via Cargo (any OS)

```bash
cargo install --path . --locked
```

Or run directly from the repo without installing:

```bash
cargo run --release
```

### Prebuilt Binaries

Push a version tag (e.g. `git tag v0.1.0 && git push --tags`) to build release archives for Linux (`x86_64`), macOS (`aarch64` & `x86_64`), and Windows (`x86_64`) via [release.yml](.github/workflows/release.yml).

## Runtime Requirements

- **Node.js** (`node` on `PATH`) for evaluating JavaScript Strudel patterns and helpers (simple pure-mini-notation patterns also compile natively in Rust).
- **Audio sink**:
  - **Linux**: `pw-play` (PipeWire), `paplay` (PulseAudio), `aplay` (ALSA), `play` (SoX), or `ffplay` (FFmpeg)
  - **macOS**: `play` (`brew install sox`) or `ffplay` (`brew install ffmpeg`)
  - **Windows**: `ffplay` (`winget install Gyan.FFmpeg`) or `play` (SoX)

## Loading Local Samples

- Use **Open Folder** (`Ctrl+Shift+O`) on a directory containing a `samples/` subfolder (or directly on a `samples/` folder) to load `.wav` files into the sample bank, or call `samples('./path/to/samples')` in your pattern code.
- Subfolders inside `samples/` map to sample names (e.g., `samples/tech/05.wav` -> `s("tech:5")`).

## Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+Enter` | Evaluate & Play |
| `Ctrl+.` | Stop Playback |
| `Ctrl+O` | Open File |
| `Ctrl+Shift+O` | Open Folder |
| `Ctrl+P` | Command Palette |
| `Ctrl+Shift+P` | Quick Open |
| `Ctrl+S` | Save File |
| `Ctrl+N` | New Tab |
| `Ctrl+Z` | Undo |
| `Ctrl+Shift+Z` | Redo |
| `Ctrl+/` | Toggle Comment |
| `Ctrl+,` | Open Settings |
| `Ctrl+B` | Toggle Explorer |
| `Ctrl+J` | Toggle Console |

## License

[MIT](LICENSE) — free to use, modify, fork, and do whatever you want with it.
