//! Operate an app built with the library from this computer, over adb. The app side
//! is `src/raw/widget_remote.rs`. Permission dialogs, file pickers and other apps are
//! outside its pages; for those there are the `device` operations.
use std::{
    env,
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

pub type Result<T> = std::result::Result<T, String>;
const SUFFIX: &str = ".lutinrs";

pub struct Device {
    adb: PathBuf,
    serial: Option<String>,
    package: Option<String>,
    /// The forwarded port and the package it leads to.
    port: Option<(u16, String)>,
}
impl Device {
    pub fn new(serial: Option<String>, package: Option<String>) -> Self {
        let name = format!("adb{}", env::consts::EXE_SUFFIX);
        let bundled = env::var_os("ANDROID_HOME").map(|h| PathBuf::from(h).join("platform-tools").join(&name));
        let adb = bundled.filter(|p| p.is_file()).unwrap_or(name.into());
        Self { adb, serial, package, port: None }
    }
    fn adb(&self, args: &[&str]) -> Result<Vec<u8>> {
        let mut command = Command::new(&self.adb);
        if let Some(serial) = &self.serial {
            command.args(["-s", serial]);
        }
        let out = command.args(args).stdin(Stdio::null()).output()
            .map_err(|e| format!("Could not run adb ({e}). Set ANDROID_HOME or add adb to PATH"))?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        Err(format!("adb: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
    fn shell(&self, command: &str) -> Result<String> {
        self.adb(&["shell", command]).map(|out| String::from_utf8_lossy(&out).into_owned())
    }
    pub fn devices(&self) -> Result<String> {
        self.adb(&["devices", "-l"]).map(|out| String::from_utf8_lossy(&out).into_owned())
    }
    /// Running apps that can be operated.
    pub fn apps(&self) -> Result<Vec<String>> {
        let sockets = self.shell("cat /proc/net/unix")?;
        let mut apps: Vec<String> = sockets.lines()
            .filter_map(|line| line.rsplit_once('@')?.1.trim().strip_suffix(SUFFIX).map(str::to_owned))
            .collect();
        apps.sort();
        apps.dedup();
        Ok(apps)
    }
    pub fn start(&mut self, package: Option<String>) -> Result<String> {
        let package = package.or(self.package.clone()).ok_or("Name the package to start")?;
        let quoted = plain(&package)?;
        let activity = self.shell(&format!("cmd package resolve-activity --brief -c android.intent.category.LAUNCHER {quoted}"))?;
        let activity = activity.lines().map(str::trim).rfind(|line| line.contains('/'))
            .ok_or(format!("{package} is not installed or has no screen to open"))?;
        self.shell(&format!("am start -W -n '{activity}'"))?;
        self.package = Some(package);
        self.ask(&["screen"])
    }
    fn package(&self) -> Result<String> {
        if let Some(package) = &self.package {
            return Ok(package.clone());
        }
        match &self.apps()?[..] {
            [one] => Ok(one.clone()),
            [] => Err("No app built with the library is running on the device. Start one and name its package".into()),
            many => Err(format!("Several apps are running, name one: {}", many.join(", "))),
        }
    }
    fn connect(&mut self) -> Result<TcpStream> {
        let package = self.package()?;
        let port = match &self.port {
            Some((port, to)) if *to == package => *port,
            _ => {
                self.release();
                let out = self.adb(&["forward", "tcp:0", &format!("localabstract:{package}{SUFFIX}")])?;
                let port = String::from_utf8_lossy(&out).trim().parse().map_err(|_| "adb did not report a port")?;
                self.port = Some((port, package));
                port
            }
        };
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(|e| format!("Could not reach adb: {e}"))
    }
    fn release(&mut self) {
        if let Some((port, _)) = self.port.take() {
            let _ = self.adb(&["forward", "--remove", &format!("tcp:{port}")]);
        }
    }
    /// Send one request and return the screen after it.
    pub fn ask(&mut self, parts: &[&str]) -> Result<String> {
        let mut last = String::new();
        for attempt in 0..2 {
            let mut stream = match self.connect() {
                Ok(stream) => stream,
                // The device may have reconnected, which drops its forwards.
                Err(e) if attempt == 0 && self.port.is_some() => {
                    last = e;
                    self.port = None;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(700)));
            let mut request = parts.join("\n").replace('\0', "").into_bytes();
            request.push(0);
            let mut answer = Vec::new();
            if stream.write_all(&request).is_ok() {
                let _ = stream.read_to_end(&mut answer);
            }
            let answer = String::from_utf8_lossy(&answer);
            if let Some(screen) = answer.strip_prefix("ok\n") {
                return Ok(screen.to_owned());
            }
            if let Some(why) = answer.strip_prefix("error: ") {
                return Err(why.trim_end().to_owned());
            }
            let package = self.port.as_ref().map_or("The app", |(_, package)| package);
            return Err(format!("{package} does not answer. Start it first; it must be a debug build made with the current library"));
        }
        Err(last)
    }

    /// PNG of the whole device screen.
    pub fn screenshot(&self) -> Result<Vec<u8>> {
        self.adb(&["exec-out", "screencap", "-p"])
    }
    /// What any app shows, from the accessibility tree: text and position of each item.
    pub fn device_screen(&self) -> Result<String> {
        let items = self.items()?;
        let line = |item: &Item| format!("{:?} at {} {}\n", item.text, item.x, item.y);
        Ok(items.iter().map(line).collect())
    }
    fn items(&self) -> Result<Vec<Item>> {
        let out = self.adb(&["exec-out", "uiautomator", "dump", "/dev/tty"])?;
        let xml = String::from_utf8_lossy(&out);
        if !xml.contains("<hierarchy") {
            return Err("Android could not read the screen, usually because something is moving. Take a screenshot instead".into());
        }
        Ok(xml.split("<node ").skip(1).filter_map(Item::parse).collect())
    }
    /// Tap an item of [`Self::device_screen`] by its text.
    pub fn device_tap_text(&self, text: &str) -> Result<()> {
        let items = self.items()?;
        let item = items.iter().find(|i| i.text == text).or_else(|| items.iter().find(|i| i.text.contains(text)))
            .ok_or(format!("The device screen does not show {text:?}"))?;
        self.device_tap(item.x, item.y)
    }
    /// In pixels of the screenshot.
    pub fn device_tap(&self, x: i32, y: i32) -> Result<()> {
        self.shell(&format!("input tap {x} {y}")).map(drop)
    }
    /// Such as `BACK`, `HOME` or `ENTER`.
    pub fn device_key(&self, key: &str) -> Result<()> {
        self.shell(&format!("input keyevent {}", plain(key)?)).map(drop)
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        self.release();
    }
}
/// A name for the device's shell. Nothing else reaches it from outside.
fn plain(text: &str) -> Result<&str> {
    let ok = !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'));
    ok.then_some(text).ok_or(format!("{text:?} is not a valid name"))
}

struct Item {
    text: String,
    x: i32,
    y: i32,
}
impl Item {
    fn parse(node: &str) -> Option<Self> {
        let attribute = |name: &str| {
            let rest = node.split_once(&format!("{name}=\""))?.1;
            Some(rest.split_once('"')?.0)
        };
        let text = [attribute(" text").or(attribute("text"))?, attribute("content-desc")?].into_iter().find(|t| !t.is_empty())?;
        let numbers: Vec<i32> = attribute("bounds")?.split(['[', ']', ',']).filter_map(|n| n.parse().ok()).collect();
        let [left, top, right, bottom] = numbers[..] else { return None };
        // UIAutomator also emits numeric references for supplementary characters.
        // Decode once: a literal "&#10;" is serialized as "&amp;#10;".
        let mut parts = text.split('&');
        let mut plain = String::with_capacity(text.len());
        plain.push_str(parts.next().unwrap_or_default());
        for part in parts {
            let decoded = part.split_once(';').and_then(|(name, rest)| Some((xml_char(name)?, rest)));
            if let Some((ch, rest)) = decoded {
                plain.push(ch);
                plain.push_str(rest);
            } else {
                plain.push('&');
                plain.push_str(part);
            }
        }
        Some(Self { text: plain, x: (left + right) / 2, y: (top + bottom) / 2 })
    }
}

fn xml_char(name: &str) -> Option<char> {
    match name {
        "quot" => Some('"'),
        "apos" => Some('\''),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        _ => {
            let number = name.strip_prefix('#')?;
            let (digits, radix) = number.strip_prefix('x').map_or((number, 10), |hex| (hex, 16));
            char::from_u32(u32::from_str_radix(digits, radix).ok()?)
        }
    }
}

#[test]
fn device_labels_decode_numeric_references_once() {
    let item = Item::parse(r#"text="春日 &#127902;&#x1F3AC;&#10;&amp;#10;" content-desc="" bounds="[0,0][120,80]""#).unwrap();
    assert_eq!(item.text, "春日 🎞🎬\n&#10;");
    let item = Item::parse(r#"text="" content-desc="&quot;A&amp;B&quot; &#xD800;" bounds="[0,0][120,80]""#).unwrap();
    assert_eq!(item.text, "\"A&B\" &#xD800;");
}
