# The filter box and typed paths

The filter box sits above the list. It always has the keyboard, so you never need to click it first.

## Filtering

Type any part of a name. The list narrows to items whose name contains what you typed. Upper and lower case do not matter.

- The **first match** is selected as soon as the filter changes, so **Enter** opens it.
- If nothing matches, nothing is selected.
- Press **Esc** to clear the filter.
- When the box gets the keyboard, its text is selected. Typing replaces it; press **End** to keep it and add more.

![Typing sys in the filter narrows the Windows folder to eight items](../img/filter.png)

## Moving through the list from the filter

You do not have to leave the box to move the selection.

| Key | Moves to |
|---|---|
| **Up** / **Down** | Previous or next item |
| **Page Up** / **Page Down** | A page at a time |
| **Home** / **End** | First or last item |
| **Shift** + any of these | Extends the selection |

In the large icons view, **Left** and **Right** move one tile and **Up** and **Down** move one row.

## What Backspace and Delete do

- **Backspace** edits the filter text. When the filter is empty, it goes **up one folder** instead.
- **Delete** edits the filter text. To delete files, use **Ctrl+Delete**. See [Working with files](files.md).

> [!NOTE]
> **Ctrl+A**, **Ctrl+C**, **Ctrl+X** and **Ctrl+V** act on the text while the filter has text in it. When the filter is empty, they act on files.

## Each folder remembers its filter

A filter belongs to the folder you typed it in. Leave the folder and come back, and the filter is there again. This works for Up, Back and Forward.

For example: filter `C:\Projects` by `web`, open `website`, then go up. You are back in `C:\Projects` with `web` still in the filter and `website` selected.

## Typed paths

Type or paste a path into the filter and press **Enter** to go there. Dirtle treats the text as a path when it contains `\`, `/` or a drive letter such as `C:`.

| You type | Dirtle goes to |
|---|---|
| `C:\Windows\System32` | That folder |
| `..\go` | Up one folder, then into `go` |
| `..\..` | Up two folders |
| `src\ui` | Into `src`, then into `ui` |
| `\Users` | `Users` at the top of the current drive |

**Partly wrong paths still get you close.** Dirtle walks the path one folder at a time and stops at the last folder that exists. The part that did not match stays in the filter, so you can see what is wrong and fix it.

For example, in `C:\Projects`, typing `website\srcc\main` takes you to `C:\Projects\website` and leaves `srcc\main` in the filter. Nothing is highlighted, because nothing is called that.

## See also

- [Moving around](navigation.md)
- [Quick navs](quick-navs.md)
- Tutorial: [Find anything fast](t2-find-anything-fast.md)
