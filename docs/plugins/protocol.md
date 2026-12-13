# Protocol reference

Protocol version **1** (`api = 1` in the manifest). The environment variable
`FERRET_PLUGIN_API` holds the version spoken by the running Ferret.

## Manifest (`plugin.toml`)

| Key | Type | Required | Meaning |
|---|---|---|---|
| `id` | string | yes | Unique id. The first plugin found with an id wins. |
| `name` | string | yes | Shown in Settings |
| `version` | string | yes | Shown in Settings |
| `description` | string | no | Shown in Settings |
| `api` | integer | yes | Must be `1` |
| `command` | array of strings | yes | Program and arguments, run with the plugin folder as working directory |
| `actions` | array of tables | no | Context-menu actions (below) |
| `previewers` | array of tables | no | Previewers (below) |

Unknown keys are rejected, so a typo is reported instead of silently ignored.

### `[[actions]]`

| Key | Type | Default | Meaning |
|---|---|---|---|
| `id` | string | | Sent back in the request |
| `title` | string | | Menu label |
| `when` | `file` \| `dir` \| `any` \| `background` | `file` | `file`: only files are selected. `dir`: only folders. `any`: anything. `background`: right-click on empty space; receives the current folder. |
| `extensions` | array of strings | `[]` | Lower case, no dot. Empty means every file. |

### `[[previewers]]`

| Key | Type | Meaning |
|---|---|---|
| `extensions` | array of strings | File extensions this plugin previews |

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

### Response

```json
{"jsonrpc":"2.0","id":1,"result":{"message":"3 files","text":"…","refresh":false}}
```

| Field | Type | Meaning |
|---|---|---|
| `message` | string, optional | Short text shown as a notification |
| `text` | string, optional | Monospace text: the preview, or the content of the result window for actions |
| `refresh` | bool, default `false` | Reload the current folder after the action |

### Errors

```json
{"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"cannot read data.csv"}}
```

The `message` is shown to the user. A response that is missing, is not valid JSON,
is larger than 1 MB, or comes after the time limit (30 s for actions, 10 s for
previews) is reported as an error; the process is killed if it is still running.
