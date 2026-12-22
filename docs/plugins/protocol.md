# Protocol reference

Protocol version **2** (`api = 2` in the manifest). Ferret still loads `api = 1`
plugins unchanged. The environment variable `FERRET_PLUGIN_API` holds the version
spoken by the running Ferret.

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
| `api` | integer | yes | `2` (or `1` for the original protocol) |
| `command` | array of strings | yes | Program and arguments, run with the plugin folder as working directory |
| `actions` | array of tables | no | Context-menu actions (below) |
| `previewers` | array of tables | no | Previewers (below) |
| `requires` | array of strings | no | Capabilities it needs (API 2) |
| `permissions` | array of `read` \| `write` \| `network` \| `exec` | no | What it asks to do (API 2) |
| `widgets` | array of tables | no | My PC cards: `id`, `title`, optional `icon`; `place = "sidebar"` shows it in the sidebar instead (Ferret 0.21) (API 2) |

Unknown keys are rejected, so a typo is reported instead of silently ignored.

### `[[actions]]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `id` | string | | Sent back in the request |
| `title` | string | | Menu label |
| `when` | `file` \| `dir` \| `any` \| `background` | `file` | `file`: only files are selected. `dir`: only folders. `any`: anything. `background`: right-click on empty space; receives the current folder. |
| `extensions` | array of strings | `[]` | Lower case, no dot. Empty means every file. |
| `icon` | string | none | [Lucide](https://lucide.dev/icons) icon name for the toolbar button |
| `toolbar` | bool | `false` | Also show it as a toolbar button |
| `batch` | bool | `false` | One call per selected file, with progress and Cancel |

### `[[previewers]]`

| Key | Type | Meaning |
|---|---|---|
| `extensions` | array of strings | File extensions this plugin previews. A file without one (`Dockerfile`) is matched by its name, in lower case |
| `directories` | bool | If true, Ferret calls the plugin for a selected folder. An empty or failed reply falls back to the folder listing. Used by the Git viewer. |

## Messages

Every call is one [JSON-RPC 2.0](https://www.jsonrpc.org/specification) request
written as a single line to the program's stdin. Stdin is then closed. The program
writes a single response line to stdout and exits.

### `action/run`

```json
{"jsonrpc":"2.0","id":1,"method":"action/run",
 "params":{"action":"count","paths":["/home/me/a.txt","/home/me/b.txt"]}}
```

`paths` are absolute. For `background` actions it holds the current folder.

### `preview/render`

```json
{"jsonrpc":"2.0","id":1,"method":"preview/render","params":{"path":"/home/me/data.csv"}}
```

### `widget/render` (API 2)

```json
{"jsonrpc":"2.0","id":1,"method":"widget/render","params":{"widget":"today","dark":true}}
```

The card shows `message` large and `text` below it.

### Response

```json
{"jsonrpc":"2.0","id":1,"result":{"message":"3 files","text":"…","refresh":false}}
```

| Field | Type | Meaning |
|---|---|---|
| `message` | string, optional | Short text shown as a notification |
| `text` | string, optional | Monospace text: the preview, or the content of the result window for actions |
| `refresh` | bool, default `false` | Reload the current folder after the action |
| `blocks` | array, optional | Rich content: `heading`, `paragraph`, `code`, `table`, `slide`, `quote`, `item` and `rule`. An `item` can carry `depth` (0 = top) for nested lists |
| `frames` | array, optional | Pictures (`path`, `width`, `height`, `delay_ms`, `label`). Files written to `ferret-plugin-frames` in the temporary folder are deleted once read |

### Errors

```json
{"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"cannot read data.csv"}}
```

The `message` is shown to the user. A response that is missing, is not valid JSON,
is larger than 1 MB, or comes after the time limit (30 s for actions, 10 s for
previews) is reported as an error; the process is killed if it is still running.
