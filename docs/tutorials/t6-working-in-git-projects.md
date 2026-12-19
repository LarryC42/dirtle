# Tutorial 6: Working in git projects

**Level:** Advanced · **Time:** 8 minutes

By the end you will be able to move around a code project quickly, see only your own files, and check what build output is costing you.

You need a folder that is a git project. Any cloned repository will do.

## Step 1: Open a project

1. Go to a git project. Type or paste its path into the filter and press **Enter**.

Look at the status bar. It says **.gitignore applied**.

Dirtle has read the project's `.gitignore` files and hidden everything they exclude. Build folders, dependencies and logs are out of the way. The `.git` folder is hidden too, because its name starts with a dot.

## Step 2: Move through the source

With the noise gone, filters hit the right file on the first try.

1. Type a few letters of a source folder and press **Enter**.
2. Type part of a file name. Fewer items means fewer keystrokes.
3. Press **Backspace** to come back up. Your filter and your place are kept.

> [!TIP]
> Typed paths work well in projects. `src\ui` goes two levels down in one step, and `..\..\tests` crosses to a sibling tree.

## Step 3: See what is being hidden

1. Go back to the top folder of the project.
2. Press **Ctrl+H**.

The ignored folders appear, along with `.git` and any other dot-folders. The eye button in the title bar is highlighted while hidden items are shown.

## Step 4: Check the cost of build output

1. With hidden items showing, click the **Size** heading.

The largest folders rise to the top. In most projects the build output or dependency folder is far larger than the source.

2. Press **F4** twice for the treemap. The build folder usually fills most of the picture.

Now you know how much space a clean build would give back.

## Step 5: Clear build output safely

Build output can always be rebuilt, so it is safe to delete.

1. Press **F4** until the list returns, or click the List button at the right of the tabs line.
2. Select the build folder.
3. Press **Ctrl+Delete**.

It goes to the Recycle Bin. Rebuild the project to recreate it.

> [!WARNING]
> Never delete the `.git` folder. It holds the project's entire history.

## Step 6: Go back to the clean view

1. Press **Ctrl+H** again.

Ignored and hidden items disappear, and the status bar shows **.gitignore applied** once more.

## Step 7: Keep several projects one key away

1. In the top folder of each project you work on, press **Ctrl+D**.

Each one is now a quick nav. To switch projects, press **Tab**, type a few letters of the project name, and press **Enter**.

## How the rules work

- Rules are read from the folder you are in, up to the top of the project. A `.gitignore` in a subfolder applies there.
- Outside a git project, `.gitignore` files have no effect.
- One switch, **Ctrl+H**, controls hidden files, dot-folders and ignored files together.

## What you learned

- Inside a git project, Dirtle hides what `.gitignore` excludes.
- **Ctrl+H** shows everything, including `.git` and build output.
- Sort by size or use the treemap to see what build output costs.
- Build output is safe to delete. `.git` is not.

## Next

Continue with [Tutorial 7: Automate with MCP](t7-automate-with-mcp.md).

For reference, see [Hidden items and .gitignore](hidden.md).
