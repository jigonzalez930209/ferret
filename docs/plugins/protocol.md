# Protocol reference

Protocol version **5** (`api = 5` in the manifest). Ferret still loads the plugins with `api = 1`
to `4` unchanged. The environment variable `FERRET_PLUGIN_API` holds the version
spoken by the running Ferret.

## What is new in API 5

Ferret 0.47.

- **Columns in the list** (`[[columns]]`, capability `columns`): [what a plugin knows of each
  file](#columns-api-5), to sort and filter by it.
- **Small pictures** (`thumbnails = ["ext"]`, capability `thumbnails`): [the picture of a
  file](#thumbnail-render-api-5) in the grid.
- **Text for the search** (`text = ["ext"]`, capability `text`): [what a file
  says](#text-extract-api-5), found with `content:`.
- **Places** (`[[places]]`, capability `places`): [something that is browsed as a
  folder](#places-api-5), in the sidebar.
- **Conversions** (`[[converters]]`, capability `convert`): [formats for the menu **Convert
  to…**](#convert-run-api-5).
- **A manifest of its own**, `plugin.api5.toml`, read before the older ones. A Ferret older than
  0.47 does not look at it, and uses `plugin.api4.toml`, `plugin.api3.toml` or `plugin.toml`.

These run by themselves while the user looks at files, with the sandbox and the limits of the
previews. Files that are only in the cloud are not asked about.

## What is new in API 4

Ferret 0.32. What needs 0.33 says so.

- **Programs that stay ready** (`session = true`, capability `session`). Ferret keeps the
  program running and sends it [one request after another](#sessions-api-4), so the next answer
  does not wait for it to start.
- **Documents without a limit of pages** (`lazy_pages = true` in the previewer, capability
  `lazy-pages`). Ferret asks for [each page](#preview-page-api-4) when it is looked at, sharper
  when it is enlarged, and for the text when the user searches.
- **Controls in the header of a preview** (`[[previewers.controls]]`, capability `controls`):
  [lists, switches, chips and short texts](#controls-api-4) whose values come in `options`.
- **A manifest of its own**, `plugin.api4.toml`, read before `plugin.api3.toml` and
  `plugin.toml`. When it `requires` something this Ferret does not have, the next one is used:
  a plugin can go on working on every version.
- **Forms** (`[[actions.fields]]`, capability `forms`, Ferret 0.33): an action can ask for
  [several values of different types](#forms-api-4), which Ferret checks.
- **Tables of any size** (the block [`datagrid`](#the-datagrid-block-api-4), capability
  `datagrid`, Ferret 0.33): Ferret asks for the rows in sight, and the user sorts, filters,
  copies and exports them.
- **Listeners** (`[[listeners]]`, capability `listeners`, Ferret 0.33): programs that
  [wait for something in the background](#listeners-api-4), when the user turns them on.

- **Over a picture** (`overlay`, Ferret 0.34): its [real size and the texts in
  it](#over-a-picture-ferret-0-34), to measure it and to select them.
- **Cards for listeners** (`listener-cards`, Ferret 0.40): [how far something is, where it was saved
  and the ports it needs](#listeners-api-4).
- **Pictures among the blocks** (the block [`picture`](#the-picture-block-ferret-0-35), Ferret 0.35).
- **Models in parts** (`scene-v2`, Ferret 0.34): the `scene` can end with a tree of named parts.

Ferret 0.32 does not know the keys `fields` and `listeners`, and refuses a manifest with them. A
plugin that has to work there too keeps them in `plugin.api4.toml`, with
`requires = ["forms"]` or `["listeners"]`, and a `plugin.api3.toml` without them next to it.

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
  - Without `exec`, it cannot start other programs: new processes are refused with `EPERM`, and
    threads are not (Ferret 0.35). Declare `exec` if yours starts any, also in its previews.
  - `write` makes the selected files' folders writable, and `network` restores
    the network.
  - Without bubblewrap, plugins run as before. Settings → Plugins says so.
- **Sandbox on Windows** (Ferret 0.35). The program has no privileges and its memory is capped
  with that of all it starts, which ends with Ferret.
  - Without `write` nor `exec` it has low integrity: it can only change the folder of its data and that of
    `TEMP`, which is one for the plugins. Its own folder is read-only.
  - Without `exec` it cannot start other programs, and it has no console. With it, what it runs
    can do what the user can, and so change files too.
  - The network is not cut.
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
| `api` | integer | yes | From `5` to `1`, the original protocol |
| `command` | array of strings | yes | Program and arguments, run with the plugin folder as working directory |
| `actions` | array of tables | no | Context-menu actions (below) |
| `previewers` | array of tables | no | Previewers (below) |
| `requires` | array of strings | no | Capabilities it needs (API 2) |
| `permissions` | array of `read` \| `write` \| `network` \| `exec` | no | What it asks to do (API 2) |
| `widgets` | array of tables | no | My PC cards: `id`, `title`, optional `icon`; `place = "sidebar"` shows it in the sidebar instead (Ferret 0.21) (API 2) |
| `marks` | bool | no | Marks the files of folders in a Git repository (API 3) |
| `session` | bool | no | The program answers requests until its input ends, and is kept ready (API 4) |
| `listeners` | array of tables | no | What it can do [in the background](#listeners-api-4) (API 4) |
| `columns` | array of tables | no | [Columns](#columns-api-5) for the list (API 5) |
| `thumbnails` | array of strings | no | Extensions whose [small picture](#thumbnail-render-api-5) it gives (API 5) |
| `text` | array of strings | no | Extensions whose [text](#text-extract-api-5) it gives (API 5) |
| `places` | array of tables | no | [Places](#places-api-5) that are browsed as folders (API 5) |
| `converters` | array of tables | no | What it [turns into other formats](#convert-run-api-5) (API 5) |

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
| `fields` | array of tables | `[]` | A [form](#forms-api-4) to fill in first, sent as `form`; not with `input` (API 4) |
| `titles`, `inputs`, `confirms` | table | none | The texts by language: `{ es = "…" }` (API 3) |

### Forms (API 4)

```toml
[[actions.fields]]
id = "copies"
type = "number"
label = "Copies"
labels = { es = "Copias" }
help = "Of each page."
helps = { es = "De cada página." }
min = 1
max = 99
whole = true
value = 1
```

| `type` | Shown as | In `form` | Its own keys |
|---|---|---|---|
| `text` | A line | A string, without spaces around it | |
| `password` | A line that is not shown | A string, as it was typed | It cannot have a `value` |
| `number` | A line | A number; `null` when it is empty | `min`, `max`, `whole` (without decimals) |
| `select` | A list | The id of the option; `null` for none | `options`, as those of a [control](#controls-api-4). It begins with the first one |
| `checkbox` | A box | `true` or `false` | |
| `page_range` | A line: `1-3, 5, 8-` | `[[1,3],[5,5],[8,null]]`; `[]` for all the pages | |

At most 20 fields. `value` is what a field has when the form opens. One cannot be left empty
unless it has `required = false`. Ferret says what is wrong next to each field, and the action
only runs with everything right:

```json
{"method":"action/run","params":{"action":"print","paths":["/home/me/a.pdf"],
 "form":{"copies":2,"pages":[[1,3]]}}}
```

With `batch`, the form is filled in once and sent with every file. With `confirm`, its question is
over the form. Check that a page exists: Ferret does not know how many there are. A `password` is
not kept or written anywhere by Ferret; take the same care, and do not put it in the arguments of
another program, where everyone can see it. Actions with a form are not offered in Automation Rules.

### Forms over the pages (API 4)

A previewer with `lazy_pages` can say in `fill` where the fields of a document are (capability
`fill`, Ferret 0.34.1). The user fills them in over the pages, at full window:

```json
{"action":"fill","fields":[
 {"id":"name","page":1,"area":[0.1,0.2,0.5,0.03],"type":"text","label":"Your name","value":"","required":true},
 {"id":"size","page":1,"area":[0.1,0.3,0.03,0.02],"type":"radio","value":"","option":"small"}]}
```

`area` is the left, top, width and height as parts of the page, from 0 to 1. `type` is `text`,
`checkbox`, `radio` or `select`. A field that is seen in several places, as a `radio`, is there once for
each, with the same `id`. `value` is what it has: of a `select`, the `id` of one of its `options`; of a
`checkbox` or a `radio`, the `option` of the one that is on, or empty. A text can also have `multiline`,
`longest` (the most letters) and `size` (how high its letters are, as a part of the page).

**Save a copy** runs `action` (declared with `when = "result"`) and sends in `form` only the fields that
have changed, by their `id` and always as a text. The action writes a new file.

### `[[previewers]]`

| Key | Type | Meaning |
|---|---|---|
| `extensions` | array of strings | File extensions this plugin previews. A file without one (`Dockerfile`) is matched by its name, in lower case |
| `directories` | bool | If true, Ferret calls the plugin for a selected folder. An empty or failed reply falls back to the folder listing. Used by the Git viewer. |
| `lazy_pages` | bool | Its documents are drawn page by page with `preview/page` (API 4) |
| `controls` | array of tables | What can be chosen in the header of the preview, at most 8 (API 4) |

### Controls (API 4)

```toml
[[previewers.controls]]
id = "by"
type = "choice"
label = "Group by"
labels = { es = "Agrupar por" }
options = [{ id = "day", label = "Day" }, { id = "week", label = "Week" }]
value = "week"
```

| `type` | Shown as | In `options` | Without `value` |
|---|---|---|---|
| `choice` | A list | The id of the option | The first one |
| `toggle` | A switch | `true` or `false` | `false` |
| `chips` | Any number of a few | The ids that are on | None |
| `text` | A field, sent with Enter or on leaving it | Up to 200 characters | Empty |

Every request about the preview has the value of each control of the manifest, and when one
changes the preview is asked for again: `"options":{"by":"week"}`. The answer to
`preview/render` can bring its own `controls`, written in the same way, in place of those of the
manifest: the sheets of a workbook, or the chapters of a book. The ones in an answer are in
`options` only once the user has changed them.

## Messages

Without `session`, every call is one [JSON-RPC 2.0](https://www.jsonrpc.org/specification) request
written as a single line to the program's stdin. Stdin is then closed. The program
writes a single response line to stdout and exits. It can say
[how far it is](#progress-api-3) before that.

### Sessions (API 4)

With `session = true` the program stays running. It reads a line, answers it with a line that
has **the same `id`**, and waits for the next one:

```python
for line in sys.stdin:
    request = json.loads(line)
    result = answer(request["method"], request["params"])
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)
```

- One request at a time. If another one cannot wait, Ferret starts a second program, up to three.
- `action/run` always has a program of its own, which gets one request and the end of its input.
  The loop above works for it as it is.
- It is closed after 90 seconds without work, when it keeps more than 512 MB while it rests, when
  its permissions change and when Ferret is closed. If it breaks, Ferret starts it again and asks
  once more. Keep in it only what can be made again.
- Write nothing else to stdout: what is not a message ends it.
- Close the files after each answer. On Windows an open file cannot be renamed or deleted.
- It is confined as any other. A request that needs other permissions goes to another program.

### `action/run`

```json
{"jsonrpc":"2.0","id":1,"method":"action/run",
 "params":{"action":"count","paths":["/home/me/a.txt","/home/me/b.txt"]}}
```

`paths` are absolute. For `background` actions it holds the current folder. In API 3 there
can also be `target`, the id of the row or badge, and `input`, the text typed. In API 4, `form`
has the values of its [form](#forms-api-4).

### `preview/render`

```json
{"jsonrpc":"2.0","id":1,"method":"preview/render","params":{"path":"/home/me/data.csv"}}
```

With `lazy_pages`, it answers with `total_pages` and, if it knows them, the `page_sizes` as
`[[width, height], …]` in any unit: the ones missing are as the first. It can bring the first
pages in `frames`, but it does not have to. Up to 20,000 pages.

### `preview/page` (API 4)

```json
{"jsonrpc":"2.0","id":7,"method":"preview/page","params":{"path":"/home/me/book.pdf","dark":true,
 "parts":[{"page":12,"width":768},{"page":3,"width":8192,"area":[1024,0,1024,1024]}]}}
```

Answers with one picture in `frames` for each of the `parts`, **in the same order**. `page` begins
at 1, and `width` is that of the whole page in pixels. With `area` (left, top, width and height,
in pixels of a page of that width), only that piece: it is what is asked for when a page is seen
very large. For a page that cannot be drawn, put `{}` in its place; Ferret says so there.

```json
{"jsonrpc":"2.0","id":8,"method":"preview/page","params":{"path":"/home/me/book.pdf","dark":false,
 "text":{"first":21,"count":20}}}
```

When the user searches, Ferret asks for the text, some pages at a time. The answer has it in
`text`, with a form feed (`\u000c`) between one page and the next. The text that already came with
`preview/render` is not asked for again, apart from its last page, which may have been cut.

### `data/query` (API 4)

Rows of a [`datagrid`](#the-datagrid-block-api-4). Ferret 0.33.

```json
{"jsonrpc":"2.0","id":1,"method":"data/query","params":{"path":"/home/me/sales.db",
 "query":{"grid":"sales","first":400,"count":200,
  "sort":{"column":2,"descending":true},"filter":{"text":"ana","column":0}}}}
{"jsonrpc":"2.0","id":1,"result":{"data":{"rows":[["Ana",3,null]],"total":401}}}
```

- `first` counts from 0, once the rows are filtered and sorted. `total` is how many there are with
  that filter. Without `sort` or `filter`, there is none; without `column`, the text can be in
  any of them. Whether capitals matter is up to the plugin.
- `path` is the file of the preview, or the first one the action was run on. The `options` of the
  [controls](#controls-api-4) come too.
- A value is a string, a number, `true`, `false`, or `null`, which is shown as no value.
- Ferret asks for 200 rows at a time while the user looks, and for 2000 when they are copied or
  exported. Fewer than those asked for can be sent, and Ferret asks for the rest: an answer has
  8 MB at most.
- Use `session = true`, and keep the file open or an index of where its rows begin: the answer to
  a filter over a million rows should take less than a second. It has 60.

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

### Columns (API 5)

```toml
[[columns]]
id = "artist"
title = "Artist"
titles = { es = "Artista" }   # optional
extensions = ["mp3", "flac"]
right = false                 # true for numbers
```

The user shows a column with a right click on the titles of the list, or in **Settings ›
General**. Then `files/columns` asks for some files of a folder, 200 at most:

```json
{"path":"/home/ana/Music","names":["a.mp3","b.mp3"],"columns":["artist"]}
```

```json
{"columns":{"a.mp3":{"artist":"Nina"},"b.mp3":{"artist":{"text":"3 min","sort":180}}}}
```

A value is a text, a number, or both: what is shown and the number it is sorted by. Leave out what
is not known. In a filter, the `id` is one more operator: `artist:nina`, `pages:>10`. A file is
asked about again only when it changes.

### `thumbnail/render` (API 5)

`params`: `path` and `size`, the most pixels of a side. The answer has one picture in `frames`,
written in `ferret-plugin-frames` as those of a preview. Ferret keeps it.

### `text/extract` (API 5)

`params`: `path`. The answer has the text in `text`, with a form feed between pages if it has
them. It has 30 seconds. An empty text is a file without any.

### `convert/run` (API 5)

```toml
[[converters]]
from = ["docx", "odt"]
to = ["pdf"]
```

`params`: `path`, `to` (`"pdf"`) and `out`, the new file to write, in an empty folder where the
plugin may always write. Ferret puts it next to the original under a name that is free, so it
needs no permission. It can tell its [progress](#progress-api-3).

### Places (API 5)

```toml
[[places]]
id = "phone"
title = "My phone"
icon = "smartphone"   # optional
writes = true         # files can be put, renamed and deleted in it
```

Ferret opens it as it does with a server: folders are read when they are opened, files are copied
from it and to it with their progress, and opening a file opens a copy. Paths are relative to the
place, `"DCIM/a.jpg"`, and `""` is its first folder. Every request has `place`, the id.

| Request | `params` | Answer |
|---|---|---|
| `place/list` | `path` | `items`: `[{"name": "a.jpg", "folder": false, "size": 120, "modified": 1767052800}]` |
| `place/get` | `path`, `out` | Nothing: the file is written as `out` |
| `place/put` | `path`, `file` | Nothing: `file` is copied to `path`, which does not exist |
| `place/folder` | `path` | Nothing: the folder is made |
| `place/rename` | `path`, `name` | Nothing: it has that name now, in the same folder |
| `place/delete` | `path` | Nothing: a file or an empty folder is deleted |

The last four are only sent with `writes = true`. Names with `/` or `\` are ignored. A place that
goes online needs the permission `network`, which is asked for when it is opened. With
`session = true` it does not have to connect each time.

### Response

```json
{"jsonrpc":"2.0","id":1,"result":{"message":"3 files","text":"…","refresh":false}}
```

| Field | Type | Meaning |
|---|---|---|
| `message` | string, optional | Short text shown as a notification |
| `text` | string, optional | Monospace text: the preview, or the content of the result window for actions |
| `refresh` | bool, default `false` | Reload the current folder after the action |
| `blocks` | array, optional | Rich content: `heading`, `paragraph`, `code`, `table`, `slide`, `quote`, `item`, `rule`, `graph`, `choices`, `datagrid` and `picture`. An `item` can carry `depth` (0 = top) for nested lists |
| `frames` | array, optional | Pictures (`path`, `width`, `height`, `delay_ms`, `label`). Files written to `ferret-plugin-frames` in the temporary folder are deleted once read |
| `scene` | string, optional | The path of a 3D model that Ferret draws and the user turns by hand (capability `scene`, Ferret 0.29). Written to `ferret-plugin-frames` as the `frames`; the format is described in [`scene.rs`](https://github.com/jigonzalez930209/ferret/blob/main/crates/ferret-core/src/scene.rs). With the capability `scene-v2` (Ferret 0.34) it can have named parts and a unit |
| `overlay` | object, optional | What goes [over the picture](#over-a-picture-ferret-0-34) of the file (capability `overlay`) |
| `actions` | array of strings, optional | Ids of the actions to show as buttons above the answer (API 3) |
| `changes` | array, optional | Files to rename or move once the user agrees: `[{"from":"/a/x.txt","to":"/a/Notes/x.txt"}]` (Ferret 0.28) |
| `total_pages` | integer, optional | The pages of the document, when `frames` has only some |
| `page_sizes` | array, optional | The size of each page, with `lazy_pages` (API 4) |
| `arrange` | string, optional | With `lazy_pages`, the id of the action that saves the pages in the order the user gives them (capability `arrange`, Ferret 0.34.1). It gets the order in `input`: `3,1-2@90` is the third page, and then the first two turned 90° to the right. It writes a new file |
| `fill` | object, optional | With `lazy_pages`, the [form](#forms-over-the-pages-api-4) of the document (capability `fill`, Ferret 0.34.1) |
| `outline` | array, optional | With `lazy_pages`, the headings of the document: `{"title": "Chapter one", "level": 1, "page": 3}`, with pages from 1 (capability `outline`, Ferret 0.34.1) |
| `controls` | array, optional | [Controls](#controls-api-4) for the header of the preview (API 4) |
| `marks` | object, optional | The answer to `folder/marks` (API 3) |
| `columns` | object, optional | The answer to `files/columns` (API 5) |
| `items` | array, optional | The answer to `place/list` (API 5) |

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

### Over a picture (Ferret 0.34)

```json
{"overlay":{"scale":{"width":80,"unit":"mm"},
  "boxes":[{"area":[0.1,0.1,0.2,0.05],"text":"Hello"}]}}
```

- `scale` is how wide the whole picture is. The ruler of Ferret measures with it.
- `boxes` are texts, in the order they are read. `area` is the left, top, width and height as
  parts of the picture, from 0 to 1, so the size in pixels does not matter. One that goes out of
  the picture is left out. There can be 20,000.

A previewer sends it with its `frames`, and it is for a single picture. An action on one picture
can send it too: Ferret opens the picture with the texts marked, and the `actions` of the answer
as buttons beside the one that copies them. Send it only when
`params.ferret.capabilities` has `overlay`, and the text in `text` when it does not.

### The `picture` block (Ferret 0.35)

```json
{"blocks":[{"type":"heading","level":2,"text":"Sales"},
           {"type":"picture","frame":0,"text":"Sales by month"}],
 "frames":[{"path":"/tmp/ferret-plugin-frames/a.png","width":640,"height":480}]}
```

One of the `frames` in its place among the blocks: the plot of a notebook under its cell. `frame` is
its place in `frames`, from 0, and `text` says what it shows. It is seen at its size, or smaller to
fit, and it is not shown again with the other frames. Up to 200, in a preview or in the window of an
action. Send it only when
`params.ferret.capabilities` has `picture`.

### The `datagrid` block (API 4)

```json
{"type":"datagrid","id":"sales","rows":1250000,"sort":true,"filter":true,
 "columns":[{"title":"Name"},{"title":"Units","number":true}]}
```

It has no values: Ferret asks for them with [`data/query`](#data-query-api-4), with the `id` in
`grid`. `sort` and `filter` say what the plugin can do. A column with `number` goes to the right.
Up to 2000 columns. For a few rows, the block `table` is simpler.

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

### Listeners (API 4)

A listener is a program that goes on in the background: one that waits for files from another
device, for example. Ferret 0.33.

```toml
[[listeners]]
id = "receive"
title = "Receive files"
titles = { es = "Recibir archivos" }
description = "Devices in your network can send you files."
descriptions = { es = "Los dispositivos de tu red pueden enviarte archivos." }
icon = "download"
saves = true
```

It is off until the user turns it on, in **Settings › Plugins** or in the command palette, and the
user can choose that it starts with Ferret. While it runs, the status bar shows it with a button
that stops it. It has a program of its own, apart from those of a session, and only one at a time
even with several windows.

```json
{"jsonrpc":"2.0","id":1,"method":"listener/start","params":{"listener":"receive","folder":"/home/me/Downloads"}}
```

`folder` is only there with `saves` and the permission `write`: it is the one folder that it can
change. To reach the network it needs `network`. Then it writes lines, with no `id`:

| `method` | `params` | |
|---|---|---|
| `listener/status` | `text` | What it is doing, in one line |
| `listener/event` | `id`, `title`, `text`, `ask`, `expires_secs` | Something has happened. With `ask`, Ferret asks the user to accept it |
| `listener/withdraw` | `id` | What it asked about does not matter any more |
| `listener/ports` | `tcp`, `udp`, `blocked` | Where it waits for others (capability `listener-cards`) |

With the capability `listener-cards` (Ferret 0.40):

- An event with `progress`, from 0 to 1, is a card with a bar and **Cancel**. Send it again with the
  same `id` to move it, and end it with an event without `progress`, or withdraw it. If the user
  cancels, the answer is `"accepted":false` with that `id`.
- An event with `saved`, a file or folder inside `folder`, has a button to go to it.
- `listener/ports` tells Ferret which ports it needs. If `blocked` is `true`, or on Windows when
  there is no rule for them, Ferret offers to let the user's own network through the firewall. The
  system asks for the permission. Leave `blocked` out if you cannot know it.
- An action can answer with `"actions":["listener:receive"]`: a button that turns that listener on
  and then runs the same action again.

Other versions ignore these.

Ferret writes these to its input:

```json
{"jsonrpc":"2.0","method":"listener/answer","params":{"id":"a1","accepted":true}}
{"jsonrpc":"2.0","method":"listener/stop","params":{}}
```

- **Ask before you save or send anything**, and do nothing until the answer comes. Say who it is
  and what it wants: `"title":"Phone of Ana"`, `"text":"3 photos, 12 MB"`.
- A question that nobody answers is refused after `expires_secs` (120 if it does not say, from 5 to
  600), and so are the ones that come when five are already waiting.
- After `listener/stop`, or when its input ends, it has 2 seconds to finish. Less when Ferret is
  closing. Then it is killed.
- To end by itself, it answers the first request: with a `result` when all is well, or with an
  `error` whose message is shown. Ferret does not start it again.
- It also stops when the plugin is disabled, updated or removed, and when its permissions change.

### Errors

```json
{"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"cannot read data.csv"}}
```

The `message` is shown to the user. A response that is missing, is not valid JSON,
is larger than 8 MB, or comes after the time limit (30 s for actions, 10 s for
previews) is reported as an error; the process is killed if it is still running.
