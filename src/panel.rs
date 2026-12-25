use super::{Panel, Settings, apksim, gradle, history};
use openidea_plugin::Error;
use std::fmt::Write;

const TRASH: &str = r#"<svg viewBox="0 0 16 16" width="14" height="14" fill="none" aria-hidden="true"><path d="M2.8 4.6h10.4M6 4.6V2.8h4v1.8M4.2 4.6l.5 8.3h6.6l.5-8.3M6.8 6.8v3.9m2.4-3.9v3.9" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const FILE: &str = r#"<svg class="file-icon" viewBox="0 0 16 18" width="16" height="18" fill="none" aria-hidden="true"><rect x="2.5" y="1.5" width="11" height="15" rx="2.5" stroke="currentColor"/><path d="M5.5 7h5m-5 3h5" stroke="currentColor" stroke-linecap="round"/></svg>"#;
const DOWNLOAD: &str = r#"<svg class="download-icon" viewBox="0 0 16 16" width="13" height="13" fill="none" aria-hidden="true"><path d="M8 2.5v9m-3.3-3.3L8 11.5l3.3-3.3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const TERMINAL: &str = r#"<svg viewBox="0 0 16 16" width="12" height="12" fill="none" aria-hidden="true"><path d="M4.5 5 2 8l2.5 3M11.5 5 14 8l-2.5 3M9 3.5l-2 9" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

fn section_header(id: &str, title: &str, meta: &str, action: &str) -> String {
    format!(
        r#"<div class="section-header">
  <h2 id="{id}-title"><button type="button" class="section-toggle" aria-expanded="true" aria-controls="{id}-content">{title}</button></h2>{meta}
  {action}
</div>"#
    )
}

fn section_count(id: &str, count: usize) -> String {
    let hidden = if count == 0 { " hidden" } else { "" };
    let text = if count == 0 {
        String::new()
    } else {
        count.to_string()
    };
    format!(
        r#"<span class="section-meta"><span class="section-count" id="{id}"{hidden}>{text}</span></span>"#
    )
}

pub fn contents(
    panel: &Panel,
    saved: &Settings,
    modules: &gradle::Modules,
    layouts: Result<Vec<history::Layout>, Error>,
    commands: Result<Vec<String>, Error>,
) -> String {
    let apksim_selected = saved.device == apksim::DEVICE
        || panel.apksim.running.as_deref() == Some(saved.device.as_str());
    let mut device_options = option("", "Select device", saved.device.is_empty());
    let mut online = apksim_selected && panel.apksim.engine.is_some();
    for device in &panel.devices {
        if panel.apksim.running.as_deref() == Some(device.serial.as_str()) {
            continue;
        }
        if device.online() {
            let selected = device.serial == saved.device;
            online |= selected;
            device_options.push_str(&option(&device.serial, &device.label(), selected));
        } else if device.serial != saved.device {
            let state = if device.state == "unauthorized" {
                "Unauthorized"
            } else {
                &device.state
            };
            write!(
                device_options,
                "<option disabled>{} · {}</option>",
                escape(&device.label()),
                escape(state)
            )
            .expect("write to String");
        }
    }
    if panel.apksim.engine.is_some() {
        device_options.push_str(&option(
            apksim::DEVICE,
            if panel.apksim.docker() {
                "apksim (Docker) · Android 17 simulator"
            } else {
                "apksim · Android 17 simulator"
            },
            apksim_selected,
        ));
    }
    if !saved.device.is_empty() && !online {
        device_options.push_str(&option(&saved.device, "Selected device unavailable", true));
    }

    let module = saved.module(modules);
    let mut module_options = option("", "Select app module", module.is_empty());
    for path in modules.keys() {
        module_options.push_str(&option(path, path, path == module));
    }

    let variants = modules
        .get(module)
        .and_then(|variants| variants.as_deref())
        .unwrap_or_default();
    let selected_variant = saved.variant(module, Some(variants));
    let variant_options = if variants.is_empty() {
        option("", "No build variants available", true)
    } else {
        variants
            .iter()
            .map(|name| option(name, name, name == selected_variant))
            .collect()
    };
    let variant_disabled = if variants.is_empty() { " disabled" } else { "" };
    let device_disabled = if online { "" } else { " disabled" };
    let online_hidden = if online { "" } else { " hidden" };
    let device_state = if apksim_selected && panel.apksim.running.is_none() {
        "Not running"
    } else {
        "Connected"
    };
    let device_state_attr = if apksim_selected && panel.apksim.running.is_none() {
        r#" data-state="idle""#
    } else {
        ""
    };
    let header_state_hidden = if online || (apksim_selected && panel.apksim.running.is_none()) {
        ""
    } else {
        " hidden"
    };
    let header_state_live = if online { r#" data-state="live""# } else { "" };
    let settings_meta = format!(
        r#"<span class="section-meta"><span class="section-state" id="device-header-state"{header_state_live}{header_state_hidden}>{device_state}</span></span>"#
    );
    let layout_count = layouts.as_ref().map(|records| records.len()).unwrap_or(0);
    let command_count = commands.as_ref().map(|records| records.len()).unwrap_or(0);
    let settings_header = section_header(
        "settings",
        "Device Configuration",
        &settings_meta,
        r#"<button type="button" class="primary" data-action="refresh-config">Apply</button>"#,
    );
    let capture_button = format!(
        r#"<button type="button" class="primary" data-action="inspect-layout"{device_disabled}>Capture</button>"#
    );
    let mut apksim_controls = String::new();
    if panel.apksim.engine.is_none() {
        apksim_controls.push_str(
            r#"<p id="apksim-hint" class="apksim-notice" role="status"><span class="apksim-notice-dot" aria-hidden="true"></span><span>apksim not detected. Check <code>command -v apksim</code> and <code>docker info</code>.</span></p>"#,
        );
    }
    if apksim_selected {
        let value = if saved.apk.is_empty() {
            r#"<span class="apksim-row-value">Gradle builds the APK from the module and variant</span>"#
                .to_owned()
        } else {
            let path = escape(&saved.apk);
            format!(r#"<span class="apksim-row-value apksim-path" title="{path}">{path}</span>"#)
        };
        let browser = if panel.apksim.docker() {
            let disabled = if saved.apk.is_empty() {
                " disabled"
            } else {
                ""
            };
            format!(
                r#"<div class="apksim-row"><div class="apksim-row-text"><span class="apksim-row-label">apksim serve</span></div><div class="apksim-row-actions"><button type="button" data-action="copy-apksim-url">Copy URL</button><button type="button" data-action="open-apksim-browser"{disabled}>Open in browser</button><button type="button" data-action="stop-apksim-serve">Stop serve</button></div></div>"#
            )
        } else {
            String::new()
        };
        write!(
            apksim_controls,
            r#"<div class="apksim-row"><div class="apksim-row-text"><span class="apksim-row-label">APK</span>{value}</div><button type="button" data-action="pick-apk">Choose APK…</button></div>{browser}"#
        )
        .expect("write to String");
    }
    if let Some(serial) = &panel.apksim.running {
        write!(
            apksim_controls,
            r#"<div class="apksim-row" data-state="running"><div class="apksim-row-text"><span class="apksim-row-label">apksim</span><span class="apksim-row-value">Running on {}</span></div><button type="button" data-action="stop-apksim">Stop apksim</button></div>"#,
            escape(serial)
        )
        .expect("write to String");
    }
    let apksim_controls = if apksim_controls.is_empty() {
        r#"<div id="apksim-controls" hidden></div>"#.to_owned()
    } else {
        format!(r#"<div id="apksim-controls" class="apksim-controls">{apksim_controls}</div>"#)
    };
    let emulator_header = section_header(
        "emulator",
        "Emulator Management",
        r#"<span class="section-meta"><span class="section-count" id="emulator-count" hidden></span></span>"#,
        r#"<button type="button" id="emulator-new" disabled>New</button>"#,
    );
    let layout_header = section_header(
        "layout",
        "Layout Inspector",
        &section_count("layout-count", layout_count),
        &capture_button,
    );
    let adb_header = section_header(
        "adb",
        "ADB Commands",
        &section_count("adb-count", command_count),
        "",
    );
    let logcat_header = section_header("logcat", "Logcat", "", "");

    let mut html = String::new();
    write!(
        html,
        r#"<section aria-labelledby="settings-title">
{settings_header}
<div class="section-body"><div class="section-body-inner">
<div id="settings-content" class="section-content">
<form id="android-form">
<label for="device">Device</label>
<div class="select-wrap device-select">
  <select id="device" aria-describedby="device-state">{device_options}</select>
  <span id="device-state"{online_hidden}{device_state_attr}>{device_state}</span>
</div>
<div class="module-variant-row">
  <div>
    <label for="module">App module</label>
    <div class="select-wrap"><select id="module">{module_options}</select></div>
  </div>
  <div>
    <label for="variant">Build variant</label>
    <div class="select-wrap"><select id="variant"{variant_disabled}>{variant_options}</select></div>
  </div>
</div>
</form>
{apksim_controls}
</div>
</div></div></section>"#,
    )
    .expect("write to String");

    let status = panel.status.as_deref().or(panel.device_error.as_deref());
    write!(
        html,
        "<p id=\"panel-status\" role=\"status\"{}>{}</p>",
        if status.is_none() { " hidden" } else { "" },
        escape(status.unwrap_or_default())
    )
    .expect("write to String");

    write!(html, r#"<section aria-labelledby="emulator-title">
{emulator_header}
<div class="section-body"><div class="section-body-inner">
<div id="emulator-content" class="section-content">
<div id="emulator-list"></div>
<p id="emulator-status" role="status" hidden></p>
</div>
</div></div>
</section>
<section aria-labelledby="layout-title">
{layout_header}
<div class="section-body"><div class="section-body-inner">
<div id="layout-content" class="section-content">
<div id="layout-history" class="history-scroll" role="region" aria-label="Layout history" tabindex="0">{}</div>
</div>
</div></div>
</section>
<section aria-labelledby="adb-title">
{adb_header}
<div class="section-body"><div class="section-body-inner">
<div id="adb-content" class="section-content">
<div id="adb-entry">
  <div class="command-field">
    <label class="command-input"><span aria-hidden="true">adb</span><input id="adb-command" type="text" role="combobox" aria-expanded="false" aria-controls="adb-command-list" aria-haspopup="listbox" aria-autocomplete="list" aria-label="ADB command" placeholder="shell wm size" autocomplete="off" spellcheck="false" maxlength="4096"></label>
    <ul id="adb-command-list" class="command-list" role="listbox" aria-label="ADB command suggestions" hidden></ul>
  </div>
  <button type="button" class="primary" id="adb-submit" data-action="execute-adb"{device_disabled}>Run</button>
</div>
<div id="adb-history" class="history-scroll" role="region" aria-label="Command history" tabindex="0">{}</div>
</div>
</div></div>
</section>
<section aria-labelledby="logcat-title">
{logcat_header}
<div class="section-body"><div class="section-body-inner">
<div id="logcat-content" class="section-content">
<div class="apksim-row"><div class="apksim-row-text"><span class="apksim-row-label">Device log</span><span class="apksim-row-value">Streams the device log in an editor tab</span></div><button type="button" data-action="open-logcat"{device_disabled}>{TERMINAL}Open logcat</button></div>
</div>
</div></div>
</section>"#, layout_rows(layouts), command_rows(commands, device_disabled)).expect("write to String");

    let (footer_state, footer_meta, footer_live) = if saved.device.is_empty() {
        ("no device".to_owned(), String::new(), false)
    } else if apksim_selected {
        match &panel.apksim.running {
            Some(serial) => ("apksim running".to_owned(), serial.clone(), true),
            None if panel.apksim.engine.is_some() => {
                ("apksim idle".to_owned(), "not running".to_owned(), false)
            }
            None => ("no device".to_owned(), String::new(), false),
        }
    } else if let Some(device) = panel
        .devices
        .iter()
        .find(|device| device.online() && device.serial == saved.device)
    {
        (
            "adb connected".to_owned(),
            format!("{} · {}", device.name, device.serial),
            true,
        )
    } else {
        ("no device".to_owned(), String::new(), false)
    };
    write!(
        html,
        r#"<footer id="panel-footer" class="panel-footer"><span class="footer-state{}">{}</span><span class="footer-meta" title="{}">{}</span></footer>"#,
        if footer_live { " live" } else { "" },
        escape(&footer_state),
        escape(&footer_meta),
        escape(&footer_meta),
    )
    .expect("write to String");
    html
}

fn layout_rows(records: Result<Vec<history::Layout>, Error>) -> String {
    let records = match records {
        Ok(records) if !records.is_empty() => records,
        Ok(_) => {
            return "<p>No layout records yet. Capture a screen from a running app.</p>".into();
        }
        Err(error) => return format!("<p>{}</p>", escape(&error.to_string())),
    };
    let mut html = String::from(r#"<ul class="history">"#);
    for record in records {
        let id = record.id;
        let name = escape(&record.name);
        let filename = escape(&record.filename());
        write!(html, r#"<li>
  <span class="panel-tile">{FILE}</span>
  <div class="record-label"><span title="{filename}">{name}.oialayout</span><time data-time="{id}"></time></div>
  <div class="record-actions">
    <button type="button" data-action="open-layout" data-value="{id}">Open layout</button>
    <button type="button" data-action="export-layout" data-value="{id}">{DOWNLOAD}Export</button>
    <button type="button" class="icon-button delete" data-action="delete-layout" data-value="{id}" aria-label="Delete layout record {name}" title="Delete layout record">{TRASH}</button>
  </div>
</li>"#).expect("write to String");
    }
    html.push_str("</ul>");
    html
}

fn command_rows(records: Result<Vec<String>, Error>, device_disabled: &str) -> String {
    let records = match records {
        Ok(records) if !records.is_empty() => records,
        Ok(_) => return "<p>No command records yet. Run a command to keep it here.</p>".into(),
        Err(error) => return format!("<p>{}</p>", escape(&error.to_string())),
    };
    let mut html = String::from(r#"<ul class="history">"#);
    for command in records {
        let command = escape(&command);
        write!(html, r#"<li>
  <code class="record-label" title="adb {command}">{command}</code>
  <div class="record-actions">
    <button type="button" class="run-command" data-action="run-command" data-value="{command}"{device_disabled}>Run</button>
    <button type="button" class="icon-button delete" data-action="delete-command" data-value="{command}" aria-label="Delete adb command record {command}" title="Delete command record">{TRASH}</button>
  </div>
</li>"#).expect("write to String");
    }
    html.push_str("</ul>");
    html
}

fn option(value: &str, label: &str, selected: bool) -> String {
    format!(
        "<option value=\"{}\"{}>{}</option>",
        escape(value),
        if selected { " selected" } else { "" },
        escape(label),
    )
}

pub(super) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
