# Protocol reference

Protocol version **3** (`api = 3` in the manifest). Ferret still loads `api = 1` and
`api = 2` plugins unchanged. The environment variable `FERRET_PLUGIN_API` holds the version
spoken by the running Ferret.

## What is new in API 3

Ferret 0.24. The Git plugin uses all of it.

- **Graphs.** A `graph` block is a history with its branches as colored lanes. A click on
  a row unfolds its details (`graph/detail`). Rows and badges have a menu with the
  actions whose `when` is `row` or `badge`; a double click on a badge runs the first one.
- **Actions that ask first**: for a text (`input`), or "are you sure?" (`confirm`).
- **Actions for repositories** (`repository = "inside"` or `"outside"`). Inside one, the
  `write` permission covers the whole repository.
- **Marks next to files** (`marks = true`), asked for with `folder/marks`.
- **Windows with blocks.** An action can answer with `blocks`, not only `text`, and name
  the `actions` to show as buttons above them. The window of an action with
  `reads = true` is brought up to date after another one says `refresh`.
- **Languages**: `params.ferret.language` is the language of the interface, and
  `titles`, `inputs` and `confirms` have the texts of an action in others.
- **Two manifests.** Older versions of Ferret refuse keys they do not know. To work on
  them too, keep an API 2 `plugin.toml` and put the new one in `plugin.api3.toml`, which
  Ferret 0.24 reads in its place.
- New capabilities: `input`, `repository`, `marks`, `graph`, `result-actions`
  and `next-previewer`.
- **Files for the next plugin** (Ferret 0.27, capability `next-previewer`). A plugin that
  only knows some files of a kind (invoices among all the `.xml`) can answer
  `preview/render` with an empty result, and the next plugin for that kind is asked. An
  error is shown instead.
- **Where an action is offered** (Ferret 0.27). `beside` (capability of the same name) asks
  for a file in the folder, and `selected`, for a number of items. An entry of `extensions`
  with a dot is the whole name of a file: `compose.yml`.
- **Saving next to a folder** (Ferret 0.27, capability `next-to-folders`). With
  `when = "dir"` or `"any"`, what is made with a chosen folder can be saved next to it, as
  with a file. Until now it could only be saved inside.
- **Progress and Cancel** (Ferret 0.28, capability `progress`). Before its answer, an action
  can write any number of lines that say [how far it is](#progress-api-3). Ferret shows them
  with a Cancel button, and `timeout_secs` starts again with each one: an action can work for
  up to 12 hours, as long as it does not go silent.
- **Choosing from a list** (Ferret 0.28, capability `choices`): a block with things to pick,
  each with the button of an action.
- **Proposing changes** (Ferret 0.28, capability `changes`). The answer has files to rename or
  move. Ferret shows them, does those that the user accepts, and can undo them. The plugin needs
  no `write` permission for it.
- **A folder for its data** (Ferret 0.28, capability `data`). With `data` in its `requires`,
  the environment variable `FERRET_PLUGIN_DATA` has the path of a folder that updates do not
  touch, and which is deleted when the plugin is uninstalled. It can always write in it.
- **The pages of a document**: several `frames` without `delay_ms` are shown one under
  another. A form feed (`\u000c`) in `text` begins the next page: a search goes to the page
  of the word.
- In the sandbox, a file or folder in `/tmp` is visible when the call is about it. With
  `network` and `exec` granted, the plugin can use the SSH agent.

## What is new in API 2

- **Capability negotiation.** Every request carries
  `params.ferret = {"api": 2, "capabilities": [...]}`. A manifest can list the
  capabilities it cannot work without in `requires`. An older Ferret that lacks one
  refuses the plugin with "update Ferret" instead of failing later. Capabilities:
  `actions`, `previewers`, `blocks`, `frames`, `pages`, `toolbar`, `widgets`,
  `batch`, `permissions`, `sandbox` and `directories`.
- **Permissions** (`permissions = ["write", "network", "exec"]`). Reading files is
  always allowed. Each other permission is asked once, the first time an action
  runs, and can be revoked in Settings → Plugins. A previewer that asks for `exec` is
  not called once that permission is revoked.
- **Sandbox.** On Linux with bubblewrap, plugins run confined:
  - The whole file system is read-only. `/tmp` is private, except
    `/tmp/ferret-plugin-frames` for preview images. The plugin's own folder stays
    writable.
  - No network.
  - Memory, file size and open files are capped.
  - `write` makes the selected files' folders writable, and `network` restores
    the network.
  - Without bubblewrap, plugins run as before. Settings → Plugins says so.
- **Toolbar buttons** (`toolbar = true` and `icon = "<lucide name>"` on an action).
- **Batch actions** (`batch = true`): with several files selected, Ferret calls the
  action once per file, with a progress bar and Cancel.
- **My PC widgets** (`[[widgets]]`): cards filled by `widget/render`, refreshed every
  minute while My PC is shown.

Ready-made templates in Python, JavaScript and Rust are in
[`plugins/templates`](https://github.com/jigonzalez930209/ferret/tree/main/plugins/templates).

## Manifest (`plugin.toml`)

| Key | Type | Required | Meaning |
|---|---|---|---|
| `id` | string | yes | Unique id. The first plugin found with an id wins. |
| `name` | string | yes | Shown in Settings |
| `version` | string | yes | Shown in Settings |
| `description` | string | no | Shown in Settings |
| `api` | integer | yes | `3`, `2`, or `1` for the original protocol |
| `command` | array of strings | yes | Program and arguments, run with the plugin folder as working directory |
| `actions` | array of tables | no | Context-menu actions (below) |
| `previewers` | array of tables | no | Previewers (below) |
| `requires` | array of strings | no | Capabilities it needs (API 2) |
| `permissions` | array of `read` \| `write` \| `network` \| `exec` | no | What it asks to do (API 2) |
| `widgets` | array of tables | no | My PC cards: `id`, `title`, optional `icon`; `place = "sidebar"` shows it in the sidebar instead (Ferret 0.21) (API 2) |
| `marks` | bool | no | Marks the files of folders in a Git repository (API 3) |

Unknown keys are rejected, so a typo is reported instead of silently ignored.

### `[[actions]]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `id` | string | | Sent back in the request |
| `title` | string | | Menu label |
| `when` | `file` \| `dir` \| `any` \| `background` \| `row` \| `badge` \| `result` | `file` | `row`, `badge`: on a graph. `result`: only as a button above an answer (API 3). `file`: only files are selected. `dir`: only folders. `any`: anything. `background`: right-click on empty space; receives the current folder. |
| `extensions` | array of strings | `[]` | Lower case, no dot. Empty means every file. One with a dot is a whole name: `compose.yml` (Ferret 0.27) |
| `beside` | array of strings | `[]` | Offered only in a folder with one of these files (Ferret 0.27) |
| `selected` | integer | any | Offered only with this many items selected (Ferret 0.27) |
| `icon` | string | none | [Lucide](https://lucide.dev/icons) icon name for the toolbar button |
| `toolbar` | bool | `false` | Also show it as a toolbar button |
| `batch` | bool | `false` | One call per selected file, with progress and Cancel |
| `input` | string | none | Label of a text to ask for first, sent as `input` (API 3) |
| `confirm` | string | none | Question to ask first. `{name}` here and in `title` is the row or badge (API 3) |
| `repository` | `inside` \| `outside` | none | Offered only inside, or outside, a Git repository (API 3) |
| `badges` | array of badge kinds | `[]` | For `when = "badge"`: only for these (API 3) |
| `reads` | bool | `false` | It only shows something: its window can be brought up to date (API 3) |
| `timeout_secs` | integer | `30` | Time limit, up to 600 (API 3). It starts again with each line of progress |
| `titles`, `inputs`, `confirms` | table | none | The texts by language: `{ es = "…" }` (API 3) |

### `[[previewers]]`

| Key | Type | Meaning |
|---|---|---|
| `extensions` | array of strings | File extensions this plugin previews. A file without one (`Dockerfile`) is matched by its name, in lower case |
| `directories` | bool | If true, Ferret calls the plugin for a selected folder. An empty or failed reply falls back to the folder listing. Used by the Git viewer. |

## Messages

Every call is one [JSON-RPC 2.0](https://www.jsonrpc.org/specification) request
written as a single line to the program's stdin. Stdin is then closed. The program
writes a single response line to stdout and exits. It can say
[how far it is](#progress-api-3) before that.

### `action/run`

```json
{"jsonrpc":"2.0","id":1,"method":"action/run",
 "params":{"action":"count","paths":["/home/me/a.txt","/home/me/b.txt"]}}
```

`paths` are absolute. For `background` actions it holds the current folder. In API 3 there
can also be `target`, the id of the row or badge, and `input`, the text typed.

### `preview/render`

```json
{"jsonrpc":"2.0","id":1,"method":"preview/render","params":{"path":"/home/me/data.csv"}}
```

### `widget/render` (API 2)

```json
{"jsonrpc":"2.0","id":1,"method":"widget/render","params":{"widget":"today","dark":true}}
```

The card shows `message` large and `text` below it.

### `graph/detail` (API 3)

```json
{"jsonrpc":"2.0","id":1,"method":"graph/detail","params":{"path":"/home/me/repo","target":"90d148c"}}
```

Answers with the `blocks` to unfold under that row.

### `folder/marks` (API 3)

```json
{"jsonrpc":"2.0","id":1,"method":"folder/marks","params":{"path":"/home/me/repo/src"}}
{"jsonrpc":"2.0","id":1,"result":{"marks":{"main.rs":{"text":"M","kind":"warning","tip":"Modified"}}}}
```

Up to three letters by file name. `kind` is `success`, `warning`, `danger` or `muted`.

### Response

```json
{"jsonrpc":"2.0","id":1,"result":{"message":"3 files","text":"…","refresh":false}}
```

| Field | Type | Meaning |
|---|---|---|
| `message` | string, optional | Short text shown as a notification |
| `text` | string, optional | Monospace text: the preview, or the content of the result window for actions |
| `refresh` | bool, default `false` | Reload the current folder after the action |
| `blocks` | array, optional | Rich content: `heading`, `paragraph`, `code`, `table`, `slide`, `quote`, `item`, `rule`, `graph` and `choices`. An `item` can carry `depth` (0 = top) for nested lists |
| `frames` | array, optional | Pictures (`path`, `width`, `height`, `delay_ms`, `label`). Files written to `ferret-plugin-frames` in the temporary folder are deleted once read |
| `scene` | string, optional | The path of a 3D model that Ferret draws and the user turns by hand (capability `scene`, Ferret 0.29). Written to `ferret-plugin-frames` as the `frames`; the format is described in [`scene.rs`](https://github.com/jigonzalez930209/ferret/blob/main/crates/ferret-core/src/scene.rs) |
| `actions` | array of strings, optional | Ids of the actions to show as buttons above the answer (API 3) |
| `changes` | array, optional | Files to rename or move once the user agrees: `[{"from":"/a/x.txt","to":"/a/Notes/x.txt"}]` (Ferret 0.28) |
| `marks` | object, optional | The answer to `folder/marks` (API 3) |

Of the `changes`, Ferret ignores those that are not about what the action was run on: what is
inside a chosen folder can go to another place inside it, and a chosen file can get another
name in its folder. Nothing is ever overwritten, and either all are done or none.

### Progress (API 3)

One line each time, before the answer. Ferret 0.28 or later:

```json
{"method":"progress","params":{"done":0.42,"text":"holiday.mp4 · 3 of 7"}}
```

`done` goes from 0 to 1; leave it out when it is not known. Send them only when
`params.ferret.capabilities` has `progress`: an older Ferret takes the first line as the
answer. When the user cancels, the program is killed.

### The `choices` block (API 3)

```json
{"type":"choices","items":[
 {"id":"a1","title":"Phone of Ana","detail":"192.168.1.20","action":"send"}]}
```

Each one has a button with the title of its `action`, which is one with `when = "result"`. The
action is run on the same files, with the `id` in `target`.

### The `graph` block (API 3)

```json
{"type":"graph","headers":["Hash","Author"],"rows":[
 {"id":"90d148c","text":"Merge ui","lane":0,"color":0,"hollow":true,
  "top":[[0,0,0]],"bottom":[[0,0,0],[0,1,1]],
  "badges":[{"id":"refs/heads/main","text":"main","kind":"current"}],
  "columns":["90d148c","Ana"]}]}
```

`top` has the lines from the top of the row to its centre, and `bottom` from there to the
next row, each one as `[from lane, to lane, color]`. A badge is `current`, `branch`,
`remote`, `tag`, `stash` or `other`. `hollow` draws a ring, and `pending` marks a row that
is not in the history yet.

### Errors

```json
{"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"cannot read data.csv"}}
```

The `message` is shown to the user. A response that is missing, is not valid JSON,
is larger than 1 MB, or comes after the time limit (30 s for actions, 10 s for
previews) is reported as an error; the process is killed if it is still running.
