# apkshed

Android Tools for OpenIDEA. The English-language plugin for building, deploying, and inspecting Android applications from the IDE, with physical devices, Android emulators, and apksim. This glossary fixes the vocabulary used across the UI, documentation, and source.

## Language

**Device**:
A connected Android target reachable through ADB. It is a physical device, an emulator, or an apksim instance.
_Avoid_: phone, handset, target

**apksim**:
An Android app runtime that runs one APK as a single process, without an emulator or a virtual machine.
_Avoid_: apksim emulator, apksim device

**apksim target**:
The deploy target represented by the `apksim` device entry. It uses the local `apksim` binary, or the apksim Docker image when only Docker is available.
_Avoid_: apksim device, simulator

**apksim instance**:
A running apksim process, either a local process or the `openidea-apksim` Docker container.

**APK**:
An Android application package. The APK picker stores one selected APK path for the apksim target.
_Avoid_: apk file, package file

**Deploy target**:
The combination of a device, an app module, and a variant that the plugin launches.
_Avoid_: run target, deployment

**App module**:
A Gradle module that produces an Android application APK.
_Avoid_: project module, app project

**Variant**:
A Gradle build variant produced by a module, combining a build type and optional product flavor.
_Avoid_: build type, build flavour

**Emulator**:
A local Android virtual device managed by the Android SDK.
_Avoid_: simulator, virtual machine

**Virtual device (AVD)**:
An emulator definition created with the Android SDK, holding its own name, image, and orientation.
_Avoid_: emulator profile, VM

**System image**:
The Android platform image that a virtual device boots from.
_Avoid_: ROM, OS image

**Layout snapshot**:
A captured screenshot plus the layout tree and view attributes of one screen, stored as a `.oialayout` file.
_Avoid_: layout capture, dump, screen record

**Layout tree**:
The hierarchy of views in a layout snapshot, as reported by the inspected app.
_Avoid_: view dump, layout dump

**View attributes**:
The properties of a single view in the layout tree.
_Avoid_: props, fields

**ADB command**:
An argument string executed through the Android Debug Bridge for the selected device, without the leading `adb` keyword.
_Avoid_: adb shell line, shell command

**Run configuration**:
The OpenIDEA configuration that the plugin refreshes so the selected app module and variant can be run.
_Avoid_: runner config
