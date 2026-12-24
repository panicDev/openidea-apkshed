# apkshed

Android Tools for OpenIDEA. Build, install, and run Android apps from OpenIDEA. Deploy to physical devices, Android emulators, and apksim. Manage virtual devices, inspect layouts, and run ADB commands.

## Requirements

- OpenIDEA 0.1.51 or later.
- An Android project with a Gradle wrapper and an app module.
- The JDK, Android SDK, Platform Tools (`adb`), and Android CLI (`android`) that the project needs.
- For apksim targets, one of these:
  - `apksim` on Apple Silicon macOS. Run `brew install aglose/apksim/apksim` or `curl -fsSL https://raw.githubusercontent.com/aglose/apksim/main/install.sh | bash`.
  - A running Docker daemon that can pull `ghcr.io/aglose/apksim:latest`. The Linux image runs headless.

## Installation and first run

1. Open **Settings → Plugins → Install Plugin from Package File…** and select the `.oiplugin` package. Confirm the permissions as prompted.
2. Open an Android project that contains a Gradle wrapper and an app module. Open **Settings → Configure Android Environment** in the right-hand tool window and check the detection results.
3. In **Android Tools → Device Configuration**, select a device, an app module, and a build variant, then click **Apply**. A physical device needs USB debugging enabled and authorized. A running emulator can also be selected. When apksim is installed, the Device list also shows apksim targets.
4. In the top toolbar, select **Android :app** (or the run configuration of the module) and click **Run**. The plugin builds, installs, and launches the app. The **Run** console shows the logs.

To switch devices from the toolbar, right-click the toolbar, open **Customize Main Toolbar…**, and add **Select Android Device**. Variants are saved per module. Builds use the project's Gradle wrapper and the configured Gradle JVM.

## Install from the marketplace

1. Open **Settings → Plugins**, open the gear menu, and choose **Plugin Repository…**.
2. Set the **Marketplace index URL** to
   `https://github.com/panicDev/openidea-apkshed/releases/latest/download/index.json`.
3. Open the **Marketplace** tab, choose **apkshed**, and install it.

The signed package and `index.json` are attached to each [release](https://github.com/panicDev/openidea-apkshed/releases). Clear the marketplace index URL to return to the default repository.

## Run an app with apksim

apksim runs an APK as a single process, without an emulator or a virtual machine. The plugin uses it as a deploy target next to physical devices and Android emulators.

1. Install `apksim` or make Docker available. Click **Apply** in **Device Configuration**.
2. Open the **Device** list and choose **apksim · Android 17 simulator**. With Docker only, the label is **apksim (Docker) · Android 17 simulator**.
3. Optional: click **Choose APK…** and select a folder. The plugin searches the folder and its subfolders for `*.apk`. When several APKs match, a second picker shows their paths relative to the folder. Skip this step to let Gradle build the selected module and variant.
4. Select the app module and build variant, then click **Apply**.
5. Run the **Android :app** configuration.

The first run starts apksim with the APK and waits for its adb device. With the local binary, the plugin runs `apksim --window front --adb emulator <apk>`. With Docker, the plugin runs a container named `openidea-apksim` from `ghcr.io/aglose/apksim:latest`, publishes its adb port on loopback, and connects adb to that port. Later runs install the new build with `adb install -r` and restart the app with its data kept.

Click **Stop apksim** to close the instance. Docker mode runs `docker stop openidea-apksim` and disconnects the adb device.

With the Docker engine, **Open in browser** in the apksim serve row starts `apksim serve` on `127.0.0.1:8080` (container `openidea-apksim-serve`) with the folder of the selected APK mounted as `/apps` and a token from `/tmp/openidea-apksim-serve.token` (`--token /token`), then opens `http://127.0.0.1:8080/?token=…` in the browser. **Copy URL** copies the same URL to the clipboard so it can be opened manually. **Stop serve** removes the `openidea-apksim-serve` container.

## apksim Controls

With the Docker engine, section **05 apksim Controls** drives the running apksim instance through its control channel (`--control 7400`):

- **Input**: Back, Home, Recents, a D-pad, Tab, Delete, Enter.
- **Display**: rotate left or right, and a night-mode toggle.
- **Size**: phone, foldable, tablet and TV presets.
- **Sensors**: shake, light 100 lux and proximity far.
- **App**: screenshot (saved as `.apkshed-screenshot.png` next to the APK and opened in the editor) and clear app data.
- **Snapshot**: save or restore the app's data under a name, stored in `.apkshed-snapshots/` next to the APK.
- **Location**: set a latitude and longitude, or run a GPX route (the file is copied next to the APK as `.apkshed-route.gpx`).

Stop apksim and click **Apply** after updating the plugin so the instance restarts with the control channel enabled.

Notes:

- **ADB Commands** targets the apksim device. The plugin resolves the target to the live adb serial for you.
- **Layout Inspector → Capture** works with apksim. Capture reads `adb shell apksim ui tree` and takes a screenshot. It does not need a debug build or JDWP.
- Set `APKSIM_IMAGE` to pin the Docker image, for example `APKSIM_IMAGE=ghcr.io/aglose/apksim:0.105.0`.
- apksim runs Android 17 (API 37) only, has no Google Play Services, and runs one process per app. Native libraries must match the host ABI: `arm64-v8a` on Apple Silicon, and `x86_64` or `arm64-v8a` in the Linux image. Use a real device for release verification.

## 0.1.0 features

### Emulator management

View, start, stop, or create Android virtual devices. When creating one you can choose the device type, Android API, system image, and orientation, or download a compatible image first. A running emulator can be selected directly as the deploy target. When deleting a stopped emulator you can also delete the system image if no other emulator uses it.

This section lists Android SDK emulators only. apksim targets are not emulators and are not listed here.

### Layout inspector

Run a debuggable app on an online device or emulator running Android 6.0 (API 23) or later, then click **Layout Inspector → Capture**. For apksim targets, the app does not have to be debuggable. View the screenshot, layout tree, and view attributes in one view. Click the screenshot to locate a node. Filter the layout tree by class name, or switch to the compact view.

Snapshots are saved in the project's `.gradle/openidea-android-layouts` directory. You can reopen, delete, or export them as `.oialayout` from the history. Snapshots contain the device screenshot and view data, so check for sensitive information before sharing. If capture fails on a device or emulator, first check the plugin's optional local socket permission and disconnect any debugger attached to the target app.

### ADB commands

Run commands on the current device. Enter a subcommand such as `shell wm size` in **ADB Command**, then press Enter or click **Execute**. The result can be copied. Each project keeps the 50 most recent distinct commands, which you can rerun or delete.

## Permissions

| Permission | Purpose |
| --- | --- |
| `project.read` | Identify Gradle projects; read the JVM configuration, cache, and saved layout snapshots. |
| `project.write` | Save devices, modules, variants, APK path, and history; write or export snapshots; refresh IDE run configurations. |
| `process:adb` | List devices and run user-entered ADB commands; capture apksim layouts; capture screenshots and open a temporary local debug forward during JDWP layout inspection. |
| `process:sh` | Run the project's Gradle wrapper, the Android CLI, and the apksim launcher script; manage emulators and clean up plugin history files. |
| `process:docker` (optional) | Read the adb port of the apksim container and stop the container. Needed for Docker targets only. |
| `clipboard` | Write the ADB result or the Android CLI install command when the user clicks copy. |
| `ipc:/tmp/openidea-android-layout-*` (optional) | Needed only for JDWP layout inspection on devices and emulators. apksim capture does not use it. |

The plugin runs the project's own Gradle scripts; only open and run trusted projects.

## Troubleshooting

- **Device not found or unauthorized**: run `adb devices -l`, confirm the USB debugging authorization on the physical device (or that the emulator has finished booting), then click **Apply**.
- **ADB or Android CLI not found**: check the `PATH` of the IDE process and the Android SDK path, then click **Configure Android Environment** to detect again.
- **Module or variant not found**: make sure you opened the project root containing `gradlew`, check the JDK, and run `./gradlew projects` first.
- **Build succeeded but nothing installed**: check the **Run** console and the device connection. The legacy Gradle path requires the current build to produce a deployable APK.
- **apksim target missing**: confirm `command -v apksim`, or run `docker info` for the Docker engine. Then click **Apply**.
- **No APK at the selected path**: the APK moved or was deleted. Click **Choose APK…** and select it again.
- **apksim exits right after it starts**: check that the APK still exists and that it ships native libraries for the host ABI. On Docker, run the image manually to read the apksim log.
- **Layout capture fails on apksim**: open the app screen first, then click **Capture**. The app must have a visible window.

## Building from source

Requires the Rust toolchain pinned in `rust-toolchain.toml` (with `wasm32-wasip2`) and the [OpenIDEA plugin CLI](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.51). For a `dist/plugin.wasm` byte-identical to CI, keep the toolchain minimal like CI: the `rust-src` component changes the std source paths embedded in the wasm.

```sh
rustup component remove rust-src --toolchain nightly-2026-08-21

```sh
rustup target add wasm32-wasip2
cargo test --locked
openidea-plugin build
openidea-plugin check ubed.apkshed-0.1.0.oiplugin
```

## License

[Apache License 2.0](LICENSE)
