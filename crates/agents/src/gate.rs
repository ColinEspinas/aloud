//! Has the agent ask before it uses its tools, for as long as it has to.
//!
//! Claude's program allows by itself whatever only reads, and what the user
//! allowed it for good: nobody hears of these. While someone else than the user
//! talks to it, the user is to. So the program asks here before each of its
//! tools, as a hook of its own, and is told to ask as it does for the others.
//! At any other time it is told nothing, and goes on as it would.
//!
//! It is asked over this computer's own network, at an address that only the
//! program is given. When it can't be reached, the program goes on: the user's
//! own work never waits for it.

use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

/// How long the program waits for it, and it for the program.
const WAITS: Duration = Duration::from_secs(5);
/// The most that is read of what the program is about to do: a file may be
/// written whole.
const MOST: usize = 64 << 20;

#[derive(Debug, Default)]
struct Shut {
    shut: bool,
    /// The agents that the program sent, by their number, and whether it was
    /// shut as each began: it stays so for them, whoever is spoken to since.
    sent: HashMap<String, bool>,
}

/// A clone is the same one.
#[derive(Clone, Debug)]
pub struct Gate {
    at: SocketAddr,
    /// What only the program knows.
    secret: Arc<str>,
    shut: Arc<Mutex<Shut>>,
}

impl Gate {
    /// The tools that `spares` says so of are never asked about.
    pub fn open(spares: fn(&str) -> bool) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut secret = [0; 16];
        getrandom::fill(&mut secret).map_err(io::Error::other)?;
        let secret: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let gate = Self { at: listener.local_addr()?, secret: secret.into(), shut: Arc::default() };
        let of = gate.clone();
        std::thread::Builder::new().name("gate".into()).spawn(move || {
            for asks in listener.incoming().flatten() {
                let of = of.clone();
                let answers = move || {
                    if let Err(error) = of.answers(&asks, spares) {
                        log::debug!("gate: {error}");
                    }
                };
                if let Err(error) = std::thread::Builder::new().name("gate".into()).spawn(answers) {
                    log::warn!("gate: {error}");
                }
            }
        })?;
        Ok(gate)
    }

    /// Whether each tool is to be asked about from now on.
    pub fn shuts(&self, shut: bool) {
        self.shut.lock().unwrap_or_else(PoisonError::into_inner).shut = shut;
    }

    /// What the program is to be told of it, among its settings.
    pub fn hooks(&self) -> Value {
        let url = format!("http://{}/{}", self.at, self.secret);
        let hook = json!({ "type": "http", "url": url, "timeout": WAITS.as_secs() });
        json!({ "PreToolUse": [{ "matcher": "*", "hooks": [hook] }] })
    }

    /// Whether the tool in `asks` is asked about.
    fn stops(&self, asks: &Value, spares: fn(&str) -> bool) -> bool {
        let mut shut = self.shut.lock().unwrap_or_else(PoisonError::into_inner);
        let is = shut.shut;
        let is = match asks["agent_id"].as_str() {
            Some(sent) => *shut.sent.entry(sent.into()).or_insert(is),
            None => is,
        };
        is && !asks["tool_name"].as_str().is_some_and(spares)
    }

    /// Reads one request, and answers it.
    fn answers(&self, mut stream: &TcpStream, spares: fn(&str) -> bool) -> io::Result<()> {
        stream.set_read_timeout(Some(WAITS))?;
        stream.set_write_timeout(Some(WAITS))?;
        let mut reads = BufReader::new(stream);
        let mut line = String::new();
        reads.read_line(&mut line)?;
        let known = line.split(' ').nth(1).is_some_and(|path| path.strip_prefix('/') == Some(&*self.secret));
        let mut long = 0;
        loop {
            line.clear();
            if reads.read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                long = value.trim().parse().map_err(io::Error::other)?;
            }
        }
        if !known || long > MOST {
            return stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        let mut body = vec![0; long];
        reads.read_exact(&mut body)?;
        // What can't be read is asked about too, if anything is.
        let asks = serde_json::from_slice(&body).unwrap_or_default();
        let stops = self.stops(&asks, spares);
        log::debug!("gate: {} {}", asks["tool_name"], if stops { "is asked about" } else { "goes on" });
        let told = if stops {
            let decision = json!({ "hookEventName": "PreToolUse", "permissionDecision": "ask", "permissionDecisionReason": "Someone else than the user asked for this." });
            json!({ "hookSpecificOutput": decision }).to_string()
        } else {
            String::new()
        };
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            told.len()
        );
        stream.write_all(format!("{head}{told}").as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the program would be told of `asks`, at `path`.
    fn asked(gate: &Gate, path: &str, asks: &Value) -> String {
        let mut stream = TcpStream::connect(gate.at).expect("it is there");
        let body = asks.to_string();
        let head = format!("POST {path} HTTP/1.1\r\nHost: {}\r\ncontent-length: {}\r\n\r\n", gate.at, body.len());
        stream.write_all(head.as_bytes()).expect("written");
        stream.write_all(body.as_bytes()).expect("written");
        let mut told = String::new();
        stream.read_to_string(&mut told).expect("an answer");
        told
    }

    #[test]
    fn a_tool_is_asked_about_only_while_it_has_to_be() {
        let gate = Gate::open(|tool| tool == "WebSearch").expect("it opens");
        let hooks = gate.hooks();
        let url = hooks["PreToolUse"][0]["hooks"][0]["url"].as_str().expect("an address").to_string();
        let path = &url[url.rfind('/').expect("a path")..];
        let uses = |tool: &str, agent: Option<&str>| {
            let mut asks = json!({ "hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": { "file_path": "é.txt" } });
            if let Some(agent) = agent {
                asks["agent_id"] = json!(agent);
            }
            let told = asked(&gate, path, &asks);
            assert!(told.starts_with("HTTP/1.1 200"), "{told}");
            told.contains("\"permissionDecision\":\"ask\"")
        };
        assert!(!uses("Read", None) && !uses("Read", Some("a")));
        gate.shuts(true);
        assert!(uses("Read", None) && !uses("WebSearch", None));
        // Whoever was sent before goes on as before, and who is now doesn't.
        assert!(!uses("Read", Some("a")) && uses("Read", Some("b")));
        gate.shuts(false);
        assert!(!uses("Read", None) && !uses("Read", Some("a")) && uses("Read", Some("b")));
        // Nobody else is told anything.
        gate.shuts(true);
        let told = asked(&gate, "/", &json!({ "tool_name": "Read" }));
        assert!(told.starts_with("HTTP/1.1 404"), "{told}");
    }
}
