# Views: list, large icons, treemap, blocks, by type, cone tree

Dirtle shows a folder six ways. Press **F4** to step through them in order, or use the six view buttons in the title bar.

**List** → **Large icons** → **Treemap** → **Blocks** → **By type** → **Cone tree** → back to List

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

Names appear on the roofs once you zoom in far enough. The filter narrows the city as it narrows the list.

Heights use a compressed scale, so small items stay visible beside huge ones. Use the [treemap](#treemap) when you need true proportions.

![The Blocks view of the Windows folder: folders in amber, programs in blue](../img/blocks.png)

## By type

Answers "which kinds of file are using the space?" Dirtle looks through the folder **and every folder below it**, and adds up the files by extension.

- Each extension is one tower. Its height is the total size of all files with that extension.
- Towers stand in the same districts as the Blocks view: Pictures, Documents, Code and so on.
- Files with no extension are grouped as **(none)**.
- The first time you use this view on a drive, Dirtle lists every file on the whole drive. A ring of blocks turns while it works, with the share of the drive covered so far and a count of files. On a fast drive this takes well under a minute.
- That list is saved. After that, every folder on the drive appears in about a second, also after Dirtle is restarted.

**Click a tower** to list its files below the city, largest first, each with its full path.

| To | Do this |
|---|---|
| Choose a file | Click it |
| Choose more | **Ctrl+click**, or **Shift+click** for a run |
| Choose every file of this type | **Choose all**, or **Ctrl+A** |
| Delete the chosen files | The bin button above the list, or **Ctrl+Delete** |
| Open a file | Double-click it |
| Close the list | The **X** above it, or click the tower again |

Deleted files go to the Recycle Bin, so you can get them back. The towers shrink at once; there is no second scan.

In this view, Delete always means the files chosen in this list. It never touches what was selected in another view. Cut and Rename are switched off here.

### When the list is out of date

The saved list is a snapshot. Files created, changed or removed since it was made are not reflected, apart from files you delete in this view. The heading says how old the list is, for example "file list from 3 hours ago".

Press the round-arrow button beside the heading to list the whole drive again.

The list is kept in `%LOCALAPPDATA%\dirtle`, one file for each drive. It can be large: roughly 40 MB for each million files. Deleting it is safe; Dirtle makes a new one when next needed.

Each drive, and each network share, has its own list. Folders reached through a link or junction are not followed.

![By type: the .sys tower is picked and its files are listed with full paths](../img/types.png)

## Cone tree

A 3D tree in the style of the cone trees shown by Xerox PARC in 1991. The folder is on the left. Its contents stand around a ring to its right. Each folder in that ring has a ring of its own contents further right.

- Near cards are large and bright. Far cards are smaller and fade into the room.
- Each card carries the item's own icon, the same one the list shows. Very small cards leave it out; zoom in to see it.
- Folder cards are cream. File cards are white, with a coloured stripe for their kind.
- The bar along the foot of a card compares its size with the biggest item in its ring.
- Shadows on the floor show where each card stands in depth.

| To | Do this |
|---|---|
| Bring a card to the front | Click it. The tree turns. |
| Go into a folder, or open a file | Double-click the card |
| Turn the tree by hand | Drag up or down on the background |
| Zoom | Scroll the mouse wheel |

The first ring shows what the list shows: the filter, the hidden-items setting and the sort order all apply to it. The inner rings are not filtered.

The tree is two levels deep. Each ring shows at most 40 items; a note at the top says how many are not drawn. Type in the filter, or go into a folder, to see the rest. Drag and drop does not work in this view.

![The cone tree of a project folder](../img/cone.png)

## Icons and thumbnails load in the background

The list is usable at once. Thumbnails and icons are filled in as they become ready, so a large folder of pictures never holds you up.

## This PC

In **This PC**, all three views show the drive cards with their free space. See [Moving around](navigation.md#this-pc).

## See also

- [Folder sizes and the treemap](folder-sizes.md)
- [The preview pane](preview.md)
- Tutorial: [Reclaim disk space](t5-reclaim-disk-space.md)
