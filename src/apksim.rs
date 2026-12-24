use crate::Device;
use openidea_plugin::{
    Error,
    host::{self, Command, Project},
};

pub const DEVICE: &str = "apksim";
const AVD_NAME: &str = "apksim_phone";
const CONTAINER: &str = "openidea-apksim";

const DETECT: &str = r#"p=$(command -v apksim 2>/dev/null || :)
if [ -z "$p" ]; then
  for c in "${HOME:-}/.local/bin/apksim" /opt/homebrew/bin/apksim /usr/local/bin/apksim; do
    if [ -x "$c" ]; then p=$c; break; fi
  done
fi
if [ -n "$p" ] && [ -x "$p" ]; then printf 'local\t%s\n' "$p"; exit 0; fi
d=$(command -v docker 2>/dev/null || :)
if [ -n "$d" ] && [ -x "$d" ] && "$d" info >/dev/null 2>&1; then printf 'docker\t%s\n' "$d"; exit 0; fi
exit 1
"#;

pub const LAUNCH: &str = concat!(
    include_str!("gradle-env.sh"),
    "\n",
    include_str!("apksim-run.sh")
);

pub enum Engine {
    Local,
    Docker,
}

#[derive(Default)]
pub struct Status {
    pub engine: Option<Engine>,
    pub running: Option<String>,
}

impl Status {
    pub fn docker(&self) -> bool {
        matches!(self.engine, Some(Engine::Docker))
    }
}

pub fn is_apksim(serial: &str) -> bool {
    serial == DEVICE
}

fn engine(project: &Project) -> Option<Engine> {
    let output = project
        .run_process("sh", &["-c".into(), DETECT.into()], None)
        .ok()?;
    (output.status == Some(0))
        .then(|| parse_engine(&output.stdout))
        .flatten()
}

fn parse_engine(stdout: &str) -> Option<Engine> {
    let (kind, path) = stdout.trim().lines().next()?.split_once('\t')?;
    if path.trim().is_empty() {
        return None;
    }
    match kind {
        "local" => Some(Engine::Local),
        "docker" => Some(Engine::Docker),
        _ => None,
    }
}

fn docker_serial(project: &Project) -> Option<String> {
    let output = project
        .run_process(
            "docker",
            &["port".into(), CONTAINER.into(), "5600/tcp".into()],
            None,
        )
        .ok()?;
    if output.status != Some(0) {
        return None;
    }
    let port = output.stdout.lines().next()?.trim().rsplit(':').next()?;
    (!port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| format!("127.0.0.1:{port}"))
}

fn avd_name(project: &Project, serial: &str) -> Option<String> {
    let output = project
        .run_process(
            "adb",
            &[
                "-s".into(),
                serial.into(),
                "emu".into(),
                "avd".into(),
                "name".into(),
            ],
            None,
        )
        .ok()?;
    (output.status == Some(0)).then(|| avd_name_from(&output.stdout).map(str::to_owned))?
}

fn avd_name_from(stdout: &str) -> Option<&str> {
    stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && *line != "OK")
}

pub fn running(project: &Project, devices: &[Device]) -> Option<String> {
    if let Some(serial) = docker_serial(project) {
        return Some(serial);
    }
    devices
        .iter()
        .filter(|device| device.online() && device.serial.starts_with("emulator-"))
        .find(|device| avd_name(project, &device.serial).as_deref() == Some(AVD_NAME))
        .map(|device| device.serial.clone())
}

pub fn status(project: &Project, devices: &[Device]) -> Status {
    Status {
        engine: engine(project),
        running: running(project, devices),
    }
}

pub fn resolve(project: &Project, serial: &str) -> Result<String, Error> {
    if !is_apksim(serial) {
        return Ok(serial.to_owned());
    }
    if let Some(serial) = docker_serial(project) {
        let _ = project.run_process("adb", &["connect".into(), serial.clone()], None);
        return Ok(serial);
    }
    let devices = crate::devices(project)?;
    running(project, &devices).ok_or_else(|| "apksim is not running. Run the app first.".into())
}

pub fn stop(project: &Project) -> Result<(), Error> {
    if let Some(serial) = docker_serial(project) {
        let output = project.run_process("docker", &["stop".into(), CONTAINER.into()], None)?;
        if output.status != Some(0) {
            return Err(format!(
                "Could not stop the apksim container\n{}",
                output.stderr.trim()
            )
            .into());
        }
        let _ = project.run_process("adb", &["disconnect".into(), serial], None);
        return Ok(());
    }
    let devices = crate::devices(project)?;
    let serial = running(project, &devices).ok_or("apksim is not running")?;
    let output = project.run_process(
        "adb",
        &["-s".into(), serial, "emu".into(), "kill".into()],
        None,
    )?;
    if output.status != Some(0) {
        return Err(format!("Could not stop apksim\n{}", output.stderr.trim()).into());
    }
    Ok(())
}

pub fn start(
    project: &Project,
    jvm: &str,
    legacy: &str,
    module: &str,
    variant: &str,
    apk: &str,
) -> Result<String, Error> {
    let output = host::run_command(
        &Command::new("sh").args([
            "-c",
            LAUNCH,
            "openidea-android",
            jvm,
            legacy,
            module,
            variant,
            apk,
        ]),
        Some(project),
        None,
    )?;
    let detail = [output.stdout.trim(), output.stderr.trim()]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if output.status == Some(0) {
        return Ok(detail);
    }
    if detail.is_empty() {
        return Err("Could not start apksim".into());
    }
    Err(format!("Could not start apksim\n{detail}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_the_apksim_device_serial() {
        assert!(is_apksim(DEVICE));
        assert!(!is_apksim("emulator-5554"));
        assert!(!is_apksim(""));
    }

    #[test]
    fn reads_the_avd_name_after_the_console_ok() {
        assert_eq!(avd_name_from("apksim_phone\nOK\n"), Some("apksim_phone"));
        assert_eq!(avd_name_from("Pixel_8\nOK\n"), Some("Pixel_8"));
        assert_eq!(avd_name_from("OK\n"), None);
        assert_eq!(avd_name_from(""), None);
    }

    #[test]
    fn recognizes_the_local_binary_or_the_docker_engine() {
        assert!(matches!(
            parse_engine("local\t/opt/homebrew/bin/apksim\n"),
            Some(Engine::Local)
        ));
        assert!(matches!(
            parse_engine("docker\t/usr/bin/docker\n"),
            Some(Engine::Docker)
        ));
        assert!(parse_engine("").is_none());
        assert!(parse_engine("podman\t/usr/bin/podman\n").is_none());
    }

    #[test]
    fn stops_the_running_docker_container() {
        use openidea_plugin::{ProcessOutput, mock::MockHost};
        use std::{cell::RefCell, rc::Rc};

        let mock = MockHost::install().with_capabilities(&[
            "project.read",
            "project.write",
            "process:sh",
            "process:adb",
            "process:docker",
        ]);
        mock.set_project_root(Some("/project"));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&calls);
        mock.on_process("docker", move |args, _| {
            seen.borrow_mut().push(args.join(" "));
            let stdout = match args.first().map(String::as_str) {
                Some("port") => "127.0.0.1:49200\n",
                Some("stop") => "openidea-apksim\n",
                _ => "",
            };
            Ok(ProcessOutput {
                status: Some(0),
                stdout: stdout.into(),
                stderr: String::new(),
            })
        });
        let adb = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&adb);
        mock.on_process("adb", move |args, _| {
            seen.borrow_mut().push(args.join(" "));
            Ok(ProcessOutput {
                status: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            })
        });
        let ctx = mock.invocation();
        let project = ctx.project().expect("project");
        stop(&project).unwrap();
        assert_eq!(
            calls.borrow().as_slice(),
            ["port openidea-apksim 5600/tcp", "stop openidea-apksim"]
        );
        assert_eq!(adb.borrow().as_slice(), ["disconnect 127.0.0.1:49200"]);
    }

    #[test]
    fn launch_script_fits_the_run_configuration_argument_limit() {
        assert!(LAUNCH.len() <= 4096);
    }
}
