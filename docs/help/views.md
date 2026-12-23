# Views: list, large icons, treemap, blocks, cone tree, and files by type, size and date

Dirtle shows a folder's items five ways. Press **F4** to step through them in order, or use the five view buttons at the right of the tabs line.

**List** → **Large icons** → **Treemap** → **Blocks** → **Cone tree** → back to List

Three more views are different: they look at every file below the folder, not the folder's own items. They have their own buttons, set apart from the views, and their own keys: [Files by type](#files-by-type) (**F6**), [Files by size](#files-by-size-and-by-date) (**F7**) and [Files by date](#files-by-size-and-by-date) (**F8**).

## List

One row per item, with four columns: **Name**, **Modified**, **Type** and **Size**.

- **Sort** by clicking a column heading. The whole heading is the button. Click it again to reverse the order. An arrow shows the sorted column.
- **Name** and **Type** start A to Z. **Size** starts with the largest and **Modified** with the newest.
- **Resize** a column by dragging the line between headings.
- Each row shows the item's own icon. Pictures show a small thumbnail.
- The list scrolls only as far as it needs to keep the selected row in view.

Folder sizes appear as they are measured. A `…` means that folder is still being measured. See [Folder sizes](folder-sizes.md).

![List view](../img/overview.png)

## Large icons

A grid of tiles. Pictures show their thumbnail; everything else shows its Windows icon. Programs show their own icon.

- **Left** / **Right** move one tile. **Up** / **Down** move one row.
- Long names are shortened with `…`. The full name is in the [preview pane](preview.md).

![Large icons view, with a thumbnail for each picture](../img/icons.png)

## Treemap

Every item is a rectangle sized by how much space it uses. Big rectangles are big files or folders.

- **Hover** a rectangle to see its name and size.
- **Click** to select it. **Ctrl+click** adds to the selection.
- **Double-click a folder** to look inside it. **Double-click a file** to open it.
- Use the buttons above the treemap to go up one level or return to the tab's folder.

**Keyboard.** One tile always has a thick white outline: the biggest, to begin with. The arrow keys move the outline to the next tile that way. **Enter** drills into a folder, or opens a file.

The filter narrows the treemap. It matches names, and also kinds: `d` keeps a folder called `data` and every document. The kinds are the ones the [Blocks](#blocks) view uses.

Looking inside a folder in the treemap does not change the tab's folder. Items with no size yet, and empty files, are not drawn.

![The treemap of the Windows folder](../img/treemap.png)

## Blocks

The folder as a small city of glass blocks. Every item is one block.

- **Height** shows size. The biggest item is the tallest tower. An empty file, or a folder not measured yet, is a flat slab.
- **Districts** group items by kind: Folders, Pictures, Documents, Code, Media, Archives, Programs and Other. Each has its own colour and a label with its count.
- Within a district, the biggest items stand at the back.
- When a folder opens, its blocks rise out of the ground.

| To | Do this |
|---|---|
| See a name, kind and size | Hover a block. It lifts. |
| Select | Click. **Ctrl+click** adds to the selection. |
| Go into a folder, or open a file | Double-click |
| Zoom | Scroll the mouse wheel |
| Move the city | Drag the ground |
| Move or copy an item | Drag its block onto a folder block, a tab or a quick nav |

Names appear on the roofs once you zoom in far enough.

**Keyboard.** One tower is always selected: its roof is outlined and its name shows. The four arrow keys move the selection to the next tower that way on screen. **Enter** goes into a folder, or opens a file.

The filter narrows the city. Here it matches names and also kinds: `d` keeps a folder called `data` and every document, and `pic` keeps every picture.

Heights use a compressed scale, so small items stay visible beside huge ones. Use the [treemap](#treemap) when you need true proportions.

![The Blocks view of the Windows folder: folders in amber, programs in blue](../img/blocks.png)

## Cone tree

A 3D tree in the style of the cone trees shown by Xerox PARC in 1991. The folder is on the left. Its contents stand around a ring to its right. Each folder in that ring has a ring of its own contents further right.

- Near cards are large and bright. Far cards are smaller and fade into the room.
- Each card carries the item's own icon, the same one the list shows. Very small cards leave it out; zoom in to see it.
- Folder cards are cream. File cards are white, with a coloured stripe for their kind.
- The bar along the foot of a card compares its size with the biggest item in its ring.
- Shadows on the floor show where each card stands in depth.

| To | Do this |
|---|---|
| Turn the tree one card at a time | **Down** or **Up**, or roll the mouse wheel. It goes round and round. |
| Go into the folder at the front, or open the file there | **Enter** |
| Bring a card to the front | Click it. The tree turns. |
| Go into a folder, or open a file | Double-click the card |
| Go up to the folder above | **Esc**, or double-click the folder's own card at the left. **Backspace** and **Alt+Up** work too. |
| Turn the tree by hand | Drag up or down anywhere on the tree. When you let go, the nearest card settles at the front. |
| Zoom | Hold **Ctrl** and roll the mouse wheel |
| Change how quickly the tree turns | Drag the number of seconds beside the view's name. It is how long the tree takes to catch up once you stop. |

The card at the front of the first ring is the selected item. It is dark blue with a white outline, and the preview pane describes it. When you arrive in a folder, the first card is at the front.

The first ring shows what the list shows: the filter, the hidden-items setting and the sort order all apply to it. The inner rings are not filtered.

The tree is two levels deep. Each ring shows at most 40 items; a note at the top says how many are not drawn. Type in the filter, or go into a folder, to see the rest. Drag and drop does not work in this view.

![The cone tree of a project folder](../img/cone.png)

## Files by type

Press **F6**, or use its button at the right of the tabs line. Press **F6** again to go back to the view you came from. **F4** also leaves it, for the list.

Answers "which kinds of file are using the space?" Dirtle looks through the folder **and every folder below it**, and adds up the files by extension.

- Files with no extension are grouped as **(none)**.
- Extensions are gathered into the same kinds as the Blocks view: Pictures, Documents, Code and so on. Anything Dirtle does not recognise is **Other**.

### Filtering

Type in the filter box and the picture narrows as you type. A file stays if the text is found in either of these:

- **the name of its kind**: `p` keeps every program, `pic` every picture
- **its own name, extension included**: `p` also keeps `pond.txt`, and `.vhdx` keeps every virtual disk

Sizes and counts are then for the matching files only. The heading shows what you are matching. Clear the box to see everything again.

### Three pictures

The switch beside the heading chooses how the result is drawn. All three show the same numbers, and in all three you click an extension to list its files.

| Picture | Shows | Best for |
|---|---|---|
| **Sunburst** | A sphere cut in half. On the cut face, the inner ring is the kinds and the outer ring is the extensions of each kind. | Seeing true shares at a glance |
| **Bubbles** | A sphere for each extension, gathered into a larger clear bubble for each kind. | Comparing a few big types |
| **Blocks** | A tower for each extension. | Seeing every type, however small |

**Sunburst.** A slice is as wide as its share of the space. Click a kind in the inner ring to see that kind on its own: its extensions then fill the whole outer ring, so the small ones get room. To go back, use the **All kinds** button at the top left, or click the inner ring or the middle. Extensions too small to draw are gathered into one grey slice for their kind, marked with a count such as **+12**. Drag sideways to turn it. The middle shows the total.

![The sunburst: .pdb, .rlib and .o files take most of the space](../img/types-sunburst.png)

**Bubbles.** A bubble's area is its share of the space. Only the 220 biggest types are drawn; a note says how many are left out.

![The bubbles: one sphere for each extension, gathered by kind](../img/types-bubbles.png)

**Blocks.** Heights are compressed, so small types stay visible beside huge ones. Do not read exact proportions from it.

Kinds have their own colours. Extensions in **Other** each get a colour from their name, so the same extension is always the same colour.

### The first time on a drive
- The first time you use this view on a drive, Dirtle lists every file on the whole drive.

![Listing a drive: a ring of blocks, the share covered, and a file count](../img/types-scan.png)

- A ring of blocks turns while it works, with the share of the drive covered so far and a count of files. On a fast drive this takes well under a minute.
- That list is saved. After that, every folder on the drive appears in about a second, also after Dirtle is restarted.

### Keyboard

| Key | Does |
|---|---|
| **Right**, **Left** | Sunburst: move round the outer ring. Bubbles: move to the next smaller or bigger type. The one you are on lifts or lights up. |
| Four arrows | Blocks picture: move to the next tower that way |
| **Enter** | List the files of the type you are on. **Enter** again closes the list. |
| **Esc** | Close the list |

The first arrow press starts at the biggest type.

### Listing and deleting files

**Click a slice, bubble or tower** to list that extension's files below the picture, largest first, each with its full path.

| To | Do this |
|---|---|
| Choose a file | Click it |
| Choose more | **Ctrl+click**, or **Shift+click** for a run |
| Choose every file of this type | **Choose all**, or **Ctrl+A** |
| Delete the chosen files | The bin button above the list, or **Ctrl+Delete** |
| Open a file | Double-click it |
| Close the list | **Esc**, the **X** above it, or click the same extension again |

Deleted files go to the Recycle Bin, so you can get them back. The picture updates at once; there is no second scan.

In this view, Delete always means the files chosen in this list. It never touches what was selected in another view. Cut and Rename are switched off here.

### When the list is out of date

The saved list is a snapshot. Files created, changed or removed since it was made are not reflected, apart from files you delete in this view. The heading says how old the list is, for example "file list from 3 hours ago".

Press the round-arrow button beside the heading to list the whole drive again.

The list is kept in `%LOCALAPPDATA%\dirtle`, one file for each drive. It can be large: roughly 40 MB for each million files. Deleting it is safe; Dirtle makes a new one when next needed.

Each drive, and each network share, has its own list. Folders reached through a link or junction are not followed.

![By type: the .sys tower is picked and its files are listed with full paths](../img/types.png)

## Files by size and by date

**F7** and **F8**, or the two buttons beside Files by type. Both leave types aside and stand single files on a turning ring, in order. Like Files by type, they look at every file in the folder and below it, so at the top of a drive they cover the whole drive.

| View | Key | The front file to begin with | Turning right goes to |
|---|---|---|---|
| **Files by size** | **F7** | The biggest file | Smaller files |
| **Files by date** | **F8** | The file created most recently | Files created earlier |

In Files by date a switch reverses the order: **Oldest** starts with the file created longest ago.

The file at the front is the selected one. It has a white outline, and its size, date, kind and full path are written under the ring.

![Files by size: the biggest files on a ring](../img/types-files.png)

| To | Do this |
|---|---|
| Turn the ring one file | **Right** or **Left**, or the mouse wheel |
| Turn it ten files | **Page Down** or **Page Up** |
| Go to the first or last file | **Home** or **End** |
| Bring a file to the front | Click it |
| Jump along the order | Click the track at the bottom |
| Delete the file at the front | **Ctrl+Delete**, or the bin button. Dirtle asks first: **Enter** deletes, **Esc** keeps the file. |
| Leave | Press the same key again, or **F4** |

- A block's height is the file's size, on a compressed scale so that small files stay visible. By size, heights compare with the biggest file of all. By date, they compare the files in sight with each other.
- The ring holds the first 1,000 files of the order. Use the filter to reach others: it works here as in Files by type.
- After a delete the next file moves to the front, so you can work down the list.
- Sizes and dates come from the saved list of files. If files have changed since it was made, press the refresh button.

## Icons and thumbnails load in the background

The list is usable at once. Thumbnails and icons are filled in as they become ready, so a large folder of pictures never holds you up.

## This PC

In **This PC**, all three views show the drive cards with their free space. See [Moving around](navigation.md#this-pc).

## See also

- [Folder sizes and the treemap](folder-sizes.md)
- [The preview pane](preview.md)
- Tutorial: [Reclaim disk space](t5-reclaim-disk-space.md)
