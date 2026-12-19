# Tutorial 5: Reclaim disk space

**Level:** Intermediate · **Time:** 10 minutes

By the end you will be able to find what is filling a drive and clear it out safely.

## Step 1: See how full your drives are

1. Click **This PC** at the top of the quick navs.

Each drive shows a bar. The colour tells you how full it is: green is comfortable, blue is filling, yellow is getting tight, and red is nearly full.

2. Double-click the drive you want to investigate.

![This PC, with a usage bar for each drive](../img/drives.png)

## Step 2: Let Dirtle measure

The list appears immediately. In the **Size** column, folders show `…` while they are being measured, then a number.

1. Watch the status bar. It counts down the folders still being measured.
2. You do not have to wait. Carry on to the next step whenever you like.

## Step 3: Put the biggest first

1. Click the **Size** heading.

The largest items are now at the top. The top two or three folders usually account for most of the drive.

![Largest folders first](../img/sizes.png)

## Step 4: Switch to the treemap

1. Press **F4** twice to reach the treemap.

Each rectangle is a file or folder, and its area is its share of the space. One glance shows you where the space went.

2. Hover the largest rectangle to see its name and size.

![The treemap](../img/treemap.png)

## Step 5: Follow the space down

1. Double-click the largest folder. The treemap redraws to show what is inside it.
2. Keep double-clicking the biggest rectangle until you reach actual files.

Use the **up** button above the treemap to go back a level, or the **X** button to return to where you started.

> [!TIP]
> Large rectangles deep in a tree are often things you forgot about: old installers, virtual machine disks, video exports, or a cache that never got cleared.

## Step 6: Check before you delete

1. Click a rectangle to select it.
2. Look at the preview pane. It shows the item's type, size, date modified and full path.
3. If you are not sure what something is, leave it. Delete only what you recognise.

> [!WARNING]
> Do not delete things inside `Windows`, `Program Files` or `ProgramData` unless you know exactly what they are. Removing them can break Windows or your apps.

## Step 7: Delete safely

1. With the item selected, press **Ctrl+Delete**.

It goes to the Recycle Bin, so the space is not freed yet. That is your safety net.

2. When you are sure, empty the Recycle Bin from the Windows desktop to free the space.

## Step 8: Look for hidden space

If a folder is large but looks nearly empty, the space is in hidden items.

1. Press **F4** until the list returns, or click the List button at the right of the tabs line.
2. Press **Ctrl+H** to show hidden items.

Hidden folders such as caches and `.git` histories now appear with their sizes.

3. Press **Ctrl+H** again when you are done.

## What you learned

- **This PC** shows how full each drive is at a glance.
- Sizes fill in while you work. Click **Size** to rank them.
- The treemap shows where the space went. Double-click to follow it down.
- **Ctrl+Delete** sends items to the Recycle Bin, so you can change your mind.
- **Ctrl+H** reveals hidden items that still take up space.

## Next

Continue with [Tutorial 6: Working in git projects](t6-working-in-git-projects.md).

For reference, see [Folder sizes and the treemap](folder-sizes.md) and [Views](views.md).
