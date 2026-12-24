use super::v2::Node;
use openidea_plugin::Error;

#[derive(Debug)]
pub(super) struct Capture {
    pub activity: String,
    pub window: String,
    pub root: Node,
}

enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        self.object()?
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    fn object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(fields) => Some(fields),
            _ => None,
        }
    }

    fn array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Json::Text(text) => Some(text),
            _ => None,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Json::Number(number) => Some(*number),
            _ => None,
        }
    }

    fn bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }
}

struct Parser<'a> {
    source: &'a [u8],
    at: usize,
    values: usize,
}

fn invalid() -> Error {
    "apksim returned an invalid layout tree".into()
}

pub(super) fn decode(output: &str) -> Result<Capture, Error> {
    let source = output.trim();
    if let Some(message) = source.strip_prefix("error:") {
        return Err(format!("apksim could not inspect the layout: {}", message.trim()).into());
    }
    let tree = parse(source)?;
    let activity = tree
        .get("activity")
        .and_then(Json::text)
        .map(short_class)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Layout".into());
    let windows = tree
        .get("windows")
        .and_then(Json::array)
        .ok_or_else(invalid)?;
    let window = choose_window(windows).ok_or("The app has no inspectable window yet")?;
    let window_title = window
        .get("title")
        .and_then(Json::text)
        .unwrap_or(&activity)
        .to_owned();
    let root = window
        .get("children")
        .and_then(Json::array)
        .and_then(|children| children.first())
        .and_then(convert)
        .or_else(|| convert(window))
        .ok_or_else(invalid)?;
    Ok(Capture {
        activity,
        window: window_title,
        root,
    })
}

fn short_class(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_owned()
}

fn choose_window(windows: &[Json]) -> Option<&Json> {
    windows
        .iter()
        .rev()
        .find(|window| window.get("state").and_then(Json::text) == Some("resumed"))
        .or_else(|| {
            windows
                .iter()
                .rev()
                .find(|window| window.get("accessible").and_then(Json::bool) == Some(true))
        })
        .or_else(|| {
            windows.iter().rev().find(|window| {
                !matches!(
                    window.get("visibility").and_then(Json::text),
                    Some("invisible" | "gone")
                )
            })
        })
        .or_else(|| windows.last())
}

fn convert(value: &Json) -> Option<Node> {
    let fields = value.object()?;
    let kind = value.get("type").and_then(Json::text).unwrap_or("view");
    let class = match kind {
        "compose" => value
            .get("name")
            .and_then(Json::text)
            .or_else(|| value.get("class").and_then(Json::text)),
        _ => value
            .get("class")
            .and_then(Json::text)
            .or_else(|| value.get("name").and_then(Json::text)),
    }
    .unwrap_or(kind)
    .to_owned();
    let bounds = value.get("bounds").and_then(Json::array).and_then(|items| {
        if items.len() != 4 {
            return None;
        }
        Some([
            items[0].number()?,
            items[1].number()?,
            items[2].number()?,
            items[3].number()?,
        ])
    });
    let mut properties = Vec::new();
    collect(fields, &mut properties);
    properties.sort_by(|a, b| a.0.cmp(&b.0));
    let children = value
        .get("children")
        .and_then(Json::array)
        .map(|items| items.iter().filter_map(convert).collect())
        .unwrap_or_default();
    Some(Node {
        class,
        bounds,
        properties,
        children,
    })
}

fn collect(fields: &[(String, Json)], out: &mut Vec<(String, String)>) {
    for (key, value) in fields {
        match key.as_str() {
            "children" | "bounds" | "class" | "name" | "type" => {}
            "id" => out.push(("nodeId".into(), scalar(value).unwrap_or_default())),
            "resId" => out.push(("id".into(), scalar(value).unwrap_or_default())),
            _ => flatten(key, value, out, 2),
        }
    }
}

fn flatten(name: &str, value: &Json, out: &mut Vec<(String, String)>, depth: usize) {
    match value {
        Json::Null => {}
        Json::Bool(_) | Json::Number(_) | Json::Text(_) => {
            out.push((name.into(), scalar(value).unwrap_or_default()));
        }
        Json::Array(items) => {
            if !items.is_empty() {
                let parts: Vec<_> = items.iter().filter_map(scalar).collect();
                if parts.len() == items.len() {
                    out.push((name.into(), parts.join(", ")));
                }
            }
        }
        Json::Object(fields) => {
            if depth > 0 {
                for (key, child) in fields {
                    flatten(&format!("{name}.{key}"), child, out, depth - 1);
                }
            }
        }
    }
}

fn scalar(value: &Json) -> Option<String> {
    match value {
        Json::Text(text) => Some(text.clone()),
        Json::Number(number) => Some(number_text(*number)),
        Json::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn number_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        format!("{number}")
    }
}

fn parse(source: &str) -> Result<Json, Error> {
    let mut parser = Parser {
        source: source.as_bytes(),
        at: 0,
        values: 0,
    };
    parser.skip_space();
    let value = parser.value(0)?;
    parser.skip_space();
    if parser.at != parser.source.len() {
        return Err(invalid());
    }
    Ok(value)
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    fn expect(&mut self, byte: u8) -> Result<(), Error> {
        if self.peek() == Some(byte) {
            self.at += 1;
            Ok(())
        } else {
            Err(invalid())
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, Error> {
        self.values += 1;
        if depth > 128 || self.values > 500_000 {
            return Err("The apksim layout tree is too large to parse safely".into());
        }
        self.skip_space();
        match self.peek().ok_or_else(invalid)? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => Ok(Json::Text(self.string()?)),
            b't' => {
                self.literal(b"true")?;
                Ok(Json::Bool(true))
            }
            b'f' => {
                self.literal(b"false")?;
                Ok(Json::Bool(false))
            }
            b'n' => {
                self.literal(b"null")?;
                Ok(Json::Null)
            }
            _ => self.number(),
        }
    }

    fn literal(&mut self, word: &[u8]) -> Result<(), Error> {
        if self.source.get(self.at..self.at + word.len()) == Some(word) {
            self.at += word.len();
            Ok(())
        } else {
            Err(invalid())
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, Error> {
        self.expect(b'{')?;
        let mut fields = Vec::new();
        self.skip_space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Json::Object(fields));
        }
        loop {
            self.skip_space();
            if self.peek() != Some(b'"') {
                return Err(invalid());
            }
            let key = self.string()?;
            self.skip_space();
            self.expect(b':')?;
            let value = self.value(depth + 1)?;
            fields.push((key, value));
            self.skip_space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Object(fields));
                }
                _ => return Err(invalid()),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, Error> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_space();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.skip_space();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(invalid()),
            }
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        self.expect(b'"')?;
        let mut text = String::new();
        loop {
            let byte = self.peek().ok_or_else(invalid)?;
            self.at += 1;
            match byte {
                b'"' => return Ok(text),
                b'\\' => {
                    let escape = self.peek().ok_or_else(invalid)?;
                    self.at += 1;
                    match escape {
                        b'"' => text.push('"'),
                        b'\\' => text.push('\\'),
                        b'/' => text.push('/'),
                        b'b' => text.push('\u{8}'),
                        b'f' => text.push('\u{c}'),
                        b'n' => text.push('\n'),
                        b'r' => text.push('\r'),
                        b't' => text.push('\t'),
                        b'u' => {
                            let code = self.hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if self.source.get(self.at..self.at + 2) != Some(b"\\u") {
                                    return Err(invalid());
                                }
                                self.at += 2;
                                let low = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err(invalid());
                                }
                                let scalar = 0x10000
                                    + ((u32::from(code) - 0xD800) << 10)
                                    + (u32::from(low) - 0xDC00);
                                text.push(char::from_u32(scalar).ok_or_else(invalid)?);
                            } else {
                                text.push(char::from_u32(u32::from(code)).ok_or_else(invalid)?);
                            }
                        }
                        _ => return Err(invalid()),
                    }
                }
                byte if byte < 0x20 => return Err(invalid()),
                byte if byte < 0x80 => text.push(char::from(byte)),
                _ => {
                    let start = self.at - 1;
                    let remaining =
                        std::str::from_utf8(&self.source[start..]).map_err(|_| invalid())?;
                    let character = remaining.chars().next().ok_or_else(invalid)?;
                    text.push(character);
                    self.at = start + character.len_utf8();
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u16, Error> {
        let digits = self.source.get(self.at..self.at + 4).ok_or_else(invalid)?;
        let text = std::str::from_utf8(digits).map_err(|_| invalid())?;
        let value = u16::from_str_radix(text, 16).map_err(|_| invalid())?;
        self.at += 4;
        Ok(value)
    }

    fn number(&mut self) -> Result<Json, Error> {
        let start = self.at;
        while let Some(byte) = self.peek() {
            if byte.is_ascii_digit() || matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.at += 1;
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(&self.source[start..self.at]).map_err(|_| invalid())?;
        let value = text.parse::<f64>().map_err(|_| invalid())?;
        if !value.is_finite() {
            return Err(invalid());
        }
        Ok(Json::Number(value))
    }
}

#[cfg(test)]
pub(super) const SAMPLE: &str = r#"{"rev":13,"frame":8,"display":{"width":822,"height":1782,"density":2},"activity":"dev.apksim.composeapp.InspectActivity","nodes":5,"windows":[{"id":"w1","type":"window","class":"com.android.internal.policy.DecorView","bounds":[0,0,822,1782],"visibility":"invisible","title":"dev.apksim.composeapp/.MainActivity","state":"stopped"},{"id":"w2","type":"window","class":"com.android.internal.policy.DecorView","bounds":[0,0,822,1782],"title":"dev.apksim.composeapp/.InspectActivity","state":"resumed","children":[{"id":"v2","type":"view","class":"android.widget.FrameLayout","bounds":[0,0,822,1782],"children":[{"id":"c7","type":"compose","name":"Column","bounds":[0,48,822,300],"src":"InspectActivity.kt:65","modifiers":["BackgroundElement","PaddingElement"],"semantics":{"testTag":"count","text":"Count 2"},"children":[{"id":"v8","type":"view","class":"android.widget.TextView","resId":"dev.apksim.composeapp:id/inspect_title","bounds":[16,56,201,94],"text":"Inspect header"}]}]}]}]}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_resumed_window_and_its_view_and_compose_nodes() {
        let capture = decode(SAMPLE).unwrap();
        assert_eq!(capture.activity, "InspectActivity");
        assert_eq!(capture.window, "dev.apksim.composeapp/.InspectActivity");
        let root = capture.root;
        assert_eq!(root.class, "android.widget.FrameLayout");
        assert_eq!(root.bounds, Some([0.0, 0.0, 822.0, 1782.0]));
        let column = &root.children[0];
        assert_eq!(column.class, "Column");
        assert_eq!(column.bounds, Some([0.0, 48.0, 822.0, 300.0]));
        assert!(
            column
                .properties
                .contains(&("src".into(), "InspectActivity.kt:65".into()))
        );
        assert!(column.properties.contains(&(
            "modifiers".into(),
            "BackgroundElement, PaddingElement".into()
        )));
        assert!(
            column
                .properties
                .contains(&("semantics.testTag".into(), "count".into()))
        );
        assert!(
            column
                .properties
                .contains(&("semantics.text".into(), "Count 2".into()))
        );
        let title = &column.children[0];
        assert_eq!(title.class, "android.widget.TextView");
        assert!(
            title
                .properties
                .contains(&("id".into(), "dev.apksim.composeapp:id/inspect_title".into()))
        );
        assert!(
            title
                .properties
                .contains(&("text".into(), "Inspect header".into()))
        );
    }

    #[test]
    fn reports_the_control_error_instead_of_a_tree() {
        let error = decode("error: the app is not running")
            .unwrap_err()
            .to_string();
        assert!(error.contains("the app is not running"));
        assert!(decode("{\"windows\":[").is_err());
        assert!(decode("{}").is_err());
    }

    #[test]
    fn parses_escapes_and_unicode_in_strings() {
        let tree = r#"{"activity":"a.B","windows":[{"title":"a/B","state":"resumed","children":[{"class":"View","text":"line\n\u00e9\ud83d\ude00","bounds":[0,0,1,1]}]}]}"#;
        let capture = decode(tree).unwrap();
        assert_eq!(
            capture
                .root
                .properties
                .iter()
                .find(|(name, _)| name == "text")
                .unwrap()
                .1,
            "line\né😀"
        );
    }
}
