# Logcat viewer

Nice-to-have feature spec for apkshed. Status: implemented.

## Goal

Let the user watch the selected device's log stream from inside OpenIDEA without
leaving the Android Tools panel or typing `adb logcat` by hand.

The IDE already provides a read-only streaming log editor tab
(`host::open_log_tab`, plugin API 1.3). The plugin only has to describe what to
run; the host owns the PTY, the 5,000-line ring buffer, Find, Clear, soft wrap
and the toggles above the output. No polling, no new panel rendering code.

## UX

New section **05 Logcat** at the bottom of the Android Tools panel, below ADB
Commands. One row:

- Label: **Logcat**
- Value: "Device log in an editor tab" (or the current device serial when online)
- Button: **Open logcat** — disabled while no device is online, the same
  `device_disabled` rule the ADB **Run** button uses.

Clicking the button opens (or focuses) an editor tab titled
`Logcat · <serial>` and sets the panel status to "Opened logcat". Opening again
for the same device focuses the existing tab instead of starting a second
`adb logcat`.

## What the tab runs

```
adb -s <serial> logcat -v threadtime
```

Toggles shown above the log output:

| id       | label          | args appended  |
| -------- | -------------- | -------------- |
| `crash`  | Crash buffer   | `-b crash`     |
| `errors` | Errors only    | `*:E`          |

Declaration order matters: toggles append their args in order, and `logcat`
accepts options (`-b`) before the filter spec (`*:E`), so `crash` is declared
first. Turning a toggle off or on restarts the stream — that is host
behaviour, nothing to implement.

## Implementation

### `src/logcat.rs` (new)

```rust
pub fn open(serial: &str) -> Result<(), Error> {
    let log = ProcessLog::new("adb", &["-s", serial, "logcat", "-v", "threadtime"])
        .toggle("crash", "Crash buffer", &["-b", "crash"])
        .toggle("errors", "Errors only", &["*:E"]);
    host::open_log_tab(&format!("logcat-{serial}"), &format!("Logcat · {serial}"), &log)
}
```

- Key `logcat-<serial>` keeps one tab per device and stays under the 128-char
  limit (adb serials are short, but trim/reject over-long serials anyway).
- Title stays under 256 characters.
- Unit tests in the module with `MockHost::log_tabs()`: the opened tab has the
  expected key, title, program, args and toggle order; a device without the
  `process:adb` grant returns an error.

### `src/lib.rs`

- `mod logcat;`
- New message arm in the panel message `match`:

  ```rust
  "open-logcat" => {
      let serial = Settings::read(&project).device;
      apksim::resolve(&project, &serial).and_then(|serial| logcat::open(&serial))
  }
  ```

  `apksim::resolve` is the same call ADB commands use: it maps the apksim entry
  to the live adb serial and fails with "Select an online Android device first"
  otherwise. Errors already become `panel.status` and the panel is republished
  by the existing tail of `handle`, so no extra plumbing is needed.

### `src/panel.rs`

- `section_header("logcat", "05", "Logcat", "")`
- Body with one `.apksim-row`: label, value text, and
  `<button type="button" data-action="open-logcat"{device_disabled}>Open logcat</button>`.
- Reuse the existing row/button styles; no new CSS expected.

### `web/panel.js`

- The generic click handler already forwards any `data-action` through
  `setBusy(action, value, button)`, so `open-logcat` works once it is a known
  action. Add it to the busy/action handling only if the button should show the
  loading state; otherwise nothing changes.
- No new ids to sync in `updatePanel`.

### Docs

- `README.md`: one bullet under the features, and mention `process:adb` covers
  the log stream (no permission change).
- `GLOSSARY.md`: not needed — "device" and "logcat" are already the right words.

## Edge cases

- **No device online / apksim not running**: the button is disabled; if the
  message still arrives, the plugin answers with the existing
  "Select an online Android device first" status.
- **Device unplugged while streaming**: `adb logcat` exits; the host shows the
  exited process in the tab and keeps the buffered lines.
- **apksim target**: works unchanged — `apksim::resolve` returns the container's
  adb serial.
- **Tab reopened after device change**: key is per serial, so a different
  device gets its own tab.
- **Remote projects**: `open_log_tab` from plugin code does not run in remote
  projects yet; the call fails and the error lands in `panel.status`.

## Permissions and compatibility

- `process:adb` is already required — no `plugin.toml` change, no new prompt.
- `host::open_log_tab` needs plugin API 1.3; `plugin.toml` already declares
  `engines.openidea = "^1.13"` and the SDK in use exposes it.

## Tests

- `src/logcat.rs`: tab key, title, program, args, toggle ids/order.
- `src/lib.rs`: `open-logcat` with a mocked online device opens one log tab;
  with no device it sets the panel status and opens none.
- `src/panel.rs`/`src/lib.rs`: rendered panel contains the Logcat section and
  the button is disabled when no device is online.

## Out of scope (later)

- Filtering by app package/pid (would need a resolved pid at open time; a
  toggle cannot run `pidof`).
- Jumping from a crash line to the matching source file.
- Capturing logcat into the layout snapshot or bug-report bundle.
- A live panel-side log viewer (the editor tab replaces it).

## Steps

1. `src/logcat.rs` + tests.
2. Wire `mod logcat;` and the `open-logcat` arm in `src/lib.rs`.
3. Panel section 05 in `src/panel.rs` (+ `device_disabled`).
4. README bullet.
5. `cargo fmt --all && cargo test --locked`.
6. `openidea-plugin build`, pack and `check`; manual check with a device and
   with apksim (open tab, toggle Crash buffer).
