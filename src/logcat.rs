use openidea_plugin::Error;
use openidea_plugin::details::ProcessLog;
use openidea_plugin::host;

pub fn open(serial: &str) -> Result<(), Error> {
    let log = ProcessLog::new("adb", &["-s", serial, "logcat", "-v", "threadtime"])
        .toggle("crash", "Crash buffer", &["-b", "crash"])
        .toggle("errors", "Errors only", &["*:E"]);
    host::open_log_tab(
        &format!("logcat-{serial}"),
        &format!("Logcat · {serial}"),
        &log,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn opens_a_logcat_tab_for_the_device() {
        let mock = MockHost::install().with_capabilities(&["process:adb"]);
        open("device-1").unwrap();
        let tabs = mock.log_tabs();
        assert_eq!(tabs.len(), 1);
        let tab = &tabs[0];
        assert_eq!(tab.key, "logcat-device-1");
        assert_eq!(tab.title, "Logcat · device-1");
        assert_eq!(tab.log.program, "adb");
        assert_eq!(
            tab.log.args,
            ["-s", "device-1", "logcat", "-v", "threadtime"]
        );
        let toggles: Vec<(&str, &str, String)> = tab
            .log
            .toggles
            .iter()
            .map(|toggle| {
                (
                    toggle.id.as_str(),
                    toggle.label.as_str(),
                    toggle.args.join(" "),
                )
            })
            .collect();
        assert_eq!(
            toggles,
            [
                ("crash", "Crash buffer", "-b crash".to_owned()),
                ("errors", "Errors only", "*:E".to_owned()),
            ]
        );
    }

    #[test]
    fn refuses_without_the_adb_permission() {
        let mock = MockHost::install().with_capabilities(&[]);
        assert!(open("device-1").is_err());
        assert!(mock.log_tabs().is_empty());
    }
}
