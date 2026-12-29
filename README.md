<p align="center">
  <img src="docs/hero.webp" width="100%" alt="Wisp at the top of a Windows desktop, changing from the clock to weather, lyrics, a download, an agent message and voice typing">
</p>

<p align="center">
  <a href="https://github.com/gege010/wisp-island/releases/latest"><img src="https://img.shields.io/github/v/release/gege010/wisp-island?label=release&color=6EF0C4&labelColor=1B1D22" alt="Latest release"></a>
  <a href="https://github.com/gege010/wisp-island/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/gege010/wisp-island/build.yml?branch=main&label=build&labelColor=1B1D22" alt="Build status"></a>
  <img src="https://img.shields.io/badge/Windows-x64-78A8FF?labelColor=1B1D22" alt="Windows x64">
  <img src="https://img.shields.io/badge/Rust-2024-F4A07C?labelColor=1B1D22" alt="Rust 2024">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/gege010/wisp-island?color=B9A6FF&labelColor=1B1D22" alt="MIT license"></a>
</p>

<p align="center">
  Wisp sits at the top of your screen and shows the one thing that matters right now:<br>
  the lyric being sung, the download coming in, the agent that just finished.<br>
  When nothing is happening, it is a small window to the sky over your city.
</p>

<p align="center">
  <a href="https://github.com/gege010/wisp-island/releases/latest/download/wisp-setup.exe"><b>Download for Windows</b></a>
  &nbsp;·&nbsp; <a href="#features">Features</a>
  &nbsp;·&nbsp; <a href="#built-for-coding-agents">Agents</a>
  &nbsp;·&nbsp; <a href="#light-by-design">Performance</a>
  &nbsp;·&nbsp; <a href="#privacy">Privacy</a>
</p>

<p align="center"><b>One 3 MB file. About 5 MB of memory. No runtime, no account, no telemetry.</b></p>

## It knows what time it is

![The resting island at sunrise, in the morning, in the rain, at sunset and at night](docs/day.png)

The sun and moon stand where they really are over the city, town or district you choose, anywhere in the world. The light follows the hour, and clouds, rain and snow follow the weather. Rest the mouse on it for the date, the temperature and what comes next.

## One thing leads, the rest stay in sight

When several things happen at once, Wisp picks the one you need to read and keeps up to two others in small bubbles beside it. Click a bubble to open its section.

| Going on | In the island | In a bubble |
|---|---|---|
| Music and a focus timer | The lyric | Minutes left on the timer |
| The timer's last minute | The countdown | The cover |
| Something just started | It, for 4 seconds | What was there before |
| A build or download, no music | Timer first, then the build, then the download | The next in line |
| A paused song | Anything that is still running | The cover, for 30 seconds |
| A message, a volume change or voice typing | It, until it is done | |

## Features

![The music, clipboard, focus timer and weather panels](docs/panels.png)

| Feature | What you get |
|---|---|
| **Music** | Covers and synced lyrics for any player that uses Windows media controls. Lyrics are matched by the length of the recording, so a music video gets its own. Still off? Click the line you hear. Translate line by line, drag to seek, switch between players. |
| **Clipboard** | The last 40 texts, links, colours, pictures and files. Press <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>V</kbd> in any app, type to search, press Enter to paste. Pin what you reuse. |
| **Shelf** | Drag files or text onto the island and drag them out again in another app. |
| **Downloads** | Name, size and speed while your browser downloads to the Downloads folder. Click the finished message to find the file. |
| **Today** | Daylight left, the next 8 hours of weather, air quality, a month calendar with the moon, up to 3 world clocks, to-dos with reminders, and a water counter. |
| **Voice typing** | Press a shortcut, talk, and the text is typed into the window you are using. Speech is recognised on your PC with whisper.cpp. |
| **Phone transfer** | Scan a QR code to send files and notes both ways over Wi-Fi. Nothing to install on the phone. No Wi-Fi? Wisp can start a hotspot. |
| **Alarms** | Once, on workdays or on any days you pick, with a name. They ring over full-screen apps, with snooze and three sounds. The PC must be awake. |
| **Focus timer** | Any length from 1 to 180 minutes: scroll, type a number or pick a preset. Breaks and rounds can follow each other by themselves. |
| **System** | CPU, memory, disk, network speed, ping and battery. Set the volume, switch sound output, mute the mic, take a screenshot, lock or sleep. |
| **Windows notifications** | Shows the banners of your other apps in the island and its inbox. Off until you turn it on. |
| **HUD and privacy** | Volume, brightness, the charger and new audio devices, plus a dot whenever an app uses the microphone or camera. |

## Built for coding agents

Wisp lists every open Claude Code and Codex session, the ones that need you first. A small bubble turns from working to done, and one click brings that agent's window to the front. It stays quiet while you are already there, and nothing piles up in the inbox. **Quota** shows how much is left. It needs no setup.

Agents can use Wisp too. Allow Claude Code, Codex, Gemini CLI, Cursor or Claude Desktop in **Settings → AI Agent**, and they get 8 MCP tools:

| Tool | What it does |
|---|---|
| `wisp_set_activity` / `wisp_clear_activity` | Show live progress, such as a build at 62% |
| `wisp_toast` | Show a short banner |
| `wisp_drop_file` / `wisp_send_note` | Put a file or note on the shelf for your phone |
| `wisp_add_todo` | Add a to-do, with a time or repeating daily |
| `wisp_report_usage` / `wisp_read_usage` | Report or read remaining quota |

Then just ask: *"Build the release, show the progress in Wisp, and send the APK to my phone."*

Wisp explains each change before making it, backs up the agent's config first (`.wisp-backup`), and turning the switch off undoes it.

<details>
<summary><b>Set it up by hand</b></summary>

For any other MCP client, use **Copy setup for another agent** in the same page, or run the server directly:

```
wisp --mcp
```

To let Claude Code report its quota through its status line, add this to `~/.claude/settings.json`:

```json
"statusLine": { "type": "command", "command": "C:/Tools/Wisp/wisp.exe --usage claude" }
```

</details>

## Install

| File | For |
|---|---|
| [**wisp-setup.exe**](https://github.com/gege010/wisp-island/releases/latest/download/wisp-setup.exe) | Installs for your account, without admin rights. Adds a Start Menu entry and an uninstaller. |
| [**wisp.exe**](https://github.com/gege010/wisp-island/releases/latest/download/wisp.exe) | Portable. Runs from any folder. |

To update, press **Update now** in **Settings → About**. Nothing is installed until you press it. Settings and received files live in `%LOCALAPPDATA%\Wisp` and stay when you uninstall.

## Make it yours

![The settings window in light and dark](docs/settings.png)

Pill or notch, 8 colours, 4 sizes, any monitor, English or Indonesian. Wisp can slim down when a window is maximised and hide in full screen.

## Shortcuts

| Keys | Action |
|---|---|
| <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>W</kbd> | Show or hide the island |
| <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>Space</kbd> | Voice typing, once turned on. The keys can be changed. |
| <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>V</kbd> | Clipboard history |
| Scroll on the closed island | Volume |
| <kbd>↑</kbd> <kbd>↓</kbd> | Move between sections, or through the clipboard |
| <kbd>Tab</kbd>, then <kbd>Enter</kbd> | Choose and press a button |
| <kbd>Space</kbd> / <kbd>←</kbd> <kbd>→</kbd> | Pause / skip 5 seconds in the music panel |
| <kbd>←</kbd> <kbd>→</kbd> | Previous or next of your cities in Today, 5 minutes in the timer and alarm |
| <kbd>Esc</kbd> | Close the panel, or cancel voice typing |

<details>
<summary><b>Command line</b></summary>

```
wisp                         start the island
wisp --settings              open settings
wisp send report.pdf         put a file on the phone transfer shelf
wisp note "text"             send a note
wisp status -t "Build" -p 40 show a live activity
wisp status --clear          end it
wisp toast "Done"            show a banner
wisp todo "09:30 Call the clinic" [--daily]
wisp todo --list
wisp --pulse [--json]        print agent quota
wisp --mcp                   MCP server over stdio
wisp --install               install for this account
wisp --uninstall             remove the installed copy
```

</details>

## Light by design

Measured with 0.7.0 on a Windows 11 laptop with a 165 Hz screen. The same script runs on every build.

| What | Measured |
|---|---|
| Private memory, resting or playing music | 5 to 6 MB |
| Private memory, panel open | 6 to 8 MB |
| Time to draw a panel frame | about 3 to 6 ms |
| Program size | 3 MB |

- **It sleeps.** At rest Wisp draws nothing until something changes, and it frees the panel's buffers when it closes.
- **It uses what Windows has.** Pictures are decoded by WIC and HTTPS goes through WinHTTP, so there is no image, TLS or async crate.
- **It draws itself.** There is no web view. One 40 KB cut of Inter covers Latin text, and other scripts come from Windows fonts.

## Privacy

Wisp has no account, no analytics and no cloud. Your voice and files stay on your devices. Sign-in files of your agents are never read.

Clipboard history stays in memory and is gone after a restart. What you pin is encrypted for your Windows account, except pinned pictures, which are plain PNG files in Wisp's data folder. Copies that an app marks as secret, as most password managers do, are never kept.

<details>
<summary><b>Every outside service Wisp talks to</b></summary>

| Service | What is sent | When |
|---|---|---|
| [LRCLIB](https://lrclib.net), NetEase Cloud Music | Song title and artist, plus album and length to LRCLIB | Looking up lyrics; results are cached |
| [iTunes Search](https://performance-partners.apple.com/search-api) | Song title and artist | A player shares no cover; can be turned off |
| Google Translate | Lyric text | Only with lyric translation on |
| [Open-Meteo](https://open-meteo.com) | Coordinates of the city you chose | Weather and air quality every 30 minutes; each can be turned off |
| Open-Meteo city search | The city name you type | Finds the place on the Today page of the settings |
| [BigDataCloud](https://www.bigdatacloud.com) | Your position, rounded to about 1 km | The name of the place, only when you press "My location" |
| GitHub, Hugging Face | A plain download request | One download of the voice engine and model |
| GitHub | A plain web request | Checking for a new version; can be turned off |

Agent Pulse reads the session status of Claude Code (`~/.claude/sessions`) and the session log of Codex (`~/.codex/sessions`) on this PC, and runs `claude` or `codex` to ask for the quota. Wisp sends none of it anywhere. You can turn it off per agent.

The phone transfer server accepts only links with a random key and stops when you turn it off. Use it on networks you trust.

</details>

## Build from source

```
cargo build --release
```

From Linux or macOS, install `mingw-w64` and add `--target x86_64-pc-windows-gnu`. `cargo run --release -- --render-preview out` draws every state of the island to PNG files.

## Credits

Released under the [MIT license](LICENSE). [Inter](https://rsms.me/inter/) is used under the [SIL Open Font License](assets/inter-LICENSE.txt). Speech recognition by [whisper.cpp](https://github.com/ggml-org/whisper.cpp). Agent logo shapes come from [Simple Icons](https://simpleicons.org) (CC0); logos and names belong to their owners.

<sub>The pictures on this page are drawn by Wisp's own renderer with made-up songs, files and numbers.</sub>
