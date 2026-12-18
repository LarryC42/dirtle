# Tutorial 7: Automate with MCP

**Level:** Advanced · **Time:** 15 minutes

By the end you will have an AI assistant driving Dirtle: answering questions about your disk and tidying folders while you watch.

You need an assistant that supports the Model Context Protocol (MCP), such as Claude.

## How it works

Dirtle can run as an MCP server. The assistant sends requests such as "navigate here" or "how big is this folder", and Dirtle does them and replies. Everything you can do in the window, the assistant can do through tools.

## Step 1: Find where Dirtle is installed

1. Note the full path to `dirtle.exe`. You will need it in the next step.

## Step 2: Tell your assistant about Dirtle

1. Open your assistant's MCP settings file.
2. Add an entry for Dirtle:

```json
{
  "mcpServers": {
    "dirtle": {
      "command": "C:\\path\\to\\dirtle.exe",
      "args": ["--mcp", "--show"]
    }
  }
}
```

3. Replace the path with the one from step 1. Keep the doubled backslashes.
4. Restart the assistant.

The `--show` option opens a Dirtle window that mirrors what the assistant does. Leave it out once you trust the setup and want it to run unseen.

## Step 3: Ask a read-only question

Start with something that cannot change anything.

1. Ask the assistant:

> What are the five largest folders in my Downloads folder?

Watch the Dirtle window. It goes to Downloads, waits for the sizes, and the assistant reports the answer.

Behind the scenes the assistant called `navigate`, then `wait_idle`, then read the sizes from the state.

## Step 4: Ask it to explain a drive

1. Ask:

> Look at C:\Users and tell me what is using the most space. Go three levels deep.

The assistant walks the tree using `dir_size` and `list_dir`. These two tools read folders without moving the window, so they are the right choice for questions.

## Step 5: Let it organise something

Now try a change. Use a practice folder first.

1. Create a folder with a mix of files in it: some pictures, some documents, some installers.
2. Ask:

> In C:\Temp\practice, make folders named Pictures, Documents and Installers, and move each file into the right one.

Watch the window as the assistant creates the folders with `new_folder`, then selects, cuts and pastes each group.

> [!NOTE]
> Paste never overwrites, and delete always uses the Recycle Bin. Those two rules apply to the assistant as well, so its mistakes can be undone.

## Step 6: Ask for a clean-up plan, then approve it

For anything that deletes, ask for a plan first.

1. Ask:

> Find build output folders under C:\Projects that are larger than 500 MB. List them with sizes. Do not delete anything yet.

2. Read the list.
3. If you agree, reply:

> Delete the first three.

The assistant calls `delete`, and the folders go to the Recycle Bin.

> [!WARNING]
> Always read what an assistant plans to delete before you approve it. Check the Recycle Bin before you empty it.

## Step 7: Measure how fast your disk is

1. Ask:

> Run bench_scan on C:\Windows\System32 and explain the result.

The `bench_scan` tool times Dirtle's listing and sizing methods, comparing one processor core with several. It is a quick way to see how much the parallel scan gains on your hardware.

## Writing your own client

You do not need an assistant. Any program can drive Dirtle.

1. Start `dirtle --mcp`.
2. Write one JSON-RPC request per line to its standard input.
3. Read one reply per line from its standard output.

A request to go to a folder looks like this:

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"navigate","arguments":{"path":"C:\\Windows"}}}
```

Send `tools/list` to get every tool with its arguments.

## What you learned

- `dirtle --mcp` runs the server. Add `--show` to watch it work.
- Ask read-only questions first. `list_dir` and `dir_size` never move the window.
- `wait_idle` makes sure sizes are complete before they are read.
- Ask for a plan before any delete, and approve it yourself.
- Paste never overwrites and delete uses the Recycle Bin, for people and assistants alike.

## You have finished the tutorials

You now know Dirtle from first launch to full automation. Keep [Keyboard shortcuts](shortcuts.md) handy, and see [Automation with MCP](automation.md) for the complete tool list.
