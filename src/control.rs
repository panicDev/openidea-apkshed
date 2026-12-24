use openidea_plugin::Error;
use openidea_plugin::host::Project;

const PY: &str = r#"import socket, sys
s = socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=15)
s.sendall((sys.argv[2] + "\n").encode())
s.shutdown(socket.SHUT_WR)
data = b""
while True:
    b = s.recv(65536)
    if not b:
        break
    data += b
sys.stdout.buffer.write(data)
"#;

fn failure(prefix: &str, status: Option<i32>, stdout: &str, stderr: &str) -> Error {
    let detail = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    if detail.is_empty() {
        format!("{prefix} ({status:?})").into()
    } else {
        format!("{prefix}\n{detail}").into()
    }
}

pub fn send(project: &Project, command: &str) -> Result<String, Error> {
    let output = project.run_process(
        "docker",
        &[
            "exec".into(),
            "openidea-apksim".into(),
            "python3".into(),
            "-c".into(),
            PY.into(),
            "7400".into(),
            command.into(),
        ],
        None,
    )?;
    if output.status != Some(0) {
        return Err(failure(
            "Could not send the apksim control command",
            output.status,
            &output.stdout,
            &output.stderr,
        ));
    }
    let reply = output.stdout.trim().to_owned();
    if reply.starts_with("error:") || reply.starts_with("unknown") {
        return Err(reply.into());
    }
    Ok(reply)
}

pub fn exec_sh(project: &Project, script: &str, args: &[&str]) -> Result<String, Error> {
    let mut command: Vec<String> = vec![
        "exec".into(),
        "openidea-apksim".into(),
        "sh".into(),
        "-c".into(),
        script.into(),
        "sh".into(),
    ];
    command.extend(args.iter().map(|arg| (*arg).to_owned()));
    let output = project.run_process("docker", &command, None)?;
    if output.status != Some(0) {
        return Err(failure(
            "apksim container command failed",
            output.status,
            &output.stdout,
            &output.stderr,
        ));
    }
    Ok(output.stdout)
}
