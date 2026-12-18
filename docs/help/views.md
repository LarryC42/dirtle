# Views: list, large icons, treemap, blocks

Dirtle shows a folder four ways. Press **F4** to step through them in order, or use the four view buttons in the title bar.

**List** → **Large icons** → **Treemap** → **Blocks** → back to List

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

## Icons and thumbnails load in the background

The list is usable at once. Thumbnails and icons are filled in as they become ready, so a large folder of pictures never holds you up.

## This PC

In **This PC**, all three views show the drive cards with their free space. See [Moving around](navigation.md#this-pc).

## See also

- [Folder sizes and the treemap](folder-sizes.md)
- [The preview pane](preview.md)
- Tutorial: [Reclaim disk space](t5-reclaim-disk-space.md)
