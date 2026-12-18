# Tutorial 2: Find anything fast

**Level:** Beginner · **Time:** 7 minutes

By the end you will be able to reach any folder by typing, jump by path, and recover from a path that is partly wrong.

## Step 1: Drill down by typing

You will walk three folders deep without touching the mouse.

1. Click **Home** in the left column.
2. Type the first few letters of a folder you can see, such as `doc`.
3. Press **Enter**. You are inside it, and the filter has cleared.
4. Type a few letters of a folder in there and press **Enter** again.

That is the core rhythm of Dirtle: **type, Enter, type, Enter**.

![A filter of sys in the Windows folder](../img/filter.png)

## Step 2: Come back up, with your filters

1. Press **Backspace**. You go up one folder.

Look at the filter box. The letters you typed in this folder are back, and the folder you just left is selected.

2. Press **Backspace** again. The same thing happens one level up.

> [!NOTE]
> Backspace goes up only when the filter is empty. If text is in the box, the first presses delete it. **Alt+Up** goes up no matter what.

## Step 3: Steer with the arrow keys

Sometimes several items match.

1. Type a short filter that matches a few items, such as `a`.
2. Press **Down** to move through the matches. You are still in the filter box.
3. Press **End** to jump to the last match and **Home** to return to the first.
4. Press **Enter** to open whichever one is selected.

## Step 4: Jump with a path

1. Press **Esc** to clear the filter.
2. Type `C:\Windows` and press **Enter**.

You are in the Windows folder. Dirtle saw the `\` and treated your text as a path.

3. Now type `..\Users` and press **Enter**.

`..` means "up one". You went up to `C:\`, then into `Users`.

> [!TIP]
> You can paste a path too. Copy one from an email or a terminal, press **Ctrl+V**, then **Enter**.

## Step 5: Get close when the path is wrong

1. Type `C:\Windows\Sistem32\drivers` and press **Enter**. The folder name is misspelled on purpose.

You land in `C:\Windows`, which is as far as the path was right. The filter now shows `Sistem32\drivers`, the part that did not match, and nothing is highlighted.

2. Clear the filter with **Esc**, type `sys`, and press **Enter** to carry on by hand.

## Step 6: Copy where you are

1. Click the path beside the tabs.

The status bar says the path was copied. Paste it anywhere you need it.

## What you learned

- **Type, Enter** drills down. **Backspace** comes back with your filter and your place.
- Arrow keys, **Home** and **End** work from inside the filter box.
- Text with `\` or a drive letter is a path. `..` goes up.
- A wrong path still takes you as far as it can, and shows what is left.
- Click the path to copy it.

## Next

Continue with [Tutorial 3: Keyboard only](t3-keyboard-only.md).

For reference, see [The filter box and typed paths](filter.md).
