# Automation with MCP

Dirtle can be driven by an AI assistant or a script. It speaks the Model Context Protocol (MCP), so an assistant such as Claude can browse folders, measure sizes and manage files through Dirtle.

## Starting the server

| Command | What you get |
|---|---|
| `dirtle` | The normal window |
| `dirtle C:\some\folder` | The window, opened at that folder |
| `dirtle --mcp` | The MCP server only, with no window |
| `dirtle --mcp --show` | The server and a window that mirrors what it does |

The server reads requests on standard input and writes replies on standard output, one JSON message per line.

## Connecting an assistant

Add Dirtle to your assistant's MCP configuration. For most clients it looks like this:

```json
{
  "mcpServers": {
    "dirtle": {
      "command": "C:\\path\\to\\dirtle.exe",
      "args": ["--mcp"]
    }
  }
}
```

Use `["--mcp", "--show"]` to watch the assistant work in a window.

## Tools

### Looking

| Tool | Does |
|---|---|
| `get_state` | Everything about the explorer: tabs, items, selection, view, clipboard |
| `wait_idle` | Waits until loading and sizing finish, then returns the state |
| `list_dir` | Lists a folder without changing any tab |
| `dir_size` | Total size of a folder, in bytes |
| `treemap_layout` | The treemap rectangles for a given width and height |
| `bench_scan` | Times the listing and sizing methods on a folder |

### Moving

| Tool | Does |
|---|---|
| `navigate` | Opens a folder in the active tab. An empty path shows This PC |
| `back`, `forward`, `up` | History and parent folder |
| `refresh` | Reloads the current folder |
| `new_tab`, `close_tab`, `switch_tab` | Tab management |

### Selecting and viewing

| Tool | Does |
|---|---|
| `select` | Selects paths. Mode `replace` or `toggle` |
| `select_row` | Selects a row by its position |
| `select_all`, `clear_selection` | Whole-list selection |
| `set_sort` | Sorts by `name`, `modified`, `type` or `size` |
| `set_filter` | Filters by text. Empty clears |
| `set_view` | `list`, `icons`, `treemap`, `blocks`, `types` or `cone` |
| `toggle_types` | Files by type on or off, as **F6** does |
| `types_scan` | Space used by each file extension in the current folder and below |
| `types_files` | The files with one extension, largest first, with full paths |
| `set_visibility` | Shows or hides hidden items |
| `analyze_sizes` | Measures the subfolders of the current folder |
| `treemap_drill`, `treemap_up`, `treemap_reset` | Treemap navigation |

### Changing files

| Tool | Does |
|---|---|
| `open` | Opens a folder in Dirtle, or a file in its default app |
| `new_folder`, `new_file` | Creates an item in the current folder |
| `rename` | Renames an item |
| `copy`, `cut`, `paste` | Clipboard operations. Paste never overwrites |
| `transfer` | Copy or move items into a folder, as a drag and drop does |
| `new_shortcut` | Create an internet shortcut to an address |
| `delete` | Moves items to the Recycle Bin |

## Good habits

- Call `wait_idle` after `navigate` before reading sizes, so every folder has been measured.
- `delete` uses the Recycle Bin, so mistakes can be undone.
- `list_dir` and `dir_size` do not disturb the window. Prefer them for read-only questions.

## See also

- Tutorial: [Automate with MCP](t7-automate-with-mcp.md)
