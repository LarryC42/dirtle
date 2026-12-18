# Hidden items and .gitignore

Dirtle keeps clutter out of the way until you ask for it. One switch controls all of it.

Press **Ctrl+H**, or use the eye button in the title bar.

## What the switch hides

With the switch **off** (the default), Dirtle leaves out:

- Items Windows marks as hidden.
- Items whose name starts with a dot, such as `.git` or `.vscode`.
- Inside a git project, anything the project's `.gitignore` files exclude.

With the switch **on**, everything is shown.

The `..` row is always shown.

## Inside git projects

When the folder you are in belongs to a git project, Dirtle reads the project's `.gitignore` files and hides what they exclude. That usually means build output, dependencies and logs, so you see only the files you work on.

- Rules are read from the current folder up to the top of the project.
- The status bar says **.gitignore applied** while rules are in effect.
- Turn the switch on to see ignored files again.

Outside a git project, `.gitignore` files have no effect.

## Hidden items and sizes

Hidden items still count toward a folder's size. A folder can look almost empty and still be large; turn the switch on to see why.

## See also

- [Folder sizes](folder-sizes.md)
- Tutorial: [Working in git projects](t6-working-in-git-projects.md)
