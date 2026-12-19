<h1 align="center">
  <img src="dirtle.ico" width="72" alt=""><br>
  Dirtle
</h1>

<p align="center">
  <b>A fast, keyboard-first file explorer for Windows that shows you where your space went.</b><br>
  Written in Rust with <a href="https://github.com/emilk/egui">egui</a>. One executable, no installer.
</p>

<p align="center">
  <img src="docs/readme/by-type-sunburst.png" alt="Files by type: a half sphere whose slices show how much space each kind of file takes" width="900">
</p>

Dirtle is an everyday file explorer: tabs, a filter that is always ready, quick navs, a preview pane, drag and drop. On top of that it draws a folder eight different ways, so that "what is using 700 GB?" takes one key press instead of an afternoon.

## Contents

- [Highlights](#highlights)
- [The views](#the-views)
- [Find what is using the space](#find-what-is-using-the-space)
- [Keyboard](#keyboard)
- [Build and run](#build-and-run)
- [Automation (MCP)](#automation-mcp)
- [Documentation](#documentation)
- [How it is built](#how-it-is-built)

## Highlights

- **Type to filter.** The filter box always has the focus. Start typing and the list narrows; each folder remembers its own filter.
- **Five ways to see a folder.** List, large icons, treemap, a city of blocks, and a 3D cone tree. **F4** steps through them.
- **Three ways to see everything below it.** Files by type (**F6**), by size (**F7**) and by date (**F8**) look at every file in the folder and all its subfolders.
- **A whole drive in about a second.** The first look at a drive lists every file on it once (about 20 seconds for 4.8 million files on the author's machine). The list is kept, so after that any folder on the drive opens in under a second.
- **Everything works from the keyboard.** Arrows move the selection in every view, 3D ones included, and **Enter** goes in.
- **Deleting is safe.** Files go to the Recycle Bin.
- **Help is built in.** **F1** opens a full manual with tutorials, inside the app.
- **Scriptable.** A built-in MCP server lets an AI assistant drive Dirtle through the same actions you use.

## The views

| | |
|---|---|
| **List** with the preview pane<br><img src="docs/readme/list.png" alt="The list view with folder sizes and the preview pane"> | **Large icons** with thumbnails<br><img src="docs/readme/icons.png" alt="Large icons with picture thumbnails"> |
| **Treemap**: bigger items take more room<br><img src="docs/readme/treemap.png" alt="The treemap view"> | **Blocks**: a city where bigger items stand taller<br><img src="docs/readme/blocks.png" alt="The blocks view: folders and files as glass towers"> |

### Cone tree

A 3D tree in the style of the cone trees shown by Xerox PARC in 1991. The folder is on the left, its contents stand round a ring, and each folder in that ring has a ring of its own. **Up** and **Down** turn the tree; **Enter** opens the card at the front.

<p align="center">
  <img src="docs/readme/cone.png" alt="The cone tree: a folder, its contents on a ring, and their contents on further rings" width="900">
</p>

## Find what is using the space

These three views look at every file in the folder and below it. Open them at the top of a drive and they cover the whole drive.

### Files by type &nbsp;<kbd>F6</kbd>

Adds up the space by extension and draws it three ways: a sunburst (the half sphere at the top of this page), bubbles, or blocks. Pick a type to list its files with their full paths, biggest first, and delete the ones you do not need.

<p align="center">
  <img src="docs/readme/by-type-bubbles.png" alt="Files by type as bubbles: a sphere for each extension, gathered by kind" width="900">
</p>

### Files by size &nbsp;<kbd>F7</kbd>

Every file on a turning ring, the biggest at the front, whatever its type. **Right** brings the next smaller file round. **Ctrl+Delete** deletes the file at the front, after asking.

<p align="center">
  <img src="docs/readme/by-size.png" alt="Files by size: the biggest files standing on a ring, the selected one at the front" width="900">
</p>

### Files by date &nbsp;<kbd>F8</kbd>

The same ring, ordered by when each file was created: the newest first, or the oldest.

<p align="center">
  <img src="docs/readme/by-date.png" alt="Files by date: the most recently created files on a ring" width="900">
</p>

The filter works in all three. In Files by type it matches kinds as well as names: `p` keeps every program and also `pond.txt`; `.vhdx` keeps every virtual disk.

## Keyboard

| Key | Does |
|---|---|
| Typing | Filters the folder |
| **Enter** | Opens the selected item |
| **Backspace** (filter empty) | Goes up a folder |
| **F4** | Next view |
| **F6**, **F7**, **F8** | Files by type, by size, by date |
| **F5** | Refresh |
| **Ctrl+N** | New folder or file |
| **Ctrl+T**, **Ctrl+W**, **Ctrl+Tab** | New tab, close tab, next tab |
| **Ctrl+H** | Show or hide hidden items, dot-names and git-ignored files |
| **Ctrl+P** | Preview pane |
| **Ctrl+Delete** | Delete (to the Recycle Bin) |
| **F2** | Rename |
| **F1** | Help |

The full list is in [docs/help/shortcuts.md](docs/help/shortcuts.md).

## Build and run

Dirtle is for Windows 10 and 11. You need a [Rust toolchain](https://rustup.rs) (edition 2024).

```powershell
git clone https://github.com/LarryC42/dirtle.git
```

```powershell
cd dirtle
```

```powershell
.\build.cmd
```

`build.cmd` makes a release build and leaves `dirtle.exe` in the project folder. Run it from there or copy it anywhere: it is a single file.

```powershell
.\dirtle.exe
```

To open at a particular folder, give the path:

```powershell
.\dirtle.exe C:\Projects
```

There is one window. Starting Dirtle again brings the open window forward; a folder given to the second start opens in a new tab of that window.

Dirtle keeps its list of each drive's files in `%LOCALAPPDATA%\dirtle`. Delete that folder at any time; the lists are made again when needed.

## Automation (MCP)

`dirtle.exe` is also a [Model Context Protocol](https://modelcontextprotocol.io) server with 39 tools: navigate, filter, select, copy, move, delete, measure folder sizes, switch views and more.

| Command | Runs |
|---|---|
| `dirtle --mcp` | The server only, with no window |
| `dirtle --mcp --show` | The server and a window that mirrors what it does |

```json
{
  "mcpServers": {
    "dirtle": { "command": "C:\\path\\to\\dirtle.exe", "args": ["--mcp"] }
  }
}
```

See [docs/help/automation.md](docs/help/automation.md) for every tool.

## Documentation

The manual that **F1** opens is in this repository as plain Markdown.

- [Welcome](docs/help/welcome.md) and [the window](docs/help/window.md)
- [Views](docs/help/views.md): all eight, in detail
- [Files](docs/help/files.md): new, rename, copy, move, delete, drag and drop
- [Filter](docs/help/filter.md), [navigation](docs/help/navigation.md), [quick navs](docs/help/quick-navs.md), [preview](docs/help/preview.md)
- [Folder sizes](docs/help/folder-sizes.md) and [hidden items](docs/help/hidden.md)
- [Troubleshooting](docs/help/troubleshooting.md)

Tutorials:

1. [Your first five minutes](docs/tutorials/t1-first-five-minutes.md)
2. [Find anything fast](docs/tutorials/t2-find-anything-fast.md)
3. [Keyboard only](docs/tutorials/t3-keyboard-only.md)
4. [Tabs and quick navs](docs/tutorials/t4-tabs-and-quick-navs.md)
5. [Reclaim disk space](docs/tutorials/t5-reclaim-disk-space.md)
6. [Working in git projects](docs/tutorials/t6-working-in-git-projects.md)
7. [Automate with MCP](docs/tutorials/t7-automate-with-mcp.md)

## How it is built

| Part | File | What it does |
|---|---|---|
| Core | `src/explorer.rs` | All state and every action. No GUI code, so it is tested on its own and shared by the window and the MCP server. |
| Window | `src/ui.rs` | The egui front end |
| Drive index | `src/index.rs` | Lists a whole drive in parallel, keeps it compactly, saves it between runs |
| Pictures | `src/blocks.rs`, `src/cone.rs`, `src/sunburst.rs`, `src/carousel.rs` | The 3D views. Layout is separate from drawing and has unit tests. |
| Drag and drop | `src/dnd.rs` | OLE drag and drop to and from other programs |
| MCP server | `src/mcp.rs` | The tools, over stdio |

```powershell
cargo test
```

## Credits

Dirtle is © 2026 LarryC42. The open-source components it is built with, and their licences, are listed in [docs/help/licenses.md](docs/help/licenses.md).

The screenshots show a made-up film project; the files are empty placeholders.
