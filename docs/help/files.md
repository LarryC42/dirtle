# Working with files

## Selecting

Something is always selected when the list has items.

| To select | Do this |
|---|---|
| One item | Click it, or move to it with the arrow keys |
| A range | Click the first, then **Shift+click** the last. Or hold **Shift** with the arrow keys |
| Separate items | **Ctrl+click** each one |
| Everything | **Ctrl+A**, with the filter empty |

The status bar shows how many items are selected and their total size.

## Creating

Press **Ctrl+N**, or use the new-item button in the title bar. Choose **Folder** or **File**, type a name, and press **Enter**.

![The New dialog, with Folder chosen and the name selected](../img/new-dialog.png)

- **Ctrl+F** switches between Folder and File.
- The suggested name is selected, so typing replaces it.
- If the name is already used or contains a character Windows does not allow, the dialog says so and waits.
- **Enter** or the tick confirms. **Esc** or the cross cancels.

The new item is selected once it appears.

## Renaming

Select an item and press **F2**. Type the new name and press **Enter**. Press **Esc** to cancel.

## Cut, copy and paste

| Action | Key |
|---|---|
| Cut | **Ctrl+X** |
| Copy | **Ctrl+C** |
| Paste into the current folder | **Ctrl+V** |

Cut and copied files go to the Windows clipboard, so you can paste them in File Explorer, and paste in Dirtle what you copied there.

These keys act on files when the filter is empty. If the filter has text, press **Esc** first, or use the title bar buttons or the right-click dial.

- The status bar shows whether the clipboard holds a cut or a copy.
- **Paste never overwrites.** If an item with the same name is already there, the existing item is kept.

## Drag and drop

Drag an item, or a selection, with the mouse. A label by the pointer says what will happen, and the place it would land is outlined.

**Where you can drop**

- A folder in the list, to put the items in it.
- A tab, to put them in that tab's folder.
- A quick nav or a drive.
- The list itself, to put them in the folder it shows.

**Move or copy**

| Drag | Result |
|---|---|
| To the same drive | Moves |
| To another drive | Copies |
| Holding **Ctrl** | Copies |
| Holding **Shift** | Moves |
| With the right mouse button | Asks: **Move here**, **Copy here** or **Cancel** |

Nothing is ever overwritten. If the name is taken, the new item gets " - Copy" added.

**Hold to open.** Keep the pointer still over a folder, a quick nav or a tab for about a second and it opens, so you can carry on and drop deeper. A ring by the pointer fills while you wait.

**Other programs.** Drag out of Dirtle to the desktop, File Explorer, an e-mail or any program that accepts files. Drag files into Dirtle from any of those. Files dragged in from another program follow the same move and copy rules.

**Links.** Drag a link or the address from a web browser into Dirtle to create a shortcut to that page.

Press **Esc** to cancel a drag.

## Deleting

Select the items and press **Ctrl+Delete**, or use the bin button.

Deleted items go to the **Recycle Bin**, so you can restore them from there.

> [!NOTE]
> Plain **Delete** edits the filter text. It never deletes files.

## Opening

- **Enter** or double-click opens a folder in Dirtle, or a file in its default app.
- **Open in Explorer**, on the right-click dial, shows the item in Windows Explorer.

## The right-click dial

Right-click anywhere in the list to open a circular menu at the pointer. Right-clicking an item selects it first.

The dial offers:

| Entry | What it does |
|---|---|
| **Open** | Opens the folder or file |
| **Edit in Notepad** | Shown for text files |
| **Open with** | Windows asks which app to use. One file only |
| **Open in Explorer** | Shows the item in Windows Explorer |
| **Share to...** | Sends one picture, text, table, document, model, sound or video file to another of your apps |
| **Run as administrator** | Programs and scripts only |
| **Cut**, **Copy**, **Paste** | The Windows clipboard |
| **Copy as path** | Copies the full paths, in quotes |
| **Create shortcut** | Makes a shortcut beside each item |
| **Compress to zip** | Zips the items into a new archive beside them |
| **Rename**, **Delete**, **New folder or file** | As the toolbar buttons |
| **Properties** | The Windows Properties window. With nothing selected, the folder's |
| **More** | Explorer's own right-click menu, with Send to, Share, Print and your installed add-ons |
| **Customize this menu** | Opens the menu file |

- Hover an item to see its name under the dial.
- Items that cannot run right now are greyed out, and the caption says why. For example, Paste is greyed when nothing has been cut or copied.
- Click the centre, press **Esc**, or click outside to close the dial.

## See also

- [The filter box](filter.md)
- [Keyboard shortcuts](shortcuts.md)

## Customizing the dial

Choose **Customize this menu** on the dial. It opens `%APPDATA%\filemanager\menu.json`, creating it first if needed. Save, then right-click again to see the change.

- **entries** lists what the dial shows, in order. Remove a line to hide that entry.
- **custom** holds your own entries. Add each one's **id** to **entries** to place it.

| Field | Meaning |
|---|---|
| **id** | A short name used in **entries** |
| **name** | Shown under the dial |
| **program** | What to run |
| **args** | What to give it. `{path}` is the first item, `{paths}` all of them, `{dir}` the current folder |
| **for** | Optional. Extensions, `"file"` or `"folder"`. The entry is hidden for anything else |
| **icon** | Optional. `edit`, `launch`, `file`, `folder`, `copy`, `link`, `info`, `admin`, `zip`, `eye`, `plus`, `more`, `open` or `settings`. Without it, the program's own icon |

For example, to edit files in EditPlus (use your own path):

```json
{
  "id": "editplus",
  "name": "Edit in EditPlus",
  "program": "C:\\Program Files\\EditPlus\\editplus.exe",
  "args": ["{paths}"],
  "for": ["file"]
}
```

In the file, each `\` in a path is written twice.
