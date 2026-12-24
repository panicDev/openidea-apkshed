use openidea_plugin::execution::{PluginRunConfiguration, RunConfigurations};
use openidea_plugin::host::{self, Project};
use openidea_plugin::views::{Body, View, ViewEvent, Viewport, Views};
use openidea_plugin::{Error, Invocation, NotificationLevel, PickItem, Plugin, register_plugin};
use std::collections::BTreeMap;

mod adb;
mod apksim;
mod control;
mod emulator;
mod gradle;
mod history;
mod layout;
mod panel;
mod setup;

const VIEW: &str = "android";
const SETTINGS: &str = ".gradle/openidea-android-tools.conf";
const RUN_INDEX: &str = ".openidea/index-android-tools.json";

fn view_request(payload: &str) -> Option<(&str, &str)> {
    let (id, text) = payload.split_once('\n')?;
    (!id.is_empty() && id.len() <= 60 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
        .then_some((id, text))
}

fn configuration_id(module: &str) -> String {
    if module.len() > 28 {
        let mut hash = 0xcbf29ce484222325_u64;
        for byte in module.bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
        return format!("module-h{hash:016x}");
    }
    use std::fmt::Write;
    let mut id = String::from("module-");
    for byte in module.bytes() {
        write!(id, "{byte:02x}").expect("write to String");
    }
    id
}

#[derive(Default)]
struct AndroidTools {
    projects: BTreeMap<String, Panel>,
}

#[derive(Default)]
struct Panel {
    devices: Vec<Device>,
    device_error: Option<String>,
    emulators: emulator::Manager,
    apksim: apksim::Status,
    status: Option<String>,
}

#[derive(PartialEq, Eq)]
struct Device {
    serial: String,
    state: String,
    name: String,
}

impl Device {
    fn online(&self) -> bool {
        self.state == "device"
    }

    fn label(&self) -> String {
        format!("{} ({})", self.name, self.serial)
    }
}

fn parse_devices(stdout: &str) -> Vec<Device> {
    stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let serial = fields.next()?;
            if matches!(serial, "List" | "*") {
                return None;
            }
            let state = match fields.next()? {
                "no" if fields.next() == Some("permissions") => "no permissions",
                state => state,
            };
            let name = fields
                .find_map(|field| field.strip_prefix("model:"))
                .unwrap_or(serial)
                .replace('_', " ");
            Some(Device {
                serial: serial.into(),
                state: state.into(),
                name,
            })
        })
        .collect()
}

fn devices(project: &Project) -> Result<Vec<Device>, Error> {
    let result = project.run_process("adb", &["devices".into(), "-l".into()], None)?;
    if result.status != Some(0) {
        return Err(format!("ADB query failed\n{}", result.stderr.trim()).into());
    }
    Ok(parse_devices(&result.stdout))
}

impl Panel {
    fn refresh_devices(&mut self, project: &Project) {
        match devices(project) {
            Ok(devices) => {
                self.devices = devices;
                self.device_error = None;
                self.apksim = apksim::status(project, &self.devices);
            }
            Err(error) => {
                self.devices.clear();
                self.apksim = Default::default();
                self.device_error = Some(error.to_string());
            }
        }
    }

    fn start_apksim(&mut self, project: &Project) -> Result<(), Error> {
        let settings = Settings::read(project);
        if settings.device != apksim::DEVICE
            || self.apksim.running.is_some()
            || self.apksim.engine.is_none()
        {
            return Ok(());
        }
        if settings.apk.is_empty() && settings.module.is_empty() {
            return Err(
                "Select an app module first, then click Apply to build and start apksim.".into(),
            );
        }
        let jvm = if settings.apk.is_empty() {
            gradle::jvm(project)?
        } else {
            String::new()
        };
        let legacy = if settings.apk.is_empty() {
            include_str!("legacy-apks.gradle")
        } else {
            ""
        };
        let output = apksim::start(
            project,
            &jvm,
            legacy,
            &settings.module,
            &settings.variant,
            &settings.apk,
        )?;
        self.refresh_devices(project);
        if self.apksim.running.is_none() {
            let detail = if output.is_empty() {
                "Make sure adb can see it, then click Apply again.".to_owned()
            } else {
                output
            };
            return Err(format!("apksim did not start\n{detail}").into());
        }
        self.status = Some("Started apksim".into());
        Ok(())
    }

    fn open_apksim_browser(&mut self, project: &Project) -> Result<(), Error> {
        let settings = Settings::read(project);
        if settings.apk.is_empty() {
            return Err("Choose an APK first to open apksim in the browser.".into());
        }
        let root = project.root()?;
        let folder = std::path::Path::new(&settings.apk)
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or(root);
        let token = serve_token(project)?;
        let _ = project.run_process(
            "docker",
            &["rm".into(), "-f".into(), "openidea-apksim-serve".into()],
            None,
        );
        let output = project.run_process(
            "docker",
            &[
                "run".into(),
                "-d".into(),
                "--rm".into(),
                "--init".into(),
                "--name".into(),
                "openidea-apksim-serve".into(),
                "-p".into(),
                "127.0.0.1:8080:8080".into(),
                "-v".into(),
                format!("{folder}:/apps:ro"),
                "-v".into(),
                "/tmp/openidea-apksim-serve.token:/token:ro".into(),
                "--entrypoint".into(),
                "apksim".into(),
                "ghcr.io/aglose/apksim:latest".into(),
                "serve".into(),
                "--bind".into(),
                "0.0.0.0".into(),
                "--token".into(),
                "/token".into(),
                "--apps".into(),
                "/apps".into(),
            ],
            None,
        )?;
        if output.status != Some(0) {
            let detail = if output.stderr.trim().is_empty() {
                output.stdout.trim()
            } else {
                output.stderr.trim()
            };
            return Err(format!("Could not open apksim in the browser\n{detail}").into());
        }
        host::open_url(&format!("http://127.0.0.1:8080/?token={token}"))?;
        self.status = Some("Opened apksim in the browser".into());
        Ok(())
    }

    fn copy_apksim_url(&mut self, project: &Project) -> Result<(), Error> {
        let token = serve_token(project)?;
        host::copy_to_clipboard(&format!("http://127.0.0.1:8080/?token={token}"))?;
        self.status = Some("Copied the apksim URL".into());
        Ok(())
    }

    fn stop_apksim_serve(&mut self, project: &Project) -> Result<(), Error> {
        let output = project.run_process(
            "docker",
            &["rm".into(), "-f".into(), "openidea-apksim-serve".into()],
            None,
        )?;
        if output.status != Some(0) && !output.stderr.contains("No such container") {
            let detail = if output.stderr.trim().is_empty() {
                output.stdout.trim()
            } else {
                output.stderr.trim()
            };
            return Err(format!("Could not stop apksim serve\n{detail}").into());
        }
        self.status = Some("Stopped apksim serve".into());
        Ok(())
    }

    fn run_apksim_control(&mut self, project: &Project, command: &str) -> Result<(), Error> {
        let command = command.trim();
        if command.is_empty() {
            return Err("Nothing to send to apksim".into());
        }
        let reply = control::send(project, command)?;
        self.status = Some(if reply.is_empty() {
            command.to_owned()
        } else {
            reply
        });
        Ok(())
    }

    fn clear_apksim_data(&mut self, project: &Project) -> Result<(), Error> {
        let serial = self.apksim.running.clone().ok_or("Start apksim first")?;
        let name = control::exec_sh(
            project,
            "basename \"$(find /opt/apksim/work/tmp -maxdepth 4 -type d -name '*-dataDir' | head -1)\"",
            &[],
        )?;
        let package = name
            .trim()
            .strip_suffix("-dataDir")
            .filter(|package| {
                !package.is_empty()
                    && package
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
            })
            .ok_or("Could not find the running app's data")?
            .to_owned();
        let output = project.run_process(
            "adb",
            &[
                "-s".into(),
                serial,
                "shell".into(),
                "pm".into(),
                "clear".into(),
                package.clone(),
            ],
            None,
        )?;
        if output.status != Some(0) || !output.stdout.contains("Success") {
            let detail = if output.stdout.trim().is_empty() {
                output.stderr.trim()
            } else {
                output.stdout.trim()
            };
            return Err(format!("Could not clear {package} data\n{detail}").into());
        }
        self.status = Some(format!("Cleared {package} data"));
        Ok(())
    }

    fn apksim_snapshot(
        &mut self,
        project: &Project,
        action: &str,
        name: &str,
    ) -> Result<(), Error> {
        let name = name.trim();
        if name.is_empty()
            || name.len() > 64
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
        {
            return Err("Use a snapshot name of letters, digits, space, - _ or .".into());
        }
        let find = "dir=$(find /opt/apksim/work/tmp -maxdepth 4 -type d -name '*-dataDir' | head -1); [ -n \"$dir\" ] || exit 1; ";
        let script = if action == "save" {
            format!(
                "{find}mkdir -p /work/.apkshed-snapshots && tar -czf \"/work/.apkshed-snapshots/$1.tgz\" -C \"$dir\" ."
            )
        } else {
            format!("{find}tar -xzf \"/work/.apkshed-snapshots/$1.tgz\" -C \"$dir\"")
        };
        control::exec_sh(project, &script, &[name])?;
        if action == "restore" {
            let _ = control::send(project, "restart");
        }
        self.status = Some(format!(
            "{} snapshot {name}",
            if action == "save" {
                "Saved"
            } else {
                "Restored"
            }
        ));
        Ok(())
    }

    fn apksim_location(&mut self, project: &Project, value: &str) -> Result<(), Error> {
        let cleaned = value.replace(',', " ");
        let mut parts = cleaned.split_whitespace();
        let lat: f64 = parts
            .next()
            .ok_or("Enter a latitude and longitude")?
            .parse()
            .map_err(|_| "Enter a latitude and longitude")?;
        let lon: f64 = parts
            .next()
            .ok_or("Enter a latitude and longitude")?
            .parse()
            .map_err(|_| "Enter a latitude and longitude")?;
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return Err("Latitude must be -90..90 and longitude -180..180".into());
        }
        let reply = control::send(project, &format!("location {lat} {lon}"))?;
        self.status = Some(if reply.is_empty() {
            format!("Location {lat}, {lon}")
        } else {
            reply
        });
        Ok(())
    }

    fn apksim_route(&mut self, project: &Project, path: &str) -> Result<(), Error> {
        let path = path.trim();
        if path.is_empty() {
            return Err("Enter the path to a GPX file".into());
        }
        let folder = apk_folder(project)?;
        let dest = format!("{folder}/.apkshed-route.gpx");
        let output = project.run_process(
            "sh",
            &[
                "-c".into(),
                "cp \"$1\" \"$2\"".into(),
                "sh".into(),
                path.to_owned(),
                dest,
            ],
            None,
        )?;
        if output.status != Some(0) {
            return Err("Could not read the GPX file".into());
        }
        let reply = control::send(project, "location gpx /work/.apkshed-route.gpx")?;
        self.status = Some(if reply.is_empty() {
            "Location route started".to_owned()
        } else {
            reply
        });
        Ok(())
    }

    fn apksim_screenshot(&mut self, project: &Project) -> Result<(), Error> {
        let folder = apk_folder(project)?;
        control::send(project, "shot /work/.apkshed-screenshot.png")?;
        let path = format!("{folder}/.apkshed-screenshot.png");
        host::open_editor(&path, None)?;
        self.status = Some("Saved the screenshot".into());
        Ok(())
    }
}

fn apk_folder(project: &Project) -> Result<String, Error> {
    let settings = Settings::read(project);
    if settings.apk.is_empty() {
        return Err("Choose an APK first".into());
    }
    let root = project.root()?;
    Ok(std::path::Path::new(&settings.apk)
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or(root))
}

fn serve_token(project: &Project) -> Result<String, Error> {
    let output = project.run_process(
        "sh",
        &[
            "-c".into(),
            r#"f=/tmp/openidea-apksim-serve.token
if [ ! -s "$f" ]; then
  (head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n' > "$f") || exit 1
  chmod 600 "$f"
fi
cat "$f""#
                .into(),
        ],
        None,
    )?;
    if output.status != Some(0) {
        return Err("Could not create the apksim browser token".into());
    }
    Ok(output.stdout.trim().to_owned())
}

struct Settings {
    module: String,
    variant: String,
    device: String,
    apk: String,
    variants: BTreeMap<String, String>,
}

impl Settings {
    fn read(project: &Project) -> Self {
        let source = project.read_file(SETTINGS).unwrap_or_default();
        let mut lines = source.lines();
        let module = lines.next().unwrap_or_default().to_owned();
        let variant = lines
            .next()
            .filter(|line| line.is_empty() || gradle::valid_variant(line))
            .unwrap_or("debug")
            .to_owned();
        let device = lines.next().unwrap_or_default().to_owned();
        let mut apk = String::new();
        let mut variants = BTreeMap::new();
        for line in lines {
            if let Some(path) = line.strip_prefix("apk\t") {
                if !path.is_empty() && !path.contains(['\r', '\n', '\0']) {
                    apk = path.to_owned();
                }
            } else if let Some((module, variant)) = line.split_once('\t')
                && module.starts_with(':')
                && gradle::valid_variant(variant)
            {
                variants.insert(module.to_owned(), variant.to_owned());
            }
        }
        if !module.is_empty() && gradle::valid_variant(&variant) {
            variants
                .entry(module.clone())
                .or_insert_with(|| variant.clone());
        }
        Self {
            module,
            variant,
            device,
            apk,
            variants,
        }
    }

    fn write(&self, project: &Project) -> Result<(), Error> {
        use std::fmt::Write;
        let mut text = format!("{}\n{}\n{}\n", self.module, self.variant, self.device);
        if !self.apk.is_empty() {
            writeln!(text, "apk\t{}", self.apk).expect("write to String");
        }
        for (module, variant) in &self.variants {
            writeln!(text, "{module}\t{variant}").expect("write to String");
        }
        project.write_file(SETTINGS, &text)
    }

    fn module<'a>(&'a self, modules: &'a gradle::Modules) -> &'a str {
        if modules.contains_key(&self.module) {
            &self.module
        } else if modules.len() == 1 {
            modules.first_key_value().expect("one module").0
        } else {
            ""
        }
    }

    fn variant<'a>(&'a self, module: &str, variants: Option<&'a [String]>) -> &'a str {
        let saved = self.variants.get(module).map(String::as_str).or_else(|| {
            (self.module.is_empty() && gradle::valid_variant(&self.variant))
                .then_some(self.variant.as_str())
        });
        let Some(variants) = variants else {
            return saved.unwrap_or("debug");
        };
        if let Some(saved) = saved.filter(|saved| variants.iter().any(|variant| variant == saved)) {
            return saved;
        }
        variants
            .iter()
            .find(|variant| variant.as_str() == "debug")
            .or_else(|| variants.iter().find(|variant| variant.ends_with("Debug")))
            .or_else(|| variants.first())
            .map(String::as_str)
            .unwrap_or_default()
    }

    fn select(&mut self, module: String, variant: String) {
        if !module.is_empty() && !variant.is_empty() {
            self.variants.insert(module.clone(), variant.clone());
        }
        self.module = module;
        self.variant = variant;
    }
}

impl Plugin for AndroidTools {
    fn run_command(
        &mut self,
        command: &str,
        ctx: &Invocation,
        _: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if command != "select-device" {
            return Ok(None);
        }
        let project = ctx.project().ok_or("Open a Gradle project first")?;
        let root = project.root()?;
        let panel = self.projects.entry(root.clone()).or_default();
        panel.refresh_devices(&project);
        panel.publish(&root, &project);
        if let Some(error) = &panel.device_error {
            return Err(error.clone().into());
        }
        let settings = Settings::read(&project);
        let mut items: Vec<_> = panel
            .devices
            .iter()
            .filter(|device| device.online())
            .map(|device| {
                let item = PickItem::new(&device.serial, &device.label());
                if device.serial == settings.device {
                    item.description("Current device")
                } else {
                    item
                }
            })
            .collect();
        if let Some(engine) = &panel.apksim.engine {
            let label = match engine {
                apksim::Engine::Docker => "apksim (Docker) · Android 17 simulator",
                apksim::Engine::Local => "apksim · Android 17 simulator",
            };
            let item = PickItem::new(apksim::DEVICE, label);
            items.push(if settings.device == apksim::DEVICE {
                item.description("Current device")
            } else {
                item
            });
        }
        if items.is_empty() {
            let message = if panel
                .devices
                .iter()
                .any(|device| device.state == "unauthorized")
            {
                "Allow USB debugging on the device"
            } else {
                "No connected devices"
            };
            host::notify(NotificationLevel::Info, "Android device", message);
            return Ok(None);
        }
        items.sort_by(|a, b| a.label.cmp(&b.label));
        if let Some(serial) = host::pick("Select Android Device", &items)? {
            let mut settings = Settings::read(&project);
            settings.device = serial;
            panel.save(&project, &settings)?;
            panel.publish(&root, &project);
        }
        Ok(None)
    }
}

impl RunConfigurations for AndroidTools {
    fn configurations(&mut self, root: &str) -> Vec<PluginRunConfiguration> {
        let Some(project) = host::project_of(root) else {
            return Vec::new();
        };
        let Ok(jvm) = gradle::jvm(&project) else {
            return Vec::new();
        };
        let settings = Settings::read(&project);
        gradle::modules(&project)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(module, variants)| {
                let variant = settings.variant(&module, variants.as_deref());
                if variant.is_empty() {
                    return None;
                }
                Some(PluginRunConfiguration {
                    id: configuration_id(&module),
                    name: format!("Android {module}"),
                    program: "sh".into(),
                    args: vec![
                        "-c".into(),
                        if settings.device == apksim::DEVICE {
                            apksim::LAUNCH.into()
                        } else {
                            gradle::LAUNCH.into()
                        },
                        "openidea-android".into(),
                        jvm.clone(),
                        include_str!("legacy-apks.gradle").into(),
                        module,
                        variant.into(),
                        settings.apk.clone(),
                    ],
                    ..Default::default()
                })
            })
            .collect()
    }
}

impl Views for AndroidTools {
    fn render(&mut self, view: &str, _: Option<Viewport>, _: &Invocation) -> Result<View, Error> {
        if view == layout::VIEW {
            return Ok(View::new(Body::Html(layout::document())));
        }
        Ok(View::message("Open an Android Gradle project"))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        let ViewEvent::Message(message) = event else {
            return Ok(());
        };
        if view == layout::VIEW {
            if let Some(request) = message.strip_prefix("read-snapshot\n") {
                return layout::send_snapshot(ctx, request);
            }
            return Ok(());
        }
        if view != VIEW {
            return Ok(());
        }
        let project = ctx.project();
        let root = project.as_ref().map(Project::root).transpose()?;
        let scope = root
            .as_deref()
            .map(configuration_id)
            .unwrap_or_else(|| "no-project".into());
        if message == "open-cli-download" {
            let error = host::open_url(setup::DOWNLOAD)
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default();
            return host::post_view_message(VIEW, &format!("{scope}\nsetup-link\n{error}"));
        }
        if let Some(platform) = message.strip_prefix("copy-install-command\n") {
            let error = setup::install_command(platform)
                .and_then(|command| host::copy_to_clipboard(&command))
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default();
            return host::post_view_message(VIEW, &format!("{scope}\nsetup-copy\n{error}"));
        }
        if let Some((
            action @ ("open"
            | "configure-android-environment"
            | "check-android-environment"
            | "enter-android-tools"),
            request,
        )) = message.split_once('\n')
        {
            let Some((id, _)) = view_request(request) else {
                return Ok(());
            };
            let configuration = action == "configure-android-environment";
            let gradle_project = project.as_ref().filter(|p| gradle::is_project(p));
            if configuration || (action != "enter-android-tools" && gradle_project.is_some()) {
                let environment = setup::probe(project.as_ref());
                if configuration || !environment.as_ref().is_ok_and(|env| env.ready) {
                    let mut html = setup::contents(environment, configuration);
                    if !configuration
                        && let (Some(project), Some(root)) = (gradle_project, root.as_ref())
                    {
                        let contents = self
                            .projects
                            .entry(root.clone())
                            .or_default()
                            .contents(project);
                        html.push_str(r#"<div class="android-tools">"#);
                        html.push_str(&contents);
                        html.push_str("</div>");
                    }
                    return host::post_view_message(VIEW, &format!("{scope}\nsetup\n{id}\n{html}"));
                }
            }
            let (Some(project), Some(root)) = (gradle_project, root.as_ref()) else {
                return host::post_view_message(
                    VIEW,
                    &format!("{scope}\nunsupported-project\n{id}\n"),
                );
            };
            let panel = self.projects.entry(root.clone()).or_default();
            panel.refresh_devices(project);
            if let Err(error) = panel.refresh_modules(project) {
                panel.status = Some(error.to_string());
            }
            return panel.post_contents(root, project, &format!("tools-ready\n{id}"));
        }
        let project = project.ok_or("Open an Android Gradle project")?;
        let root = root.ok_or("Open an Android Gradle project")?;
        if let Some(request) = message.strip_prefix("emulator\n") {
            let Some((id, command)) = view_request(request) else {
                return Ok(());
            };
            let panel = self.projects.entry(root.clone()).or_default();
            let payload = emulator::handle(panel, &project, &root, command)
                .unwrap_or_else(emulator::error_json);
            return host::post_view_message(VIEW, &format!("{scope}\nemulator\n{id}\n{payload}"));
        }
        if let Some(request) = message.strip_prefix("copy-adb-result\n") {
            let Some((id, output)) = view_request(request) else {
                return Ok(());
            };
            let error = adb::copy_result(output)
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default();
            return host::post_view_message(
                VIEW,
                &format!("{}\nadb-copy\n{id}\n{error}", configuration_id(&root)),
            );
        }
        let panel = self.projects.entry(root.clone()).or_default();
        let result = match message.as_str() {
            "refresh-config" => {
                panel.refresh_devices(&project);
                match panel.refresh_modules(&project) {
                    Ok(()) => panel.start_apksim(&project),
                    Err(error) => Err(error),
                }
            }
            "stop-apksim" => match apksim::stop(&project) {
                Ok(()) => {
                    panel.refresh_devices(&project);
                    panel.status = Some("Stopped apksim".into());
                    Ok(())
                }
                Err(error) => Err(error),
            },
            "open-apksim-browser" => panel.open_apksim_browser(&project),
            "copy-apksim-url" => panel.copy_apksim_url(&project),
            "stop-apksim-serve" => panel.stop_apksim_serve(&project),
            "apksim-clear-data" => panel.clear_apksim_data(&project),
            "apksim-screenshot" => panel.apksim_screenshot(&project),
            "pick-apk" => panel.pick_apk(&project, &root),
            _ => match message.split_once('\n') {
                Some(("apksim-control", command)) => panel.run_apksim_control(&project, command),
                Some(("apksim-location", coords)) => panel.apksim_location(&project, coords),
                Some(("apksim-route", path)) => panel.apksim_route(&project, path),
                Some(("apksim-snapshot-save", name)) => {
                    panel.apksim_snapshot(&project, "save", name)
                }
                Some(("apksim-snapshot-restore", name)) => {
                    panel.apksim_snapshot(&project, "restore", name)
                }
                Some(("inspect-layout", request)) => {
                    let Some((id, _)) = view_request(request) else {
                        return Ok(());
                    };
                    return panel.capture_layout(&root, &project, id);
                }
                Some((action @ ("open-layout" | "export-layout" | "delete-layout"), id)) => {
                    panel.status = None;
                    history::layout_action(&project, action, id)
                }
                Some(("delete-command", command)) => {
                    panel.status = None;
                    history::delete_command(&project, command)
                }
                Some(("run-adb", request)) => {
                    let Some((id, command)) = view_request(request) else {
                        return Ok(());
                    };
                    let serial = Settings::read(&project).device;
                    let result = apksim::resolve(&project, &serial)
                        .and_then(|serial| adb::execute(&project, &serial, command));
                    let payload = adb::message(result);
                    let header = format!("{}\nadb\n{id}\n", configuration_id(&root));
                    if let Err(error) = host::post_view_message(VIEW, &format!("{header}{payload}"))
                    {
                        let failure = adb::message(Err(error));
                        host::post_view_message(VIEW, &format!("{header}{failure}"))?;
                    }
                    panel.status = None;
                    Ok(())
                }
                Some((field, value)) => panel.change(&project, field, value),
                None => return Ok(()),
            },
        };
        if let Err(error) = result {
            panel.status = Some(error.to_string());
        }
        panel.publish(&root, &project);
        Ok(())
    }
}

impl Panel {
    fn capture_layout(&mut self, root: &str, project: &Project, id: &str) -> Result<(), Error> {
        self.status = None;
        let serial = Settings::read(project).device;
        let apksim_device =
            apksim::is_apksim(&serial) || self.apksim.running.as_deref() == Some(serial.as_str());
        let snapshot = if apksim_device {
            apksim::resolve(project, &serial)
                .and_then(|serial| layout::capture_apksim(project, &serial))
        } else {
            layout::capture(project, &serial)
        };
        let record = match snapshot.and_then(|snapshot| {
            let mut payload = String::new();
            snapshot.write_json(&mut payload);
            history::save_layout(project, &snapshot.activity, &payload)
        }) {
            Ok(record) => Some(record),
            Err(error) => {
                self.status = Some(error.to_string());
                None
            }
        };
        // Release the panel's pending capture before opening an editor can move focus.
        let posted = self.post_contents(root, project, &format!("capture\n{id}"));
        if let Some(record) = record
            && let Err(error) = history::open_layout(&record)
        {
            self.status = Some(error.to_string());
            self.publish(root, project);
        }
        posted
    }

    fn publish(&self, root: &str, project: &Project) {
        let _ = self.post_contents(root, project, "panel");
    }

    fn contents(&self, project: &Project) -> String {
        let settings = Settings::read(project);
        let modules = gradle::modules(project).unwrap_or_default();
        let layouts = history::layouts(project);
        let commands = history::commands(project);
        panel::contents(self, &settings, &modules, layouts, commands)
    }

    fn post_contents(&self, root: &str, project: &Project, update: &str) -> Result<(), Error> {
        let html = self.contents(project);
        host::post_view_message(
            VIEW,
            &format!("{}\n{update}\n{html}", configuration_id(root)),
        )
    }

    fn save(&self, project: &Project, settings: &Settings) -> Result<(), Error> {
        settings.write(project)?;
        if let Some(modules) = gradle::modules(project) {
            update_run_index(project, &modules, settings.module(&modules))?;
        }
        Ok(())
    }

    fn pick_apk(&mut self, project: &Project, root: &str) -> Result<(), Error> {
        let mut settings = Settings::read(project);
        let initial = match settings.apk.rsplit_once(['/', '\\']) {
            Some((directory, _)) if !directory.is_empty() => directory.to_owned(),
            _ => root.to_owned(),
        };
        let Some(directory) = host::pick_directory("Select the APK folder", Some(&initial))? else {
            return Ok(());
        };
        let output = project.run_process(
            "sh",
            &[
                "-c".into(),
                APK_SCAN.into(),
                "openidea-apksim-apk".into(),
                directory.clone(),
            ],
            None,
        )?;
        let files = apk_picks(&directory, &output.stdout);
        let Some((first, _)) = files.first() else {
            return Err("No APK files were found in the selected folder".into());
        };
        let apk = if files.len() == 1 {
            first.clone()
        } else {
            let items: Vec<_> = files
                .iter()
                .map(|(path, label)| PickItem::new(path, label))
                .collect();
            match host::pick("Select APK", &items)? {
                Some(path) => path,
                None => return Ok(()),
            }
        };
        settings.apk = apk;
        self.save(project, &settings)
    }

    fn change(&mut self, project: &Project, field: &str, value: &str) -> Result<(), Error> {
        if value.contains(['\r', '\n', '\0']) {
            return Err("Invalid Android configuration".into());
        }
        let mut settings = Settings::read(project);
        let modules = gradle::modules(project).unwrap_or_default();
        match field {
            "device"
                if value.is_empty()
                    || self
                        .devices
                        .iter()
                        .any(|device| device.online() && device.serial == value)
                    || (apksim::is_apksim(value) && self.apksim.engine.is_some()) =>
            {
                settings.device = value.into();
            }
            "device" => return Err("The selected device is unavailable".into()),
            "module" => {
                let variants = modules
                    .get(value)
                    .ok_or("Select an app module recognized by Gradle")?;
                let variant = settings.variant(value, variants.as_deref()).to_owned();
                settings.select(value.into(), variant);
            }
            "variant" => {
                let module = settings.module(&modules);
                let variants = modules.get(module).and_then(|variants| variants.as_deref());
                if !variants.is_some_and(|variants| variants.iter().any(|variant| variant == value))
                {
                    return Err("Select a build variant supported by the current app module".into());
                }
                settings.select(module.into(), value.into());
            }
            _ => return Ok(()),
        }
        self.save(project, &settings)?;
        self.status = None;
        Ok(())
    }

    fn refresh_modules(&mut self, project: &Project) -> Result<(), Error> {
        let modules = gradle::refresh(project)?;
        let mut settings = Settings::read(project);
        let module = settings.module(&modules);
        let variant = if module.is_empty() {
            ""
        } else {
            settings.variant(module, modules[module].as_deref())
        };
        if module != settings.module || variant != settings.variant {
            settings.select(module.into(), variant.into());
            settings.write(project)?;
        }
        update_run_index(project, &modules, &settings.module)?;
        self.status = modules
            .is_empty()
            .then(|| "Gradle found no Android app modules".into());
        Ok(())
    }
}

const APK_SCAN: &str = r#"find "$1" -type f -name '*.apk' | sort"#;

fn apk_picks(directory: &str, output: &str) -> Vec<(String, String)> {
    let prefix = format!("{}/", directory.trim_end_matches('/'));
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|path| {
            let label = path.strip_prefix(&prefix).unwrap_or(path).to_owned();
            (path.to_owned(), label)
        })
        .collect()
}

fn update_run_index(
    project: &Project,
    modules: &gradle::Modules,
    selected: &str,
) -> Result<(), Error> {
    let ids: Vec<_> = modules
        .keys()
        .map(|module| format!("\"{}\"", configuration_id(module)))
        .collect();
    let selected = if selected.is_empty() {
        String::new()
    } else {
        configuration_id(selected)
    };
    // The 0.1.51 run widget re-queries configuration providers on watched index-*.json changes.
    project.write_file(
        RUN_INDEX,
        &format!(
            "{{\"selected\":\"{selected}\",\"configurations\":[{}]}}\n",
            ids.join(",")
        ),
    )
}

register_plugin!(AndroidTools, views, run_configurations);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_configuration_is_available_when_android_cli_is_ready_or_missing() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};
        use std::{cell::Cell, rc::Rc};

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:sh",
            "process:adb",
            "clipboard",
        ]);
        let installed = Rc::new(Cell::new(true));
        let host_installed = Rc::clone(&installed);
        mock.on_process("sh", move |args, _| {
            if args
                .last()
                .is_some_and(|name| name == "openidea-android-environment")
            {
                Ok(ProcessOutput {
                    status: Some(0),
                    stdout: if host_installed.get() {
                        "ready\nDarwin\narm64\n"
                    } else {
                        "missing\nDarwin\narm64\n"
                    }
                    .into(),
                    stderr: String::new(),
                })
            } else {
                Err("Gradle unavailable in fixture".into())
            }
        });
        mock.on_process("adb", |_, _| {
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "List of devices attached\n".into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let send = |plugin: &mut AndroidTools, message: &str| {
            plugin
                .handle(VIEW, ViewEvent::Message(message.into()), &ctx)
                .unwrap();
        };
        let last = || mock.view_messages().pop().unwrap().1;
        let mut plugin = AndroidTools::default();
        send(&mut plugin, "open\nunsupported\n");
        assert!(last().contains("\nunsupported-project\nunsupported\n"));
        mock.set_project_root(None);
        send(&mut plugin, "configure-android-environment\nstandalone\n");
        assert!(last().starts_with("no-project\nsetup\nstandalone\n"));
        send(&mut plugin, "enter-android-tools\nstandalone-back\n");
        assert!(last().starts_with("no-project\nunsupported-project\nstandalone-back\n"));
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        send(&mut plugin, "open\nfirst\n");
        assert!(last().contains("\ntools-ready\nfirst\n"));
        send(
            &mut plugin,
            "configure-android-environment\nconfiguration\n",
        );
        let page = last();
        assert!(page.contains("\nsetup\nconfiguration\n"));
        assert!(page.contains("Configure Android Environment"));
        assert!(page.contains("Android environment ready"));
        assert!(page.contains("install.sh | bash\" selected>macOS · Apple silicon"));
        assert!(page.contains("data-action=\"close-environment\">Close"));
        assert!(!page.contains("<p class=\"environment-details\">"));
        assert!(page.contains("data-action=\"configure-android-environment\">Check again"));
        send(&mut plugin, "enter-android-tools\nback\n");
        assert!(last().contains("\ntools-ready\nback\n"));
        installed.set(false);
        send(
            &mut plugin,
            "configure-android-environment\nconfiguration-missing\n",
        );
        assert!(last().contains("\nsetup\nconfiguration-missing\n"));
        assert!(last().contains("Android environment not detected"));
        send(&mut plugin, "open\nmissing\n");
        let first_missing = last();
        assert!(first_missing.contains("\nsetup\nmissing\n"));
        assert!(first_missing.contains("Android environment not detected"));
        assert!(first_missing.contains("install.sh | bash\" selected>macOS · Apple silicon"));
        let (_, tools) = first_missing
            .split_once("<div class=\"android-tools\">")
            .unwrap();
        assert!(tools.contains("Device Configuration"));
        assert!(tools.contains("Emulator Management"));
        assert!(tools.contains("Layout Inspector"));
        assert!(tools.contains("ADB Commands"));
        send(&mut plugin, "open-cli-download");
        assert_eq!(mock.opened_urls(), [setup::DOWNLOAD]);
        send(&mut plugin, "copy-install-command\nwindows_x86_64");
        assert_eq!(
            mock.clipboard().unwrap(),
            setup::install_command("windows_x86_64").unwrap()
        );
        send(&mut plugin, "enter-android-tools\nskip\n");
        assert!(last().contains("\ntools-ready\nskip\n"));
        installed.set(true);
        send(&mut plugin, "check-android-environment\nrecheck\n");
        assert!(last().contains("\ntools-ready\nrecheck\n"));
    }

    #[test]
    fn launch_scripts_fit_openidea_run_configuration_argument_limits() {
        assert!(gradle::LAUNCH.len() <= 4096);
        assert!(include_str!("legacy-apks.gradle").len() <= 4096);
    }

    #[test]
    fn run_ids_are_distinct_for_modules_with_similar_paths() {
        assert_ne!(configuration_id(":demo:app"), configuration_id(":demo-app"));
        assert_eq!(configuration_id(":app"), "module-3a617070");
        assert!(configuration_id(":features:very-long-application-module-name").len() <= 64);
    }

    #[test]
    fn variant_choices_stay_with_their_application_module() {
        let mut settings = Settings {
            module: ":one".into(),
            variant: "release".into(),
            device: String::new(),
            apk: String::new(),
            variants: BTreeMap::from([(":one".into(), "release".into())]),
        };
        let one = ["debug".into(), "release".into()];
        let two = ["demoRelease".into(), "paidDebug".into()];
        assert_eq!(settings.variant(":one", Some(&one)), "release");
        assert_eq!(settings.variant(":two", Some(&two)), "paidDebug");
        settings.select(":two".into(), "demoRelease".into());
        assert_eq!(settings.variant(":two", Some(&two)), "demoRelease");
        assert_eq!(settings.variant(":one", Some(&one)), "release");
        assert_eq!(settings.variant(":two", Some(&[])), "");
    }

    #[test]
    fn apksim_target_exposes_layout_capture_and_stop() {
        let panel = Panel {
            devices: vec![Device {
                serial: "emulator-5554".into(),
                state: "device".into(),
                name: "apksim_phone".into(),
            }],
            apksim: apksim::Status {
                engine: Some(apksim::Engine::Docker),
                running: Some("emulator-5554".into()),
            },
            ..Default::default()
        };
        let settings = Settings {
            module: ":app".into(),
            variant: "debug".into(),
            device: apksim::DEVICE.into(),
            apk: "/tmp/apks/app-debug.apk".into(),
            variants: BTreeMap::from([(":app".into(), "debug".into())]),
        };
        let modules = BTreeMap::from([(":app".to_string(), Some(vec!["debug".to_string()]))]);
        let html = panel::contents(&panel, &settings, &modules, Ok(Vec::new()), Ok(Vec::new()));
        assert!(html.contains("apksim (Docker) · Android 17 simulator"));
        assert!(!html.contains("apksim not detected"));
        assert!(html.contains("data-action=\"stop-apksim\""));
        assert!(html.contains("data-action=\"pick-apk\""));
        assert!(html.contains("data-action=\"open-apksim-browser\""));
        assert!(html.contains("data-action=\"copy-apksim-url\""));
        assert!(html.contains("data-action=\"stop-apksim-serve\""));
        assert!(html.contains("data-action=\"apksim-control\""));
        assert!(html.contains("/tmp/apks/app-debug.apk"));
        assert!(!html.contains("Layout capture is not available"));
        assert!(html.contains("data-action=\"inspect-layout\""));
        assert!(!html.contains("data-action=\"inspect-layout\" disabled"));
        assert!(html.contains("Running on emulator-5554"));
        assert!(!html.contains("<option value=\"emulator-5554\""));
    }

    #[test]
    fn apksim_target_is_hidden_when_the_binary_is_missing() {
        let panel = Panel::default();
        let settings = Settings {
            module: ":app".into(),
            variant: "debug".into(),
            device: String::new(),
            apk: String::new(),
            variants: BTreeMap::new(),
        };
        let modules = BTreeMap::from([(":app".to_string(), Some(vec!["debug".to_string()]))]);
        let html = panel::contents(&panel, &settings, &modules, Ok(Vec::new()), Ok(Vec::new()));
        assert!(!html.contains("apksim · Android 17 simulator"));
        assert!(!html.contains("data-action=\"stop-apksim\""));
        assert!(html.contains("apksim not detected. Check <code>command -v apksim</code> and <code>docker info</code>."));
    }

    #[test]
    fn applying_apksim_without_an_apk_builds_the_selected_variant() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:adb",
            "process:sh",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        mock.add_file(
            ".openidea/settings.toml",
            "[languages.java.gradle]\njvm = \"/opt/jdk\"\n",
        );
        mock.add_file(
            ".gradle/openidea-android-tools.conf",
            ":app\ndevDebug\napksim\n",
        );
        mock.add_file(".gradle/openidea-android-tools.modules", ":app\tdevDebug\n");
        let launched = Rc::new(Cell::new(false));
        let launch_args = Rc::new(RefCell::new(Vec::<String>::new()));
        let sh_launched = Rc::clone(&launched);
        let sh_launch_args = Rc::clone(&launch_args);
        mock.on_process("sh", move |args, _| {
            let script = args.get(1).cloned().unwrap_or_default();
            if script.contains("openidea-apksim.log") {
                *sh_launch_args.borrow_mut() = args.to_vec();
                sh_launched.set(true);
                return Ok(ProcessOutput {
                    status: Some(0),
                    stdout: "Started apksim on emulator-5554.\n".into(),
                    stderr: String::new(),
                });
            }
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "local\t/usr/bin/apksim\n".into(),
                stderr: String::new(),
            })
        });
        let adb_launched = Rc::clone(&launched);
        mock.on_process("adb", move |args, _| {
            let stdout = if args.last().is_some_and(|arg| arg == "name") {
                "apksim_phone\nOK\n"
            } else if adb_launched.get() {
                "List of devices attached\nemulator-5554\tdevice product:sdk model:apksim_phone\n"
            } else {
                "List of devices attached\n"
            };
            Ok(ProcessOutput {
                status: Some(0),
                stdout: stdout.into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("refresh-config".into()), &ctx)
            .unwrap();
        let args = launch_args.borrow();
        assert_eq!(args.get(3).map(String::as_str), Some("/opt/jdk"));
        assert!(
            args.get(4)
                .is_some_and(|script| script.contains("openideaAndroidApkPath"))
        );
        assert_eq!(args.get(5).map(String::as_str), Some(":app"));
        assert_eq!(args.get(6).map(String::as_str), Some("devDebug"));
        assert_eq!(args.get(7).map(String::as_str), Some(""));
        assert!(
            mock.view_messages()
                .iter()
                .any(|(_, message)| message.contains("Started apksim"))
        );
    }

    #[test]
    fn applying_apksim_with_an_apk_starts_it() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};
        use std::cell::Cell;
        use std::rc::Rc;

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:adb",
            "process:sh",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        mock.add_file(
            ".gradle/openidea-android-tools.conf",
            ":app\ndebug\napksim\napk\t/tmp/app-debug.apk\n",
        );
        mock.add_file(".gradle/openidea-android-tools.modules", ":app\tdebug\n");
        let launched = Rc::new(Cell::new(false));
        let sh_launched = Rc::clone(&launched);
        mock.on_process("sh", move |args, _| {
            let script = args.get(1).cloned().unwrap_or_default();
            let stdout = if script.contains("openidea-apksim.log") {
                sh_launched.set(true);
                "Started apksim on emulator-5554.\n".to_owned()
            } else {
                "local\t/usr/bin/apksim\n".to_owned()
            };
            Ok(ProcessOutput {
                status: Some(0),
                stdout,
                stderr: String::new(),
            })
        });
        let adb_launched = Rc::clone(&launched);
        mock.on_process("adb", move |args, _| {
            let stdout = if args.last().is_some_and(|arg| arg == "name") {
                "apksim_phone\nOK\n"
            } else if adb_launched.get() {
                "List of devices attached\nemulator-5554\tdevice product:sdk model:apksim_phone\n"
            } else {
                "List of devices attached\n"
            };
            Ok(ProcessOutput {
                status: Some(0),
                stdout: stdout.into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("refresh-config".into()), &ctx)
            .unwrap();
        assert!(launched.get());
        assert!(
            mock.view_messages()
                .iter()
                .any(|(_, message)| message.contains("Started apksim"))
        );
    }

    #[test]
    fn opens_apksim_in_the_browser() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};
        use std::cell::RefCell;
        use std::rc::Rc;

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:adb",
            "process:sh",
            "process:docker",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        mock.add_file(
            ".gradle/openidea-android-tools.conf",
            ":app\ndebug\napksim\napk\t/project/build/app-debug.apk\n",
        );
        let docker = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&docker);
        mock.on_process("docker", move |args, _| {
            seen.borrow_mut().push(args.join(" "));
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "container-id\n".into(),
                stderr: String::new(),
            })
        });
        mock.on_process("sh", |_, _| {
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "abc123\n".into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("open-apksim-browser".into()), &ctx)
            .unwrap();
        let calls = docker.borrow();
        let run = calls
            .iter()
            .find(|call| call.starts_with("run "))
            .expect("docker run");
        assert!(run.contains("--name openidea-apksim-serve"), "{run}");
        assert!(run.contains("-p 127.0.0.1:8080:8080"), "{run}");
        assert!(run.contains("-v /project/build:/apps:ro"), "{run}");
        assert!(run.contains("--token /token"), "{run}");
        assert!(
            run.contains("serve --bind 0.0.0.0 --token /token --apps /apps"),
            "{run}"
        );
        assert_eq!(mock.opened_urls(), ["http://127.0.0.1:8080/?token=abc123"]);
    }

    #[test]
    fn copies_apksim_browser_url() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:sh",
            "clipboard",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        mock.on_process("sh", |_, _| {
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "abc123\n".into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("copy-apksim-url".into()), &ctx)
            .unwrap();
        assert_eq!(
            mock.clipboard().as_deref(),
            Some("http://127.0.0.1:8080/?token=abc123")
        );
    }

    #[test]
    fn stops_the_apksim_serve_container() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};
        use std::cell::RefCell;
        use std::rc::Rc;

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:docker",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        let docker = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&docker);
        mock.on_process("docker", move |args, _| {
            seen.borrow_mut().push(args.join(" "));
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "openidea-apksim-serve\n".into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("stop-apksim-serve".into()), &ctx)
            .unwrap();
        assert_eq!(docker.borrow().as_slice(), ["rm -f openidea-apksim-serve"]);
    }

    #[test]
    fn sends_apksim_control_commands() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};
        use std::cell::RefCell;
        use std::rc::Rc;

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:docker",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        let docker = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&docker);
        mock.on_process("docker", move |args, _| {
            seen.borrow_mut().push(args.join(" "));
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "ok\n".into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(
                VIEW,
                ViewEvent::Message("apksim-control\nrotate left".into()),
                &ctx,
            )
            .unwrap();
        let calls = docker.borrow();
        let call = &calls[0];
        assert!(call.contains("exec openidea-apksim python3 -c"), "{call}");
        assert!(call.ends_with(" 7400 rotate left"), "{call}");
    }

    #[test]
    fn applying_apksim_reports_the_launch_script_error() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:adb",
            "process:sh",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        mock.add_file(
            ".gradle/openidea-android-tools.conf",
            ":app\ndebug\napksim\napk\t/tmp/missing.apk\n",
        );
        mock.add_file(".gradle/openidea-android-tools.modules", ":app\tdebug\n");
        mock.on_process("sh", |args, _| {
            let script = args.get(1).cloned().unwrap_or_default();
            if script.contains("openidea-apksim.log") {
                Ok(ProcessOutput {
                    status: Some(1),
                    stdout: String::new(),
                    stderr: "No APK at the selected path.\n".into(),
                })
            } else {
                Ok(ProcessOutput {
                    status: Some(0),
                    stdout: "local\t/usr/bin/apksim\n".into(),
                    stderr: String::new(),
                })
            }
        });
        mock.on_process("adb", |_, _| {
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "List of devices attached\n".into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("refresh-config".into()), &ctx)
            .unwrap();
        assert!(
            mock.view_messages()
                .iter()
                .any(|(_, message)| message.contains("No APK at the selected path."))
        );
    }

    #[test]
    fn applying_apksim_when_adb_never_sees_it_shows_the_script_output() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:adb",
            "process:sh",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        mock.add_file(
            ".gradle/openidea-android-tools.conf",
            ":app\ndebug\napksim\napk\t/tmp/app-debug.apk\n",
        );
        mock.add_file(".gradle/openidea-android-tools.modules", ":app\tdebug\n");
        mock.on_process("sh", |args, _| {
            let script = args.get(1).cloned().unwrap_or_default();
            if script.contains("openidea-apksim.log") {
                Ok(ProcessOutput {
                    status: Some(0),
                    stdout: "Started apksim on emulator-5554.\n".into(),
                    stderr: String::new(),
                })
            } else {
                Ok(ProcessOutput {
                    status: Some(0),
                    stdout: "local\t/usr/bin/apksim\n".into(),
                    stderr: String::new(),
                })
            }
        });
        mock.on_process("adb", |_, _| {
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "List of devices attached\n".into(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("refresh-config".into()), &ctx)
            .unwrap();
        assert!(
            mock.view_messages()
                .iter()
                .any(|(_, message)| message.contains("Started apksim on emulator-5554."))
        );
    }

    #[test]
    fn picks_an_apk_from_a_folder_and_saves_it_in_the_settings() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:adb",
            "process:sh",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        mock.add_file(
            ".gradle/openidea-android-tools.conf",
            ":app\ndebug\napksim\n",
        );
        mock.on_process("sh", |args, _| {
            let directory = args.last().cloned().unwrap_or_default();
            Ok(ProcessOutput {
                status: Some(0),
                stdout: format!(
                    "{directory}/build/outputs/apk/debug/app-debug.apk\n{directory}/build/outputs/apk/release/app-release.apk\n"
                ),
                stderr: String::new(),
            })
        });
        mock.on_process("adb", |_, _| {
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "List of devices attached\n".into(),
                stderr: String::new(),
            })
        });
        mock.answer_next_prompt(Some(&["/tmp/apks"]));
        mock.answer_next_prompt(Some(&[
            "/tmp/apks/build/outputs/apk/release/app-release.apk",
        ]));
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("pick-apk".into()), &ctx)
            .unwrap();
        let settings = Settings::read(&ctx.project().unwrap());
        assert_eq!(
            settings.apk,
            "/tmp/apks/build/outputs/apk/release/app-release.apk"
        );
        assert_eq!(settings.device, "apksim");
    }

    #[test]
    fn picks_a_single_nested_apk_without_a_second_prompt() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:adb",
            "process:sh",
        ]);
        mock.set_project_root(Some("/project"));
        mock.add_file("settings.gradle", "");
        mock.add_file(
            ".gradle/openidea-android-tools.conf",
            ":app\ndebug\napksim\n",
        );
        mock.on_process("sh", |args, _| {
            let directory = args.last().cloned().unwrap_or_default();
            Ok(ProcessOutput {
                status: Some(0),
                stdout: format!("{directory}/build/outputs/apk/debug/app-debug.apk\n"),
                stderr: String::new(),
            })
        });
        mock.on_process("adb", |_, _| {
            Ok(ProcessOutput {
                status: Some(0),
                stdout: "List of devices attached\n".into(),
                stderr: String::new(),
            })
        });
        mock.answer_next_prompt(Some(&["/tmp/apks"]));
        let ctx = mock.invocation();
        let mut plugin = AndroidTools::default();
        plugin
            .handle(VIEW, ViewEvent::Message("pick-apk".into()), &ctx)
            .unwrap();
        let settings = Settings::read(&ctx.project().unwrap());
        assert_eq!(
            settings.apk,
            "/tmp/apks/build/outputs/apk/debug/app-debug.apk"
        );
    }

    #[test]
    fn apk_scan_finds_apks_in_subfolders() {
        use std::process::Command;

        let root = std::env::temp_dir().join(format!("openidea-apk-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let debug = root.join("build/outputs/apk/debug");
        let release = root.join("build/outputs/apk/release");
        std::fs::create_dir_all(&debug).unwrap();
        std::fs::create_dir_all(&release).unwrap();
        std::fs::write(debug.join("app-debug.apk"), b"apk").unwrap();
        std::fs::write(release.join("app-release.apk"), b"apk").unwrap();
        std::fs::write(debug.join("output-metadata.json"), b"{}").unwrap();
        let output = Command::new("sh")
            .args(["-c", APK_SCAN, "openidea-apksim-apk"])
            .arg(&root)
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let picked = apk_picks(&root.to_string_lossy(), &stdout);
        assert_eq!(
            picked
                .iter()
                .map(|(_, label)| label.as_str())
                .collect::<Vec<_>>(),
            [
                "build/outputs/apk/debug/app-debug.apk",
                "build/outputs/apk/release/app-release.apk",
            ]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_adb_status_and_model() {
        let devices = parse_devices(
            "List of devices attached\nemulator-5554 device product:sdk model:Pixel_8\nUSB123\tunauthorized usb:1\n",
        );
        assert_eq!(devices.len(), 2);
        assert!(devices[0].online());
        assert_eq!(devices[0].label(), "Pixel 8 (emulator-5554)");
        assert!(!devices[1].online());
    }
}
