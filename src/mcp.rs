use std::cell::RefCell;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};

use crate::{clock, widgets::Settings};

const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_REQUEST: usize = 16_384;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    token: String,
    tool: String,
    arguments: Value,
}

type Reply = Result<Value, String>;

struct Job {
    request: Request,
    reply: SyncSender<Reply>,
    expires_at: Instant,
}

impl Job {
    fn run(self, now: Instant, handle: impl FnOnce(Request) -> Reply) {
        let result = if now < self.expires_at {
            handle(self.request)
        } else {
            Err("DeskTiles timed out before starting the request.".into())
        };
        // The bridge may have stopped waiting while the UI was busy.
        let _ = self.reply.try_send(result);
    }
}

struct Bridge {
    stop: Arc<AtomicBool>,
    jobs: Receiver<Job>,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(path) = clock::settings_path("mcp-session.json") {
            let _ = std::fs::remove_file(path);
        }
    }
}

thread_local! {
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
}

pub fn enabled() -> bool {
    BRIDGE.with_borrow(Option::is_some)
}

pub fn restore() {
    if clock::settings_path("mcp-enabled")
        .and_then(std::fs::read)
        .as_deref()
        .is_ok_and(|value| value == b"1")
        && let Err(error) = set_enabled(true)
    {
        clock::show_error("Could not start the MCP connection.", &error);
    }
}

pub fn shutdown() {
    BRIDGE.replace(None);
}

pub fn set_enabled(active: bool) -> io::Result<()> {
    if active == enabled() {
        return Ok(());
    }
    if !active {
        clock::write_setting("mcp-enabled", b"0")?;
        shutdown();
        return Ok(());
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    listener.set_nonblocking(true)?;
    let mut random = [0u8; 32];
    // A fresh secret is generated for each run and stays inside the user's LocalAppData.
    let result = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            random.as_mut_ptr(),
            32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if result != 0 {
        return Err(io::Error::other(
            "Could not generate an MCP session secret.",
        ));
    }
    let token = random
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let stop = Arc::new(AtomicBool::new(false));
    let running = Arc::clone(&stop);
    let (sender, jobs) = mpsc::sync_channel(4);
    let worker_token = token.clone();
    std::thread::Builder::new()
        .name("DeskTiles MCP bridge".into())
        .spawn(move || {
            while !running.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = serve(stream, &worker_token, &sender);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    Err(_) => break,
                }
            }
        })?;
    let bridge = Bridge { stop, jobs };
    let session = serde_json::to_vec(&json!({"port":port,"token":token}))?;
    clock::write_setting("mcp-session.json", &session)?;
    clock::write_setting("mcp-enabled", b"1")?;
    BRIDGE.replace(Some(bridge));
    Ok(())
}

fn serve(mut stream: TcpStream, token: &str, sender: &SyncSender<Job>) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    // One bounded line per connection. Slow or malformed local clients never block the UI.
    let mut reader = BufReader::new(&stream);
    let mut line = Vec::new();
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let data = reader.fill_buf()?;
        if data.is_empty() || std::time::Instant::now() > deadline {
            return Ok(());
        }
        let end = data
            .iter()
            .position(|&byte| byte == b'\n')
            .map(|index| index + 1);
        let length = end.unwrap_or(data.len());
        if line.len() + length > MAX_REQUEST {
            return Ok(());
        }
        line.extend_from_slice(&data[..length]);
        reader.consume(length);
        if end.is_some() {
            break;
        }
    }
    let Ok(request) = serde_json::from_slice::<Request>(&line) else {
        return Ok(());
    };
    if request.token.len() != token.len()
        || request
            .token
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |diff, (left, right)| diff | (left ^ right))
            != 0
    {
        return Ok(());
    }
    let (reply, result) = mpsc::sync_channel(1);
    let expires_at = Instant::now() + TIMEOUT;
    let output = match sender.try_send(Job {
        request,
        reply,
        expires_at,
    }) {
        Ok(()) => match result.recv_timeout(expires_at.saturating_duration_since(Instant::now())) {
            Ok(Ok(value)) => json!({"result":value}),
            Ok(Err(error)) => json!({"error":error}),
            Err(_) => {
                json!({"error":"DeskTiles did not respond. Check the manager before retrying a change."})
            }
        },
        Err(_) => json!({"error":"DeskTiles is busy."}),
    };
    serde_json::to_writer(&mut stream, &output)?;
    stream.write_all(b"\n")
}

pub fn dispatch() {
    let job = BRIDGE.with_borrow(|bridge| bridge.as_ref()?.jobs.try_recv().ok());
    if let Some(job) = job {
        job.run(Instant::now(), |request| {
            let mut result = execute(&request.tool, request.arguments);
            if let Ok(value) = &mut result
                && request.tool != "list_widgets"
                && request.tool != "get_widget"
            {
                clock::sync_manager();
                if let Some(object) = value.as_object_mut() {
                    object.insert("applied".into(), Value::Bool(true));
                }
            }
            result
        });
    }
}

fn execute(tool: &str, arguments: Value) -> Reply {
    let mut fields = arguments
        .as_object()
        .ok_or("Arguments must be an object.")?
        .clone();
    match tool {
        "list_widgets" if fields.is_empty() => Ok(json!({"widgets": clock::list_widgets()})),
        "get_widget" => {
            let id = take_id(&mut fields)?;
            if !fields.is_empty() {
                return Err("Unexpected arguments.".into());
            }
            Ok(json!(clock::get_widget(id)?))
        }
        "create_widget" => {
            check_fields(&fields)?;
            let settings =
                serde_json::from_value(Value::Object(fields)).map_err(|error| error.to_string())?;
            Ok(json!(clock::add_widget(settings)?))
        }
        "update_widget" => {
            let id = take_id(&mut fields)?;
            check_fields(&fields)?;
            if fields.is_empty() {
                return Err("Provide at least one property to update.".into());
            }
            let current = clock::get_widget(id)?;
            let mut merged = json!(current.settings);
            let settings = merged
                .as_object_mut()
                .ok_or("Could not update widget settings.")?;
            if let Some(kind) = fields.get("type").and_then(Value::as_str)
                && matches!(kind, "system" | "now-playing")
                && !fields.contains_key("timeZone")
            {
                settings.insert("timeZone".into(), Value::Null);
            }
            settings.extend(fields);
            let settings: Settings =
                serde_json::from_value(merged).map_err(|error| error.to_string())?;
            Ok(json!(clock::update_widget(id, settings)?))
        }
        "delete_widget" => {
            let id = take_id(&mut fields)?;
            if !fields.is_empty() {
                return Err("Unexpected arguments.".into());
            }
            Ok(json!({"deleted": clock::delete_widget(id)?}))
        }
        _ => Err("Unsupported widget request.".into()),
    }
}

fn take_id(fields: &mut serde_json::Map<String, Value>) -> Result<u64, String> {
    fields
        .remove("id")
        .and_then(|value| value.as_u64())
        .filter(|id| *id != 0)
        .ok_or_else(|| "A positive widget ID is required.".into())
}

fn check_fields(fields: &serde_json::Map<String, Value>) -> Result<(), String> {
    if fields.keys().any(|name| {
        !matches!(
            name.as_str(),
            "type" | "timeZone" | "title" | "visible" | "position"
        )
    }) {
        return Err("Unknown widget property.".into());
    }
    Ok(())
}

pub fn copy_config(window: windows_sys::Win32::Foundation::HWND) -> io::Result<()> {
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };

    let script = std::env::current_exe()?.with_file_name("desktiles-mcp.py");
    let config = json!({"mcpServers":{"desktiles":{"command":"python","args":[script]}}});
    let text = serde_json::to_string_pretty(&config)?;
    let utf16: Vec<_> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let bytes = utf16.len() * std::mem::size_of::<u16>();
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if memory.is_null() {
            return Err(io::Error::last_os_error());
        }
        let buffer = GlobalLock(memory).cast::<u16>();
        if buffer.is_null() {
            let error = io::Error::last_os_error();
            GlobalFree(memory);
            return Err(error);
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), buffer, utf16.len());
        GlobalUnlock(memory);
        if OpenClipboard(window) == 0 {
            let error = io::Error::last_os_error();
            GlobalFree(memory);
            return Err(error);
        }
        const CF_UNICODETEXT: u32 = 13;
        let result = if EmptyClipboard() != 0
            && !SetClipboardData(CF_UNICODETEXT, memory as HANDLE).is_null()
        {
            Ok(())
        } else {
            let error = io::Error::last_os_error();
            GlobalFree(memory);
            Err(error)
        };
        CloseClipboard();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_expired_mutation_does_not_start() {
        let now = Instant::now();
        let (reply, result) = mpsc::sync_channel(1);
        let job = Job {
            request: Request {
                token: String::new(),
                tool: "create_widget".into(),
                arguments: json!({"type":"system"}),
            },
            reply,
            expires_at: now,
        };

        job.run(now, |_| panic!("expired work reached the widget handler"));

        assert!(result.try_recv().unwrap().is_err());
    }
}
