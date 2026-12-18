# Folder sizes and the treemap

Windows does not store how big a folder is, so most file explorers leave the size blank. Dirtle works it out for you.

## How sizes appear

When you open a folder, Dirtle lists it immediately and then measures each subfolder in the background.

- A folder's **Size** column shows `…` while it is being measured.
- The number appears when that folder is done. Others keep filling in.
- The status bar shows how many folders are still being measured.

You can keep working the whole time. Leaving the folder stops measuring what you no longer need.

Sizes are measured using several processor cores at once, so even large trees finish quickly. A size is remembered once it is known, so going back to a folder shows it at once.

## Sorting by size

Click the **Size** heading in the list to put the largest items first. Click again to reverse. Folders still being measured sort as empty until their size arrives.

![The Windows folder sorted by size, largest first](../img/sizes.png)

## The treemap

The [treemap view](views.md#treemap) draws the same sizes as a picture. Press **F4** until you see it.

- Each rectangle is one file or folder. Its area is its share of the space.
- Double-click a folder to see what is inside it.
- The **up** button above the treemap goes back one level. The **X** button returns to the tab's folder.

The treemap is the quickest way to answer "what is filling this drive?" The tutorial [Reclaim disk space](t5-reclaim-disk-space.md) walks through it.

![The treemap of the Windows folder: the biggest rectangles are the biggest folders](../img/treemap.png)

## What counts

- A folder's size is the total of every file below it.
- Hidden items are counted in the size even when they are not shown in the list.
- Folders you are not allowed to read count as empty.

## See also

- [Views](views.md)
- [Hidden items and .gitignore](hidden.md)
