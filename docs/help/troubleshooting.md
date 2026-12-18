# Troubleshooting

## I pressed Delete and nothing was deleted

That is by design. **Delete** edits the filter text. To delete files, press **Ctrl+Delete**. Deleted items go to the Recycle Bin.

## Ctrl+C copied text instead of the file

While the filter has text, **Ctrl+A**, **Ctrl+C**, **Ctrl+X** and **Ctrl+V** work on that text. Press **Esc** to clear the filter, then use the key again. The title bar buttons and the right-click dial always act on files.

## Backspace did not go up

**Backspace** goes up only when the filter is empty. With text in the filter it deletes a character. **Alt+Up** always goes up.

## A file I know is there is missing

It is probably hidden. Press **Ctrl+H** to show hidden items, dot-folders, and anything a git project's `.gitignore` excludes. Check that the filter box is empty too.

## A folder's size shows `…`

It is still being measured. The number appears when it is done. The status bar shows how many folders are left.

## A folder's size is 0 but it is not empty

Dirtle may not have permission to read it. Folders it cannot read count as empty.

## I typed a path and ended up somewhere else

Dirtle goes as far along the path as the folders exist, then stops. The part that did not match is left in the filter so you can see it. Fix that part and press **Enter** again.

## A picture shows an icon instead of a thumbnail

Dirtle previews PNG, JPEG, GIF, BMP and WebP. Other formats, and files that cannot be read as a picture, show their icon instead.

## My typing replaced the filter text

When the filter gets the keyboard, its text is selected, so typing starts fresh. Press **End** first to keep the text and add to it.

## I cannot close the last tab

One tab always stays open. Open another with **Ctrl+T** if you want to close this one.

## Where are my quick navs saved?

In `%APPDATA%\filemanager\navs.json`.

## See also

- [Keyboard shortcuts](shortcuts.md)
- [Welcome](welcome.md)
