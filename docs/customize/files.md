# Files and folders

Ferret keeps its files in the standard places of each system.

| | Linux | Windows | macOS |
|---|---|---|---|
| Config folder | `~/.config/ferret-rs/` | `%APPDATA%\ferret-rs\` | `~/Library/Application Support/ferret-rs/` |
| Settings | `settings.toml` in the config folder | same | same |
| Custom themes | `themes/*.toml` in the config folder | same | same |
| User plugins | `~/.local/share/ferret-rs/plugins/` | `%APPDATA%\ferret-rs\plugins\` | `~/Library/Application Support/ferret-rs/plugins/` |

On Linux, `$XDG_CONFIG_HOME` and `$XDG_DATA_HOME` are honored when set.

## Where plugins are looked for

In this order (the first plugin with a given id wins):

1. The user plugins folder above.
2. Every folder in the `FERRET_PLUGIN_PATH` environment variable (separated by `:` on
   Linux and macOS, `;` on Windows).
3. `plugins/` next to the executable (Windows zip), `../share/ferret-rs/plugins` (Linux
   package) and `Ferret.app/Contents/Resources/plugins` (macOS).

## Logs

Ferret logs warnings to the terminal. For more detail, start it with
`RUST_LOG=debug ferret-rs`.

## Resetting

Close Ferret and delete `settings.toml` to go back to the defaults.
