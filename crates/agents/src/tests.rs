//! The seam, tried against fake agents: each answers the lines the chat
//! writes as the real one does, with lines recorded from it where one could
//! be run without signing in.

use super::*;
use serde_json::json;
use std::{cell::RefCell, ffi::OsString, rc::Rc, time::Duration};

/// What Cursor's agent 2026.09.08 answered `initialize` with, run as
/// `cursor-agent acp`.
const CURSOR_INITIALIZED: &str = r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"mcpCapabilities":{"http":true,"sse":true},"promptCapabilities":{"audio":false,"embeddedContext":false,"image":true},"sessionCapabilities":{"list":{}}},"authMethods":[{"id":"cursor_login","name":"Cursor Login","description":"Authenticate using existing Cursor login credentials. Run 'agent login' first if not logged in."}]}}"#;

/// What a fake agent answers a line the chat wrote with.
type Answers = Box<dyn FnMut(&Value) -> Vec<Value>>;

/// The lines the chat wrote, and the agent's answers waiting to be heard.
#[derive(Default)]
struct Wire {
    written: Vec<Value>,
    ended: bool,
}

struct FakeProcess {
    wire: Rc<RefCell<Wire>>,
    answers: Rc<RefCell<Answers>>,
    heard: mpsc::UnboundedSender<Heard>,
}

impl Process for FakeProcess {
    fn send(&mut self, line: &str) -> io::Result<()> {
        assert!(!line.contains('\n'), "one line: {line}");
        let line: Value = serde_json::from_str(line).expect("the chat writes JSON");
        self.wire.borrow_mut().written.push(line.clone());
        for answer in (self.answers.borrow_mut())(&line) {
            let _ = self.heard.unbounded_send(Heard::Line(answer.to_string()));
        }
        Ok(())
    }

    fn end(&mut self) {
        self.wire.borrow_mut().ended = true;
    }
}

/// Runs a fake agent in place of the program, and keeps how it was run.
struct FakeRunner {
    wire: Rc<RefCell<Wire>>,
    answers: Rc<RefCell<Answers>>,
    launched: RefCell<Vec<Launch>>,
    /// What Claude is to have kept.
    memory: Option<PathBuf>,
}

impl FakeRunner {
    fn new(answers: impl FnMut(&Value) -> Vec<Value> + 'static) -> Self {
        Self {
            wire: Rc::default(),
            answers: Rc::new(RefCell::new(Box::new(answers))),
            launched: RefCell::default(),
            memory: None,
        }
    }

    fn written(&self) -> Vec<Value> {
        self.wire.borrow().written.clone()
    }
}

impl Runner for FakeRunner {
    fn start(
        &self,
        launch: &Launch,
    ) -> io::Result<(Box<dyn Process>, mpsc::UnboundedReceiver<Heard>)> {
        self.launched.borrow_mut().push(launch.clone());
        let (heard, hearing) = mpsc::unbounded();
        Ok((
            Box::new(FakeProcess {
                wire: self.wire.clone(),
                answers: self.answers.clone(),
                heard,
            }),
            hearing,
        ))
    }

    fn memory(&self) -> Option<PathBuf> {
        self.memory.clone()
    }
}

/// Hears what the agent said until it has said all it had to.
fn hear_all(session: &mut Session, hearing: &mut mpsc::UnboundedReceiver<Heard>) -> Vec<Event> {
    let mut events = Vec::new();
    while let Ok(heard) = hearing.try_recv() {
        match heard {
            Heard::Line(line) => events.extend(session.heard(&line)),
            Heard::Ended(_) => break,
        }
    }
    events
}

fn setup(folder: &Path) -> Setup {
    Setup {
        folder: folder.to_path_buf(),
        instructions: "Your words are spoken aloud.".into(),
        servers: vec![json!({ "name": "screen", "command": "/apps/screen", "args": [], "env": [] })],
        options: Vec::new(),
        resumes: None,
        bare: false,
        before: String::new(),
        gate: None,
    }
}

fn update(update: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s1", "update": update } })
}

fn answer(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// An agent as Cursor's ACP server answered: it calls the tool titled `tool`, once it
/// is allowed, and says what it found.
fn reading_agent(tool: &'static str) -> impl FnMut(&Value) -> Vec<Value> {
    let mut prompt: Option<Value> = None;
    move |line| {
        let id = line.get("id").cloned().unwrap_or(Value::Null);
        match line.get("method").and_then(Value::as_str) {
            Some("initialize") => vec![serde_json::from_str(CURSOR_INITIALIZED).expect("JSON")],
            Some("session/new") => vec![answer(&id, json!({ "sessionId": "s1" }))],
            Some("session/prompt") => {
                prompt = Some(id);
                vec![
                    update(
                        json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hmm" } }),
                    ),
                    update(
                        json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Let me " } }),
                    ),
                    update(
                        json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "read it." } }),
                    ),
                    update(
                        json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": tool, "kind": "other", "status": "pending", "rawInput": {} }),
                    ),
                    json!({ "jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {
                        "sessionId": "s1",
                        "toolCall": { "toolCallId": "c1", "title": tool, "rawInput": {} },
                        "options": [
                            { "optionId": "once", "name": "Allow", "kind": "allow_once" },
                            { "optionId": "always", "name": "Always allow", "kind": "allow_always" },
                            { "optionId": "no", "name": "Reject", "kind": "reject_once" },
                        ],
                    } }),
                ]
            }
            Some("session/cancel") => match prompt.take() {
                Some(prompt) => vec![answer(&prompt, json!({ "stopReason": "cancelled" }))],
                None => vec![],
            },
            // The user's answer to the question.
            None if id == json!(7) => {
                let allowed = line.pointer("/result/outcome/optionId") != Some(&json!("no"))
                    && line.pointer("/result/outcome/outcome") == Some(&json!("selected"));
                let prompt = prompt.take().unwrap_or(Value::Null);
                if allowed {
                    vec![
                        update(
                            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "in_progress" }),
                        ),
                        update(
                            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
                            "content": [{ "type": "content", "content": { "type": "text", "text": "# Example Domain" } }] }),
                        ),
                        update(
                            json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "It is the example page." } }),
                        ),
                        answer(&prompt, json!({ "stopReason": "end_turn" })),
                    ]
                } else {
                    vec![
                        update(
                            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "failed" }),
                        ),
                        answer(&prompt, json!({ "stopReason": "end_turn" })),
                    ]
                }
            }
            _ => vec![],
        }
    }
}

fn said(events: &[Event]) -> Vec<Said> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Said(said) => Some(said.clone()),
            _ => None,
        })
        .collect()
}

fn question(events: &[Event]) -> (Question, Ask) {
    events
        .iter()
        .find_map(|event| match event {
            Event::Asked(question, ask) => Some((question.clone(), ask.clone())),
            _ => None,
        })
        .expect("a question")
}

#[test]
fn a_turn_reads_as_it_is_shown_and_its_tools_are_the_users_to_allow() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(reading_agent("Read page"));
    let program = Path::new("/usr/local/bin/opencode");
    let (mut session, mut hearing) =
        Session::start(&runner, AgentKind::OpenCode, program, &setup(folder.path()))
            .expect("started");
    // Sent at once: the message waits for the session.
    session.send("What is this page?".into()).expect("sent");
    let events = hear_all(&mut session, &mut hearing);

    let launched = runner.launched.borrow()[0].clone();
    assert_eq!(launched.program, program);
    assert_eq!(launched.arguments, vec![OsString::from("acp")]);
    assert_eq!(launched.folder, folder.path());

    let written = runner.written();
    let methods: Vec<&str> = written
        .iter()
        .filter_map(|line| line.get("method").and_then(Value::as_str))
        .collect();
    assert_eq!(methods, ["initialize", "session/new", "session/prompt"]);
    assert_eq!(written[0]["params"]["protocolVersion"], 1);
    assert_eq!(
        written[0]["params"]["clientCapabilities"]["terminal"],
        false
    );
    let server = &written[1]["params"]["mcpServers"][0];
    assert_eq!(server["name"], "screen");
    assert_eq!(written[1]["params"]["cwd"], json!(folder.path()));
    // This agent takes no system prompt: it is told before the message.
    assert_eq!(written[1]["params"].get("systemPrompt"), None);
    let prompt = &written[2]["params"];
    assert_eq!(prompt["sessionId"], "s1");
    assert!(
        prompt["prompt"][0]["text"]
            .as_str()
            .expect("instructions")
            .starts_with("Your words are spoken aloud.")
    );
    assert_eq!(prompt["prompt"][1]["text"], "What is this page?");

    // Nothing is allowed until the user says so.
    assert_eq!(runner.written().len(), 3);
    let (asked, ask) = question(&events);
    assert_eq!(ask.tool, "Read page");
    session.answer(&asked, Answer::Allow).expect("answered");
    assert_eq!(
        runner.written()[3],
        json!({ "jsonrpc": "2.0", "id": 7, "result": { "outcome": { "outcome": "selected", "optionId": "once" } } })
    );
    let mut events = events;
    events.extend(hear_all(&mut session, &mut hearing));
    assert_eq!(
        said(&events),
        vec![
            Said::Text {
                message: "acp-1".into(),
                text: "Let me ".into()
            },
            Said::Text {
                message: "acp-1".into(),
                text: "read it.".into()
            },
            Said::ToolCalled {
                id: "c1".into(),
                name: "Read page".into(),
                input: json!({})
            },
            Said::ToolAnswered {
                id: "c1".into(),
                failed: false,
                text: "# Example Domain".into()
            },
            Said::Text {
                message: "acp-1".into(),
                text: "It is the example page.".into()
            },
            Said::Ended {
                failed: false,
                text: String::new(),
                cost_usd: None
            },
        ]
    );

    // The next message goes on in the same session, without the
    // instructions again.
    session.send("And the next?".into()).expect("sent");
    let prompt = runner.written().last().expect("a prompt").clone();
    assert_eq!(prompt["method"], "session/prompt");
    assert_eq!(prompt["params"]["prompt"].as_array().map(Vec::len), Some(1));
    session.end();
    assert!(runner.wire.borrow().ended);
}

#[test]
fn the_answers_the_user_gives_are_the_agent_s_options() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(reading_agent("Write notes.md"));
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::Gemini,
        Path::new("/bin/gemini"),
        &setup(folder.path()),
    )
    .expect("started");
    assert_eq!(
        runner.launched.borrow()[0].arguments,
        vec![OsString::from("--acp")]
    );
    session.send("Read it".into()).expect("sent");
    // A tool of the agent's own is the user's to allow.
    let (asked, ask) = question(&hear_all(&mut session, &mut hearing));
    assert!(asked.offers_always());
    assert_eq!(
        ask,
        Ask {
            tool: "Write notes.md".into(),
            input: json!({}),
            kind: "other".into(),
            name: String::new(),
        }
    );
    session.answer(&asked, Answer::Deny).expect("answered");
    assert_eq!(
        runner.written().last().expect("the answer")["result"]["outcome"]["optionId"],
        "no"
    );
    let events = hear_all(&mut session, &mut hearing);
    assert!(matches!(
        &said(&events)[0],
        Said::ToolAnswered { failed: true, .. }
    ));
    // Answered twice, the second is not sent.
    let before = runner.written().len();
    session.answer(&asked, Answer::Allow).expect("nothing");
    assert_eq!(runner.written().len(), before);

    // Always, where the agent offers it; and a question without a way to
    // deny is withdrawn.
    let mut acp = acp::Acp::new(AgentKind::Gemini, &setup(folder.path()));
    let ask = |acp: &mut acp::Acp, options: Value| {
        let reading = acp.read(&json!({ "jsonrpc": "2.0", "id": "q", "method": "session/request_permission",
            "params": { "sessionId": "s1", "toolCall": { "toolCallId": "c", "title": "Run ls" }, "options": options } }).to_string());
        question(&reading.events).0
    };
    let asked = ask(
        &mut acp,
        json!([{ "optionId": "a", "name": "Allow", "kind": "allow_once" }, { "optionId": "b", "name": "Always", "kind": "allow_always" }]),
    );
    let lines = acp.answer(&asked, Answer::AlwaysAllow);
    assert!(lines[0].contains(r#""optionId":"b""#));
    let asked = ask(
        &mut acp,
        json!([{ "optionId": "a", "name": "Allow", "kind": "allow_once" }]),
    );
    assert!(!asked.offers_always());
    let lines = acp.answer(&asked, Answer::Deny);
    assert!(lines[0].contains(r#""outcome":"cancelled""#));
}

#[test]
fn stopping_cancels_the_turn_and_its_questions() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(reading_agent("Write notes.md"));
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::OpenCode,
        Path::new("/bin/opencode"),
        &setup(folder.path()),
    )
    .expect("started");
    session.send("Read it".into()).expect("sent");
    let (asked, _) = question(&hear_all(&mut session, &mut hearing));
    session.interrupt().expect("stopped");
    let written = runner.written();
    let cancelled = &written[written.len() - 2];
    assert_eq!(cancelled["id"], 7);
    assert_eq!(cancelled["result"]["outcome"]["outcome"], "cancelled");
    assert_eq!(written[written.len() - 1]["method"], "session/cancel");
    assert_eq!(written[written.len() - 1]["params"]["sessionId"], "s1");
    // The turn ends as stopped, not failed.
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(
        said(&events).last(),
        Some(&Said::Ended {
            failed: false,
            text: String::new(),
            cost_usd: None
        })
    );
    // The user's answer, too late, isn't sent.
    let before = runner.written().len();
    session.answer(&asked, Answer::Allow).expect("nothing");
    assert_eq!(runner.written().len(), before);
}

#[test]
fn an_agent_no_one_signed_in_to_says_how_to_sign_in() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(|line| {
        let id = line.get("id").cloned().unwrap_or(Value::Null);
        match line.get("method").and_then(Value::as_str) {
            Some("initialize") => vec![serde_json::from_str(CURSOR_INITIALIZED).expect("JSON")],
            Some("session/new") => vec![json!({ "jsonrpc": "2.0", "id": id,
                "error": { "code": -32000, "message": "Authentication required" } })],
            _ => vec![],
        }
    });
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::OpenCode,
        Path::new("/bin/opencode"),
        &setup(folder.path()),
    )
    .expect("started");
    session.send("hi".into()).expect("sent");
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(
        said(&events),
        vec![Said::Ended {
            failed: true,
            text: "opencode isn't signed in. Sign in, then try again.".into(),
            cost_usd: None
        }]
    );
    // Nothing was prompted.
    assert!(
        !runner
            .written()
            .iter()
            .any(|line| line["method"] == "session/prompt")
    );
}

#[test]
fn what_the_chat_doesn_t_serve_is_refused_and_what_it_can_t_read_let_be() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::Gemini, &setup(folder.path()));
    let reading = acp.read(r#"{"jsonrpc":"2.0","id":3,"method":"fs/read_text_file","params":{"sessionId":"s1","path":"/etc/passwd"}}"#);
    assert!(reading.events.is_empty());
    let reply: Value = serde_json::from_str(&reading.replies[0]).expect("JSON");
    assert_eq!(reply["id"], 3);
    assert_eq!(reply["error"]["code"], -32601);
    for line in [
        "",
        "not json",
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"plan","entries":[]}}}"#,
        r#"{"jsonrpc":"2.0","method":"future/thing","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":99,"result":{}}"#,
    ] {
        assert_eq!(acp.read(line), Reading::default(), "{line}");
    }
    // An agent that speaks another version is not gone on with.
    let opening = acp.open();
    assert!(opening[0].contains(r#""method":"initialize""#));
    let reading = acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":2}}"#);
    assert!(reading.replies.is_empty());
    assert!(matches!(
        &said(&reading.events)[0],
        Said::Ended { failed: true, text, .. } if text.contains("another version")
    ));
}

#[test]
fn a_stop_reason_that_isn_t_the_end_says_why() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::Codex, &setup(folder.path()));
    acp.open();
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    acp.read(r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"x"}}"#);
    let ended = |acp: &mut acp::Acp, answer: &str| {
        let line = acp.prompt("go".into()).pop().expect("a prompt");
        let id: Value = serde_json::from_str::<Value>(&line).expect("JSON")["id"].clone();
        said(
            &acp.read(
                &json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": answer } })
                    .to_string(),
            )
            .events,
        )
    };
    assert!(
        matches!(&ended(&mut acp, "refusal")[0], Said::Ended { failed: true, text, .. } if text == "Codex declined to answer this.")
    );
    assert!(matches!(
        &ended(&mut acp, "max_tokens")[0],
        Said::Ended { failed: true, .. }
    ));
    assert!(matches!(
        &ended(&mut acp, "end_turn")[0],
        Said::Ended { failed: false, .. }
    ));
}

#[test]
fn agents_are_named_in_the_settings_by_their_id() {
    for kind in AgentKind::ALL {
        assert_eq!(AgentKind::of(kind.id()), Some(kind));
        assert!(kind.signed_out().starts_with(kind.name()));
    }
    assert_eq!(AgentKind::of("emacs"), None);
}

#[test]
fn the_model_and_effort_an_agent_offers_are_read_and_set() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup(folder.path()));
    acp.open();
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    let reading = acp.read(&json!({ "jsonrpc": "2.0", "id": 1, "result": { "sessionId": "s1", "configOptions": [
        { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "default",
          "options": [{ "value": "default", "name": "Default (Opus)" }, { "value": "haiku", "name": "Haiku" }] },
        { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "medium",
          "options": [{ "group": "levels", "name": "Levels", "options": [{ "value": "low", "name": "Low" }, { "value": "medium", "name": "Medium" }] }] },
        { "id": "fast", "name": "Fast", "type": "boolean", "currentValue": false },
    ] } }).to_string());
    // The session is there, then its options.
    assert_eq!(reading.events.first(), Some(&Event::Ready));
    let Some(Event::Options(options)) = reading.events.get(1) else {
        panic!("options: {:?}", reading.events);
    };
    assert_eq!(options.len(), 2, "a switch isn't a select");
    assert_eq!(options[0].category.as_deref(), Some("model"));
    assert_eq!(options[0].current, "default");
    assert_eq!(
        options[1].choices,
        vec![
            ("low".into(), "Low".into()),
            ("medium".into(), "Medium".into())
        ]
    );
    let line: Value = serde_json::from_str(&acp.set_option("model", "haiku")[0]).expect("JSON");
    assert_eq!(line["method"], "session/set_config_option");
    assert_eq!(
        line["params"],
        json!({ "sessionId": "s1", "configId": "model", "value": "haiku" })
    );
    // The answer, and an update the agent sends by itself, give the options
    // as they stand.
    let reading = acp.read(&json!({ "jsonrpc": "2.0", "id": line["id"], "result": { "configOptions": [
        { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "haiku",
          "options": [{ "value": "haiku", "name": "Haiku" }] }] } }).to_string());
    assert!(matches!(&reading.events[0], Event::Options(options) if options[0].current == "haiku"));
    let reading = acp.read(
        &update(json!({ "sessionUpdate": "config_option_update", "configOptions": [] }))
            .to_string(),
    );
    assert_eq!(reading.events, vec![Event::Options(Vec::new())]);
    // A refusal leaves things as they were, and says them again for what
    // showed the change.
    let line: Value = serde_json::from_str(&acp.set_option("model", "nope")[0]).expect("JSON");
    let reading = acp.read(&json!({ "jsonrpc": "2.0", "id": line["id"], "error": { "code": -32602, "message": "no" } }).to_string());
    assert_eq!(reading.events, vec![Event::Options(Vec::new())]);
    assert!(reading.replies.is_empty());
}

#[test]
fn models_listed_the_older_way_are_read_and_set() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::OpenCode, &setup(folder.path()));
    acp.open();
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    let reading = acp.read(
        &json!({ "jsonrpc": "2.0", "id": 1, "result": { "sessionId": "s1",
        "models": { "currentModelId": "auto", "availableModels": [
            { "modelId": "auto", "name": "Auto" }, { "modelId": "fast-1", "name": "Fast 1" }] } } })
        .to_string(),
    );
    let Some(Event::Options(options)) = reading.events.get(1) else {
        panic!("options: {:?}", reading.events);
    };
    assert_eq!(options[0].id, acp::SESSION_MODEL);
    assert_eq!(options[0].category.as_deref(), Some("model"));
    assert_eq!(options[0].current, "auto");
    let line: Value =
        serde_json::from_str(&acp.set_option(acp::SESSION_MODEL, "fast-1")[0]).expect("JSON");
    assert_eq!(line["method"], "session/set_model");
    assert_eq!(
        line["params"],
        json!({ "sessionId": "s1", "modelId": "fast-1" })
    );
    let reading =
        acp.read(&json!({ "jsonrpc": "2.0", "id": line["id"], "result": {} }).to_string());
    assert!(
        matches!(&reading.events[0], Event::Options(options) if options[0].current == "fast-1")
    );
    // An agent that lists none offers no choice.
    let mut acp = acp::Acp::new(AgentKind::OpenCode, &setup(folder.path()));
    acp.open();
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    let reading = acp.read(r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s1"}}"#);
    assert_eq!(reading.events, vec![Event::Ready]);
}

#[test]
fn an_agent_that_takes_a_system_prompt_is_given_the_instructions_once() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup(folder.path()));
    acp.open();
    let opened = acp.read(
        &answer(
            &json!(0),
            json!({
                "protocolVersion": 1,
                "agentCapabilities": { "sessionCapabilities": { "systemPrompt": { "mode": { "override": {} } } } },
            }),
        )
        .to_string(),
    );
    let new: Value = serde_json::from_str(&opened.replies[0]).expect("JSON");
    assert_eq!(new["method"], "session/new");
    let given = &new["params"]["systemPrompt"];
    assert_eq!(given["mode"], "append");
    assert_eq!(given["content"][0]["text"], "Your words are spoken aloud.");
    acp.read(&answer(&json!(1), json!({ "sessionId": "s1" })).to_string());
    let prompt: Value = serde_json::from_str(&acp.prompt("Hello".into())[0]).expect("JSON");
    assert_eq!(
        prompt["params"]["prompt"],
        json!([{ "type": "text", "text": "Hello" }])
    );
}

#[test]
fn a_picture_is_given_to_an_agent_that_takes_some_only() {
    let message = || Message {
        text: "Look".into(),
        picture: Some(vec![0xff, 0xd8]),
        ..Message::default()
    };
    for (takes, blocks) in [(true, 2), (false, 1)] {
        let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &Setup::default());
        acp.open();
        let capabilities = json!({
            "protocolVersion": 1,
            "agentCapabilities": { "promptCapabilities": { "image": takes } },
        });
        acp.read(&answer(&json!(0), capabilities).to_string());
        acp.read(&answer(&json!(1), json!({ "sessionId": "s1" })).to_string());
        assert_eq!(acp.sees(), takes);
        let prompt: Value = serde_json::from_str(&acp.prompt(message())[0]).expect("JSON");
        let given = prompt["params"]["prompt"].as_array().expect("blocks");
        assert_eq!(given.len(), blocks);
        if takes {
            assert_eq!(
                given[1],
                json!({ "type": "image", "mimeType": "image/jpeg", "data": "/9g=" })
            );
        }
    }
}

#[test]
fn what_a_tool_does_is_known_when_it_is_asked_for() {
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &Setup::default());
    acp.read(
        &json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "update": {
            "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Read a.txt", "kind": "read",
            "_meta": { "claudeCode": { "toolName": "Read" } },
        } } })
        .to_string(),
    );
    let asked = acp.read(
        &json!({ "jsonrpc": "2.0", "id": 5, "method": "session/request_permission", "params": {
            "toolCall": { "toolCallId": "t1", "title": "Read a.txt" }, "options": [],
        } })
        .to_string(),
    );
    let [Event::Asked(_, ask)] = asked.events.as_slice() else {
        panic!("{:?}", asked.events)
    };
    assert_eq!((ask.kind.as_str(), ask.name.as_str()), ("read", "Read"));
}

/// The answer to `session/new` of an agent with a model and a mode, whose
/// efforts are the model's.
fn chosen_options(model: &str, mode: &str) -> serde_json::Value {
    let effort = if model == "opus" { "low" } else { "high" };
    json!([
        { "id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": mode,
          "options": [{ "value": "auto", "name": "Auto" }, { "value": "default", "name": "Ask" }] },
        { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model,
          "options": [{ "value": "fable", "name": "Fable" }, { "value": "opus", "name": "Opus" }] },
        { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": effort,
          "options": [{ "value": effort, "name": effort }] },
    ])
}

#[test]
fn nothing_is_given_to_the_agent_before_its_options_are_set() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(
        AgentKind::ClaudeCode,
        &Setup {
            options: vec![
                ("model".into(), "opus".into()),
                ("effort".into(), "low".into()),
                ("gone".into(), "whatever".into()),
            ],
            ..setup(folder.path())
        },
    );
    acp.open();
    // Said before anything is there.
    assert!(acp.prompt("Delete it all".into()).is_empty());
    assert!(acp.set_option("mode", "default").is_empty());
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    let reading = acp.read(
        &json!({ "jsonrpc": "2.0", "id": 1, "result": {
            "sessionId": "s1", "configOptions": chosen_options("fable", "auto") } })
        .to_string(),
    );
    assert!(!reading.events.contains(&Event::Ready));
    assert_eq!(reading.replies.len(), 1);
    assert!(reading.replies[0].contains(r#""configId":"model""#));
    // The model brings its effort: only the mode is left.
    let reading = acp.read(
        &json!({ "jsonrpc": "2.0", "id": 2, "result": { "configOptions": chosen_options("opus", "auto") } })
            .to_string(),
    );
    assert_eq!(reading.replies.len(), 1);
    assert!(reading.replies[0].contains(r#""configId":"mode""#));
    let reading = acp.read(
        &json!({ "jsonrpc": "2.0", "id": 3, "result": { "configOptions": chosen_options("opus", "default") } })
            .to_string(),
    );
    assert_eq!(reading.events.first(), Some(&Event::Ready));
    assert_eq!(reading.replies.len(), 1);
    assert!(reading.replies[0].contains("Delete it all"));
    assert!(acp.under_way());
}

#[test]
fn a_message_taken_back_before_the_agent_had_it_is_not_under_way() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup(folder.path()));
    acp.open();
    acp.prompt("Hello".into());
    assert!(!acp.under_way());
    assert!(acp.interrupt().is_empty());
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    let reading = acp.read(r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s1"}}"#);
    assert!(reading.replies.is_empty());
}

/// An agent whose memory is full, as Claude's adapter 0.119.2 answers: each
/// message has it compact first, and one stopped then has it all to do
/// again. It is done with it, and answers, when told so by `finish`.
#[derive(Clone, Default)]
struct Full {
    prompt: Rc<RefCell<Option<Value>>>,
    compactions: Rc<RefCell<usize>>,
}

impl Full {
    fn compaction(&self, status: &str) -> Value {
        let id = format!("c{}", self.compactions.borrow());
        update(json!({ "sessionUpdate": "compaction_update", "compactionId": id, "status": status }))
    }

    fn answers(&self) -> impl FnMut(&Value) -> Vec<Value> + use<> {
        let full = self.clone();
        move |line| {
            let id = line.get("id").cloned().unwrap_or(Value::Null);
            match line.get("method").and_then(Value::as_str) {
                Some("initialize") => vec![answer(&id, json!({ "protocolVersion": 1 }))],
                Some("session/new") => vec![answer(&id, json!({ "sessionId": "s1" }))],
                Some("session/prompt") => {
                    *full.prompt.borrow_mut() = Some(id);
                    *full.compactions.borrow_mut() += 1;
                    vec![full.compaction("in_progress")]
                }
                Some("session/cancel") => {
                    let prompt = full.prompt.borrow_mut().take();
                    prompt.map_or_else(Vec::new, |prompt| {
                        vec![
                            full.compaction("cancelled"),
                            answer(&prompt, json!({ "stopReason": "cancelled" })),
                        ]
                    })
                }
                _ => vec![],
            }
        }
    }

    fn finish(&self) -> Vec<Value> {
        let prompt = self.prompt.borrow_mut().take().expect("a prompt");
        vec![
            self.compaction("completed"),
            update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Twelve." } })),
            answer(&prompt, json!({ "stopReason": "end_turn" })),
        ]
    }
}

#[test]
fn a_compaction_stopped_is_begun_again_and_let_be_is_followed_by_the_answer() {
    let folder = tempfile::tempdir().expect("a folder");
    let full = Full::default();
    let runner = FakeRunner::new(full.answers());
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::ClaudeCode,
        Path::new("/bin/claude-agent-acp"),
        &setup(folder.path()),
    )
    .expect("started");
    // It is asked for as a compaction, whose end is always told.
    let declared = &runner.written()[0]["params"]["clientCapabilities"];
    assert_eq!(declared["session"]["compaction"], json!({}));

    let ended = Event::Said(Said::Ended {
        failed: false,
        text: String::new(),
        cost_usd: None,
    });
    session.send("What is the number?".into()).expect("sent");
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(events.last(), Some(&Event::Compacting(true)));
    assert!(session.interrupt().expect("stopped"));
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(events, [Event::Compacting(false), ended.clone()]);
    session.send("Hello?".into()).expect("sent");
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(events, [Event::Compacting(true)]);
    assert_eq!(*full.compactions.borrow(), 2);

    let events: Vec<Event> = full
        .finish()
        .iter()
        .flat_map(|line| session.heard(&line.to_string()))
        .collect();
    let text = Said::Text {
        message: "acp-2".into(),
        text: "Twelve.".into(),
    };
    assert_eq!(events, [Event::Compacting(false), Event::Said(text), ended]);
}

/// What an agent that speaks for itself says in `updates`.
fn read_updates(updates: &[Value]) -> Vec<Vec<Event>> {
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup(Path::new("/")));
    updates
        .iter()
        .map(|said| acp.read(&update(said.clone()).to_string()).events)
        .collect()
}

#[test]
fn a_compaction_is_known_however_it_goes() {
    let told = |id: &str, status: &str| {
        json!({ "sessionUpdate": "compaction_update", "compactionId": id, "status": status })
    };
    let chunk = |id: &str| json!({ "sessionUpdate": "compaction_summary_chunk", "compactionId": id, "content": { "type": "text", "text": "The user" } });
    let (begins, over) = (vec![Event::Compacting(true)], vec![Event::Compacting(false)]);
    for end in ["completed", "failed", "cancelled", "some_day_another"] {
        assert_eq!(
            read_updates(&[
                told("a", "in_progress"),
                told("a", end),
                // What is still said of it doesn't begin it again.
                chunk("a"),
                // A summary may be the first of one.
                chunk("b"),
                told("b", end),
            ]),
            [begins.clone(), over.clone(), vec![], begins.clone(), over.clone()],
            "{end}"
        );
    }
}

/// As Claude's adapter 0.119.2 tells it to a client that didn't say it takes
/// compactions, recorded from it. One that was stopped is left under way.
#[test]
fn a_compaction_told_as_a_tool_is_one() {
    let compact = json!({ "claudeCode": { "toolName": "compact" } });
    let call = |id: &str, status: &str| {
        json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": "Compact conversation", "kind": "think", "status": status, "_meta": compact })
    };
    let (begins, over) = (vec![Event::Compacting(true)], vec![Event::Compacting(false)]);
    assert_eq!(
        read_updates(&[
            call("a", "in_progress"),
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a", "status": "in_progress", "_meta": compact }),
            // By its call alone.
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a", "status": "completed" }),
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a", "rawOutput": { "trigger": "manual", "preTokens": 34465, "postTokens": 9168, "durationMs": 5929 }, "_meta": compact }),
            // One whose start wasn't told.
            call("b", "failed"),
        ]),
        [begins.clone(), begins, over.clone(), vec![], over]
    );
    // Another agent's tool is a tool, whatever its name.
    let events = read_updates(&[
        json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "title": "Compact conversation", "kind": "other", "status": "pending" }),
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "completed" }),
    ]);
    assert!(matches!(events[0][..], [Event::Said(Said::ToolCalled { .. })]));
    assert!(matches!(events[1][..], [Event::Said(Said::ToolAnswered { .. })]));
}

#[test]
fn a_tool_takes_the_name_of_what_it_runs_once_it_is_written() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup(folder.path()));
    let reading = acp.read(
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call_update","toolCallId":"t","title":"cargo test"}}}"#,
    );
    assert_eq!(
        reading.events,
        [Event::Said(Said::ToolNamed {
            id: "t".into(),
            name: "cargo test".into()
        })]
    );
}

#[test]
fn what_is_said_during_a_turn_stops_nothing() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup(folder.path()));
    let answered = |acp: &mut acp::Acp, id: u64, result: Value| {
        acp.read(&answer(&json!(id), result).to_string()).events
    };
    let steer = |acp: &mut acp::Acp, said: &str| {
        let lines = acp.steer(format!("<user>{said}</user>"), said.into())?;
        assert_eq!(lines.len(), 1);
        Some(serde_json::from_str::<Value>(&lines[0]).expect("JSON"))
    };
    acp.open();
    answered(
        &mut acp,
        0,
        json!({ "protocolVersion": 1, "_meta": { "steering": { "supported": true } } }),
    );
    answered(&mut acp, 1, json!({ "sessionId": "s1" }));
    // Nothing is under way: it is a message like any other.
    assert_eq!(steer(&mut acp, "Faster."), None);
    acp.prompt("Tidy it".into());
    let line = steer(&mut acp, "Faster.").expect("it takes it");
    assert_eq!(line["method"], "_session/steering");
    assert_eq!(line["params"]["sessionId"], "s1");
    assert_eq!(line["params"]["prompt"][0]["text"], "<user>Faster.</user>");
    assert_eq!(line["params"]["_meta"]["steering"]["idleBehavior"], "promptRequired");
    assert_eq!(answered(&mut acp, 3, json!({ "outcome": "injected" })), []);
    assert!(acp.under_way());
    // Its turn was over, or it couldn't: nothing said is lost.
    steer(&mut acp, "Slower.");
    assert_eq!(
        answered(&mut acp, 4, json!({ "outcome": "promptRequired" })),
        [Event::TooLate("Slower.".into())]
    );
    steer(&mut acp, "Slower.");
    let refused = json!({ "jsonrpc": "2.0", "id": 5, "error": { "code": -32603, "message": "no" } });
    assert_eq!(acp.read(&refused.to_string()).events, [Event::TooLate("Slower.".into())]);

    // One that takes nothing during its turn.
    let mut acp = acp::Acp::new(AgentKind::Gemini, &setup(folder.path()));
    acp.open();
    answered(&mut acp, 0, json!({ "protocolVersion": 1 }));
    answered(&mut acp, 1, json!({ "sessionId": "s1" }));
    acp.prompt("Tidy it".into());
    assert_eq!(steer(&mut acp, "Faster."), None);
}

#[test]
fn what_the_program_says_is_not_the_agent_s_words() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup(folder.path()));
    let opened: Value = serde_json::from_str(&acp.open()[0]).expect("JSON");
    // Without this, it is written among them.
    assert!(opened["params"]["clientCapabilities"]["session"]["notices"].is_object());
    let told = update(json!({ "sessionUpdate": "notice", "severity": "info", "title": "Connected" }));
    assert_eq!(acp.read(&told.to_string()).events, []);
}

/// What keeps a session out of the lists of Claude's own applications.
const APART: &str = "/_meta/claudeCode/options/settings/remoteControlAtStartup";
/// What keeps it from remembering what the user never asked it to.
const NOTES: &str = "/_meta/claudeCode/options/settings/autoMemoryEnabled";

#[test]
fn claude_is_told_of_what_it_noted_before_and_adds_nothing_to_it() {
    let all = tempfile::tempdir().expect("a folder");
    let work = all.path().join("house");
    std::fs::create_dir(&work).expect("made");
    let able = json!({ "protocolVersion": 1, "agentCapabilities": {
        "sessionCapabilities": { "resume": {}, "fork": {}, "systemPrompt": {} }
    } });
    let started = |kind: AgentKind, resumes: Option<&str>, bare: bool| {
        let able = able.clone();
        let mut runner = FakeRunner::new(move |line| {
            if line["method"] == "initialize" { vec![answer(&line["id"], able.clone())] } else { Vec::new() }
        });
        runner.memory = Some(all.path().into());
        let setup = Setup {
            instructions: "Be brief.".into(),
            resumes: resumes.map(|session| String::from(session).into()),
            bare,
            ..setup(&work)
        };
        let (mut session, mut heard) = Session::start(&runner, kind, Path::new("claude"), &setup).expect("started");
        let Ok(Heard::Line(line)) = heard.try_recv() else { panic!("an answer") };
        session.heard(&line);
        runner.written().last().expect("a line")["params"].clone()
    };
    let told = |params: &Value| params["systemPrompt"]["content"][0]["text"].as_str().expect("words").to_string();
    let rules = "/_meta/claudeCode/options/settings/permissions";
    // There is nothing yet.
    let params = started(AgentKind::ClaudeCode, None, false);
    assert_eq!((told(&params).as_str(), params.pointer(rules)), ("Be brief.", None));
    // The folder is named here as the system names it.
    let real = work.canonicalize().expect("there").display().to_string();
    let name: String =
        real.trim_start_matches(r"\\?\").chars().map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' }).collect();
    let memory = all.path().join("projects").join(name).join("memory");
    std::fs::create_dir_all(&memory).expect("made");
    std::fs::write(memory.join("MEMORY.md"), "- [Door](door.md) — how it opens\n").expect("written");
    // A new conversation, and one taken up again.
    for resumes in [None, Some("s7")] {
        let params = started(AgentKind::ClaudeCode, resumes, false);
        let words = told(&params);
        assert!(words.starts_with("Be brief.\n\n") && words.contains("how it opens") && words.contains("/remember"), "{words}");
        assert_eq!(params.pointer(NOTES), Some(&json!(false)));
        let rules = params.pointer(rules).expect("rules");
        assert!(rules["deny"][0].as_str().is_some_and(|rule| rule.starts_with("Edit(//")), "{rules}");
    }
    // One that only writes couldn't read them.
    let params = started(AgentKind::ClaudeCode, None, true);
    assert_eq!((told(&params).as_str(), params.pointer(rules)), ("Be brief.", None));
    // They are Claude's: another agent isn't told.
    let params = started(AgentKind::Codex, None, false);
    assert_eq!((told(&params).as_str(), params.get("_meta")), ("Be brief.", None));
}

#[test]
fn a_conversation_is_taken_up_again() {
    let folder = tempfile::tempdir().expect("a folder");
    let resumes = Setup { resumes: Some(String::from("s7").into()), ..setup(folder.path()) };
    let able = json!({ "protocolVersion": 1, "agentCapabilities": {
        "sessionCapabilities": { "resume": {}, "systemPrompt": {} }
    } });
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &resumes);
    acp.open();
    let asked = acp.read(&answer(&json!(0), able.clone()).to_string()).replies;
    let line: Value = serde_json::from_str(&asked[0]).expect("JSON");
    assert_eq!(line["method"], "session/resume");
    assert_eq!(line["params"]["sessionId"], "s7");
    assert_eq!(line["params"]["systemPrompt"]["mode"], "append");
    assert_eq!(line["params"].pointer(APART), Some(&json!(false)));
    assert_eq!(line["params"].pointer(NOTES), Some(&json!(false)));
    assert!(acp.read(&answer(&json!(1), json!({})).to_string()).events.contains(&Event::Ready));
    let given: Value = serde_json::from_str(&acp.prompt("Go on".into())[0]).expect("JSON");
    assert_eq!(given["params"]["sessionId"], "s7");

    // Gone, a new one is started, as it would have been.
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &resumes);
    acp.open();
    acp.read(&answer(&json!(0), able).to_string());
    let refused = json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32002, "message": "gone" } });
    let reading = acp.read(&refused.to_string());
    assert_eq!(reading.events, []);
    let line: Value = serde_json::from_str(&reading.replies[0]).expect("JSON");
    assert_eq!(line["method"], "session/new");
    assert_eq!(line["params"].get("sessionId"), None);
    assert_eq!(line["params"]["systemPrompt"]["mode"], "append");
    assert_eq!(line["params"].pointer(APART), Some(&json!(false)));
    // Once it is there, the user is told.
    let events = acp.read(&answer(&json!(2), json!({ "sessionId": "s8" })).to_string()).events;
    assert_eq!(events, [Event::Forgot, Event::Ready]);

    // One that can't take any up isn't asked to.
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &resumes);
    acp.open();
    let asked = acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#).replies;
    assert!(asked[0].contains("session/new"));
    let events = acp.read(&answer(&json!(1), json!({ "sessionId": "s8" })).to_string()).events;
    assert_eq!(events, [Event::Forgot, Event::Ready]);
}

#[test]
fn one_that_only_writes_is_given_its_instructions_and_nothing_else() {
    let folder = tempfile::tempdir().expect("a folder");
    let able = json!({ "protocolVersion": 1, "agentCapabilities": { "sessionCapabilities": { "systemPrompt": {} } } });
    let asked = |kind, bare| {
        let mut acp = acp::Acp::new(kind, &Setup { bare, ..setup(folder.path()) });
        acp.open();
        let asked = acp.read(&answer(&json!(0), able.clone()).to_string()).replies;
        serde_json::from_str::<Value>(&asked[0]).expect("JSON")["params"].clone()
    };
    let bare = asked(AgentKind::ClaudeCode, true);
    let options = &bare["_meta"]["claudeCode"]["options"];
    assert_eq!((&options["tools"], &options["strictMcpConfig"]), (&json!([]), &json!(true)));
    assert_eq!(options["env"]["CLAUDE_CODE_DISABLE_CLAUDE_MDS"], "1");
    assert_eq!(bare.pointer(APART), Some(&json!(false)));
    assert_eq!(bare["systemPrompt"]["mode"], "override");
    // The one the user talks to keeps all it has.
    let usual = asked(AgentKind::ClaudeCode, false);
    let options = usual["_meta"]["claudeCode"]["options"].as_object().expect("options");
    assert!(options.len() == 2 && options.contains_key("settings"), "{options:?}");
    // What the user says is read between two tools: none lasts.
    let asides = json!({
        "CLAUDE_CODE_AUTO_BACKGROUND_TIMEOUT_MS": "3000",
        "CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS": "5000",
        "CLAUDE_AUTO_BACKGROUND_TASKS": "1",
    });
    assert_eq!(options["env"], asides);
    assert_eq!(options["settings"].get("hooks"), None);
    // The others know nothing of it.
    assert_eq!(asked(AgentKind::Codex, true).get("_meta"), None);
}

#[test]
fn claude_s_program_is_told_where_to_ask() {
    let folder = tempfile::tempdir().expect("a folder");
    let gate = Gate::open(|_| false).expect("it opens");
    let asked = |kind| {
        let mut acp = acp::Acp::new(kind, &Setup { gate: Some(gate.clone()), ..setup(folder.path()) });
        acp.open();
        let asked = acp.read(&answer(&json!(0), json!({ "protocolVersion": 1 })).to_string()).replies;
        serde_json::from_str::<Value>(&asked[0]).expect("JSON")["params"].clone()
    };
    let claude = asked(AgentKind::ClaudeCode);
    assert_eq!(claude.pointer("/_meta/claudeCode/options/settings/hooks"), Some(&gate.hooks()));
    assert_eq!(asked(AgentKind::Codex).get("_meta"), None);
}

#[test]
fn a_conversation_the_agent_doesn_t_have_is_told_to_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let sessions = |can: Value| json!({ "protocolVersion": 1, "agentCapabilities": { "sessionCapabilities": can } });
    let able = json!({ "resume": {}, "systemPrompt": {} });
    // It never had it, has it no more, or can't take one up.
    for (resumes, can) in [(None, &able), (Some("s7"), &able), (Some("s7"), &json!({ "systemPrompt": {} }))] {
        let setup = Setup {
            resumes: resumes.map(|session| String::from(session).into()),
            before: "They asked for a house.".into(),
            ..setup(folder.path())
        };
        let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup);
        acp.open();
        let mut asked = only(&acp.read(&answer(&json!(0), sessions(can.clone())).to_string()).replies);
        if asked.1 == "session/resume" {
            let refused = json!({ "jsonrpc": "2.0", "id": asked.0, "error": { "code": -32002, "message": "gone" } });
            asked = only(&acp.read(&refused.to_string()).replies);
        }
        assert_eq!(asked.1, "session/new");
        // For the user, it goes on.
        let events = acp.read(&answer(&asked.0, json!({ "sessionId": "s8" })).to_string()).events;
        assert_eq!(events, [Event::Ready]);
        let given = only(&acp.prompt("With a garden".into())).2;
        assert_eq!(given["prompt"][0]["text"], "They asked for a house.");
        assert_eq!(given["prompt"][1]["text"], "With a garden");
        let given = only(&acp.prompt("And a pool".into())).2;
        assert_eq!(given["prompt"].as_array().map(Vec::len), Some(1));
    }
    // One that has it isn't told.
    let setup = Setup { resumes: Some(String::from("s7").into()), before: "They asked for a house.".into(), ..setup(folder.path()) };
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup);
    acp.open();
    let (id, ..) = only(&acp.read(&answer(&json!(0), sessions(able)).to_string()).replies);
    acp.read(&answer(&id, json!({})).to_string());
    assert!(!only(&acp.prompt("With a garden".into())).2.to_string().contains("asked for a house"));
}

#[test]
fn a_conversation_is_deleted_by_an_agent_that_can() {
    let mut acp = long_one();
    assert!(acp.forget("s0".into()).is_empty());
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &Setup::default());
    acp.open();
    let sessions = json!({ "close": {}, "delete": {}, "fork": {}, "resume": {} });
    acp.read(&answer(&json!(0), json!({ "protocolVersion": 1, "agentCapabilities": { "sessionCapabilities": sessions } })).to_string());
    acp.read(&answer(&json!(1), json!({ "sessionId": "s1" })).to_string());
    let (id, method, asked) = only(&acp.forget("s0".into()));
    assert_eq!((method.as_str(), asked), ("session/delete", json!({ "sessionId": "s0" })));
    // It may have none of it: that is as good.
    let refused = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32002, "message": "Session not found: s0" } });
    assert_eq!(acp.read(&refused.to_string()), Reading::default());
    // Never the one going on.
    assert!(acp.forget("s1".into()).is_empty());
    assert_eq!(acp.sessions(), ["s1"]);
    // A copy that comes to nothing leaves nothing.
    said_of(&mut acp, "s1", json!({ "sessionUpdate": "available_commands_update", "availableCommands": [{ "name": "compact", "description": "" }] }));
    remembers(&mut acp, "s1", 200_000);
    let (id, ..) = only(&calm(&mut acp).1);
    let (id, ..) = only(&acp.read(&answer(&id, json!({ "sessionId": "s2" })).to_string()).replies);
    assert_eq!(acp.sessions(), ["s1", "s2"]);
    let (_, method, asked) = only(&acp.read(&answer(&id, json!({ "stopReason": "end_turn" })).to_string()).replies);
    assert_eq!((method.as_str(), asked), ("session/delete", json!({ "sessionId": "s2" })));
}

/// As Claude's adapter 0.119.2 tells it, a few seconds after the first message.
#[test]
fn the_title_the_agent_gives_is_told() {
    let mut acp = long_one();
    let titled = |title: Value| json!({ "sessionUpdate": "session_info_update", "title": title, "updatedAt": "2026-12-23T10:00:00Z" });
    assert_eq!(said_of(&mut acp, "s1", titled(json!("Une maison pour août"))).events, [Event::Titled("Une maison pour août".into())]);
    assert_eq!(said_of(&mut acp, "s1", titled(Value::Null)).events, []);
    // That of a copy is of nobody's.
    assert_eq!(said_of(&mut acp, "s2", titled(json!("Another"))).events, []);
}

/// As Claude's adapter 0.119.2 answers once Claude's own program died.
#[test]
fn a_conversation_the_agent_lost_is_told_from_an_answer_that_failed() {
    let mut acp = long_one();
    let refused = |acp: &mut acp::Acp, code: i64, why: &str| {
        let (id, ..) = only(&acp.prompt("Hello".into()));
        let error = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": why } });
        acp.read(&error.to_string()).events
    };
    for (code, why) in [
        (-32603, "The Claude Agent process exited unexpectedly. Please start a new session."),
        (-32603, "The Claude Agent session has ended. Please start a new session."),
        (-32002, "Session not found: s1"),
    ] {
        assert_eq!(refused(&mut acp, code, why), [Event::Lost], "{why}");
    }
    let failed = refused(&mut acp, -32603, "Internal error");
    assert!(matches!(failed[..], [Event::Said(Said::Ended { failed: true, .. })]), "{failed:?}");
}

/// A long conversation with Claude's adapter 0.119.2, as it answers a copy
/// and its `/compact`: recorded from it.
fn long_one() -> acp::Acp {
    let mut acp = acp::Acp::new(
        AgentKind::ClaudeCode,
        &Setup {
            instructions: "Your words are spoken aloud.".into(),
            ..Setup::default()
        },
    );
    acp.open();
    let sessions = json!({ "close": {}, "fork": {}, "resume": {}, "systemPrompt": {} });
    acp.read(&answer(&json!(0), json!({ "protocolVersion": 1, "agentCapabilities": { "sessionCapabilities": sessions } })).to_string());
    acp.read(&answer(&json!(1), json!({ "sessionId": "s1", "configOptions": [effort("low")] })).to_string());
    said_of(&mut acp, "s1", json!({ "sessionUpdate": "available_commands_update", "availableCommands": [{ "name": "compact", "description": "" }] }));
    acp
}

fn effort(level: &str) -> Value {
    let levels = [json!({ "value": "low", "name": "Low" }), json!({ "value": "xhigh", "name": "Extra" })];
    json!({ "type": "select", "id": "effort", "name": "Effort", "category": "thought_level", "currentValue": level, "options": levels })
}

fn said_of(acp: &mut acp::Acp, session: &str, update: Value) -> Reading {
    acp.read(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": session, "update": update } }).to_string())
}

fn remembers(acp: &mut acp::Acp, session: &str, used: u64) -> Reading {
    said_of(acp, session, json!({ "sessionUpdate": "usage_update", "used": used, "size": 1_000_000 }))
}

fn writes(acp: &mut acp::Acp, session: &str, text: &str) -> Reading {
    said_of(acp, session, json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }))
}

/// The only line in `lines`, its id, and what it asks.
fn only(lines: &[String]) -> (Value, String, Value) {
    let [line] = lines else {
        panic!("one line: {lines:?}");
    };
    let line: Value = serde_json::from_str(line).expect("JSON");
    (line["id"].clone(), line["method"].as_str().unwrap_or_default().into(), line["params"].clone())
}

/// What `acp` does of its long conversation, once nobody has said anything for a
/// moment.
fn calm(acp: &mut acp::Acp) -> (bool, Vec<String>) {
    acp.tidy_at(false, SystemTime::now() + Duration::from_secs(31))
}

/// The end of a turn, as Claude tells how much it remembers then.
fn told_over(acp: &mut acp::Acp, used: u64, of: &str) -> Reading {
    said_of(
        acp,
        "s1",
        json!({
            "sessionUpdate": "usage_update", "used": used, "size": 1_000_000,
            "cost": { "amount": used, "currency": "USD" }, "_meta": { "_claude/origin": { "kind": of } },
        }),
    )
}

/// A command that `acp` runs, and lets go on by itself.
fn left_behind(acp: &mut acp::Acp) {
    said_of(acp, "s1", json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "cargo build", "kind": "execute", "status": "pending" }));
    let came = json!({ "claudeCode": { "toolResponse": { "stdout": "", "backgroundTaskId": "b1" } } });
    said_of(acp, "s1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "_meta": came }));
    said_of(acp, "s1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "rawOutput": "Moved to the background" }));
}

fn chunk(message: &str, text: &str) -> Value {
    json!({ "sessionUpdate": "agent_message_chunk", "messageId": message, "content": { "type": "text", "text": text } })
}

#[test]
fn what_it_says_once_a_command_it_left_is_over_is_a_turn_of_its_own() {
    let mut acp = long_one();
    remembers(&mut acp, "s1", 190_000);
    let (first, ..) = only(&acp.prompt("Build it".into()));
    left_behind(&mut acp);
    writes(&mut acp, "s1", "It goes on, I'll tell you.");
    told_over(&mut acp, 190_400, "human");
    acp.read(&answer(&first, json!({ "stopReason": "end_turn" })).to_string());
    // Its commands end with the session: no copy takes its place.
    assert!(acp.is_busy_behind());
    assert_eq!(calm(&mut acp), (false, vec![]));

    let events = said_of(&mut acp, "s1", chunk("m2", "It is built")).events;
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], Event::ByItself);
    assert_eq!(said_of(&mut acp, "s1", chunk("m2", ".")).events.len(), 1);
    assert_eq!(calm(&mut acp), (false, vec![]));
    // Its last request begins, then all of it is over.
    assert_eq!(remembers(&mut acp, "s1", 190_600).events, []);
    let over = told_over(&mut acp, 190_600, "task-notification").events;
    assert_eq!(over, [Event::Said(Said::Ended { failed: false, text: String::new(), cost_usd: None })]);
    assert!(!acp.is_busy_behind());
    assert_eq!(only(&calm(&mut acp).1).1, "session/fork");
}

#[test]
fn what_is_asked_while_it_goes_on_by_itself_is_a_message_like_any_other() {
    let mut acp = long_one();
    asks(&mut acp, "Build it", 30_000);
    // It uses a tool: it is told, and nothing is stopped.
    let tool = json!({ "sessionUpdate": "tool_call", "toolCallId": "t2", "title": "Read", "kind": "read", "status": "pending" });
    assert_eq!(said_of(&mut acp, "s1", tool).events[0], Event::ByItself);
    let (asked, method, _) = only(&acp.steer("<user>What time is it?</user>".into(), "What time is it?".into()).expect("it is told"));
    assert_eq!(method, "session/prompt");
    // All that comes is of that message, until its own end.
    assert_eq!(said_of(&mut acp, "s1", chunk("m2", "It's noon.")).events.len(), 1);
    assert_eq!(told_over(&mut acp, 30_500, "task-notification").events, []);
    assert_eq!(acp.read(&answer(&asked, json!({ "stopReason": "end_turn" })).to_string()).events.len(), 1);

    // It only talks: it is cut off, and what it still says is let go of.
    assert_eq!(said_of(&mut acp, "s1", chunk("m3", "It is built")).events[0], Event::ByItself);
    acp.interrupt();
    acp.prompt("Never mind".into());
    assert_eq!(said_of(&mut acp, "s1", chunk("m3", " and all")), Reading::default());
    assert_eq!(said_of(&mut acp, "s1", chunk("m4", "All right.")).events.len(), 1);
}

#[test]
fn one_it_sent_works_and_the_agent_is_still_asked_nothing() {
    let mut acp = long_one();
    asks(&mut acp, "Look for it", 30_000);
    let of = json!({ "claudeCode": { "toolName": "Read", "parentToolUseId": "t1" } });
    let events = said_of(&mut acp, "s1", json!({ "sessionUpdate": "tool_call", "toolCallId": "t9", "title": "Read", "kind": "read", "status": "pending", "_meta": of })).events;
    assert!(!events.contains(&Event::ByItself));
}

#[test]
fn how_long_it_gives_no_sign_for_is_known_until_it_does() {
    let soon = || Instant::now() + Duration::from_secs(20);
    let is_long = |acp: &acp::Acp| acp.quiet(soon()).is_some_and(|quiet| quiet >= Duration::from_secs(19));
    let mut acp = long_one();
    asks(&mut acp, "Hello", 30_000);
    assert_eq!(acp.quiet(soon()), None);
    let (id, ..) = only(&acp.prompt("What time is it?".into()));
    assert!(is_long(&acp));
    // Told again as it was, it is of what was stopped before.
    remembers(&mut acp, "s1", 30_000);
    assert!(is_long(&acp));
    remembers(&mut acp, "s1", 30_200);
    assert_eq!(acp.quiet(soon()), None);
    // A command takes what it takes, then it has to go on.
    said_of(&mut acp, "s1", json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "date", "kind": "execute", "status": "pending" }));
    assert_eq!(acp.quiet(soon()), None);
    said_of(&mut acp, "s1", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed" }));
    assert!(is_long(&acp));
    writes(&mut acp, "s1", "Noon.");
    acp.read(&answer(&id, json!({ "stopReason": "end_turn" })).to_string());
    assert_eq!(acp.quiet(soon()), None);

    // Cut off before any sign, it owes one all the same: the next counts for
    // both. Nobody waits in between.
    let (id, ..) = only(&acp.prompt("And in Rome?".into()));
    acp.interrupt();
    acp.read(&answer(&id, json!({ "stopReason": "cancelled" })).to_string());
    assert_eq!(acp.quiet(soon()), None);
    acp.prompt("In Rome".into());
    assert!(is_long(&acp));

    // One that says nothing while it thinks isn't taken for gone.
    let mut other = acp::Acp::new(AgentKind::Codex, &Setup::default());
    other.open();
    other.read(&answer(&json!(0), json!({ "protocolVersion": 1 })).to_string());
    other.read(&answer(&json!(1), json!({ "sessionId": "s1" })).to_string());
    other.prompt("Hello".into());
    assert_eq!(other.quiet(soon()), None);
}

#[test]
fn a_long_conversation_goes_on_in_a_copy_made_shorter_meanwhile() {
    let mut acp = long_one();
    remembers(&mut acp, "s1", 99_000);
    assert_eq!(calm(&mut acp), (false, vec![]));
    remembers(&mut acp, "s1", 181_000);
    // Not while the user is about to ask something, or the agent answers.
    assert_eq!(acp.tidy(true), (false, vec![]));
    let (first, ..) = only(&acp.prompt("Hello".into()));
    assert_eq!(calm(&mut acp), (false, vec![]));
    writes(&mut acp, "s1", "Hello. Shall I read your mail?");
    acp.read(&answer(&first, json!({ "stopReason": "end_turn" })).to_string());
    let (over, lines) = calm(&mut acp);
    let (id, method, asked) = only(&lines);
    assert!(!over);
    assert_eq!((method.as_str(), &asked["sessionId"]), ("session/fork", &json!("s1")));
    // It is told how to behave as the first one was.
    assert_eq!(asked["systemPrompt"]["content"][0]["text"], json!("Your words are spoken aloud."));
    assert_eq!(asked.pointer(APART), Some(&json!(false)));
    assert_eq!(asked["_meta"]["claudeCode"]["options"]["env"]["CLAUDE_CODE_TRANSCRIPT_LOCAL_GC"], "1");
    // One is enough.
    assert_eq!(calm(&mut acp), (false, vec![]));

    // It thinks as hard as the first one, which it doesn't when copied.
    let reading = acp.read(&answer(&id, json!({ "sessionId": "s2", "configOptions": [effort("xhigh")] })).to_string());
    assert!(reading.events.is_empty());
    let (id, method, asked) = only(&reading.replies);
    assert_eq!(method, "session/set_config_option");
    assert_eq!(asked, json!({ "sessionId": "s2", "configId": "effort", "value": "low" }));
    let reading = acp.read(&answer(&id, json!({ "configOptions": [effort("low")] })).to_string());
    assert!(reading.events.is_empty());
    let (shortens, method, asked) = only(&reading.replies);
    assert_eq!(method, "session/prompt");
    assert_eq!(asked, json!({ "sessionId": "s2", "prompt": [{ "type": "text", "text": "/compact" }] }));

    // The user waits for nothing: the first one answers, and nothing is said
    // of the copy.
    assert!(!acp.under_way());
    let compacts = |status: &str| json!({ "sessionUpdate": "compaction_update", "compactionId": "c", "status": status });
    assert_eq!(said_of(&mut acp, "s2", compacts("in_progress")), Reading::default());
    let (second, _, asked) = only(&acp.prompt(Message {
        text: "<screen>…</screen>\n<user>What time is it?</user>".into(),
        said: "What time is it?".into(),
        picture: None,
    }));
    assert_eq!(asked["sessionId"], json!("s1"));
    assert_eq!(writes(&mut acp, "s1", "It's noon.").events.len(), 1);
    assert_eq!(writes(&mut acp, "s2", "Compacted."), Reading::default());
    remembers(&mut acp, "s1", 184_000);
    remembers(&mut acp, "s2", 9_000);
    said_of(&mut acp, "s2", compacts("completed"));
    assert_eq!(acp.read(&answer(&shortens, json!({ "stopReason": "end_turn" })).to_string()), Reading::default());
    // Ready, it waits for the answer to be whole.
    assert_eq!(calm(&mut acp), (false, vec![]));
    acp.read(&answer(&second, json!({ "stopReason": "end_turn" })).to_string());

    // It goes on there, even as the user begins to speak, and the first one
    // is let go of.
    let (over, lines) = acp.tidy(true);
    let (closes, method, asked) = only(&lines);
    assert!(over);
    assert_eq!((method.as_str(), &asked["sessionId"]), ("session/close", &json!("s1")));
    acp.read(&answer(&closes, json!({})).to_string());
    // What was said since is told with the next message, once.
    let (third, _, asked) = only(&acp.prompt("And in Rome?".into()));
    assert_eq!(asked["sessionId"], json!("s2"));
    let since = asked["prompt"][0]["text"].as_str().expect("words");
    // And what was said just before, that the summary may leave out.
    assert!(since.contains("The user: Hello\nYou: Hello. Shall I read your mail?\nThe user: What time is it?\nYou: It's noon.") && !since.contains("screen>"));
    assert_eq!(asked["prompt"][1]["text"], json!("And in Rome?"));
    assert_eq!(writes(&mut acp, "s2", "The same.").events.len(), 1);
    assert_eq!(writes(&mut acp, "s1", "Late."), Reading::default());
    acp.read(&answer(&third, json!({ "stopReason": "end_turn" })).to_string());
    let (_, _, asked) = only(&acp.prompt("Thanks".into()));
    assert_eq!(asked["prompt"].as_array().map(Vec::len), Some(1));
    assert_eq!(calm(&mut acp), (false, vec![]));
}

#[test]
fn a_copy_that_comes_to_nothing_changes_nothing() {
    // The agent can't make one, or makes one that isn't shorter.
    for made in [false, true] {
        let mut acp = long_one();
        remembers(&mut acp, "s1", 200_000);
        let (id, ..) = only(&calm(&mut acp).1);
        let lines = if made {
            let copied = answer(&id, json!({ "sessionId": "s2", "configOptions": [effort("low")] }));
            let (id, ..) = only(&acp.read(&copied.to_string()).replies);
            acp.read(&answer(&id, json!({ "stopReason": "end_turn" })).to_string())
        } else {
            let error = json!({ "code": -32603, "message": "Internal error" });
            acp.read(&json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string())
        };
        assert!(lines.events.is_empty());
        assert_eq!(lines.replies.len(), usize::from(made), "it is let go of");
        // Not again at once.
        assert_eq!(calm(&mut acp), (false, vec![]));
        let (_, _, asked) = only(&acp.prompt("Hello".into()));
        assert_eq!(asked["sessionId"], json!("s1"));
        acp.interrupt();
        remembers(&mut acp, "s1", 259_000);
        assert_eq!(calm(&mut acp), (false, vec![]));
    }
    // The first one is shortened after all.
    let mut acp = long_one();
    remembers(&mut acp, "s1", 200_000);
    let (id, ..) = only(&calm(&mut acp).1);
    let begins = said_of(&mut acp, "s1", json!({ "sessionUpdate": "compaction_update", "compactionId": "c", "status": "in_progress" }));
    assert_eq!(begins.events, [Event::Compacting(true)]);
    let reading = acp.read(&answer(&id, json!({ "sessionId": "s2" })).to_string());
    assert_eq!(only(&reading.replies).2, json!({ "sessionId": "s2" }));
}

/// Gives `acp`, that remembers `used` tokens, a message, and its answer.
fn asks(acp: &mut acp::Acp, said: &str, used: u64) {
    let session = acp.past().map_or("s1".into(), |past| past.session);
    let (id, ..) = only(&acp.prompt(said.into()));
    remembers(acp, &session, used);
    writes(acp, &session, "All right.");
    acp.read(&answer(&id, json!({ "stopReason": "end_turn" })).to_string());
}

fn minutes(count: u64) -> Duration {
    Duration::from_secs(60 * count)
}

#[test]
fn one_the_user_left_is_made_shorter_before_it_must_be_read_again() {
    let mut acp = long_one();
    asks(&mut acp, "Hello", 35_000);
    // Its instructions are most of it: there is nothing to make shorter.
    assert!(!acp.awaits());
    asks(&mut acp, "Read my mail", 60_000);
    assert!(acp.awaits());
    let left = SystemTime::now();
    assert_eq!(acp.tidy(false), (false, vec![]));
    assert_eq!(acp.tidy_at(false, left + minutes(49)), (false, vec![]));
    // They came back just then: it is for the next pause.
    assert_eq!(acp.tidy_at(true, left + minutes(51)), (false, vec![]));
    let (_, method, asked) = only(&acp.tidy_at(false, left + minutes(51)).1);
    assert_eq!((method.as_str(), &asked["sessionId"]), ("session/fork", &json!("s1")));
    assert!(!acp.awaits());
}

#[test]
fn one_taken_up_again_is_known_to_be_long() {
    let mut acp = long_one();
    assert_eq!(acp.past(), None);
    asks(&mut acp, "Hello", 35_000);
    asks(&mut acp, "Read my mail", 90_000);
    let kept = serde_json::to_string(&acp.past().expect("a conversation")).expect("written");
    // Nothing that was said is written with it.
    assert!(!kept.contains("mail") && !kept.contains("All right"), "{kept}");
    // Started again by another program, which says nothing of its size.
    let taken_up = |past: Past, behaves: &str| {
        let mut acp = acp::Acp::new(
            AgentKind::ClaudeCode,
            &Setup { instructions: behaves.into(), resumes: Some(past), ..Setup::default() },
        );
        acp.open();
        let sessions = json!({ "close": {}, "fork": {}, "resume": {}, "systemPrompt": {} });
        acp.read(&answer(&json!(0), json!({ "protocolVersion": 1, "agentCapabilities": { "sessionCapabilities": sessions } })).to_string());
        acp.read(&answer(&json!(1), json!({ "configOptions": [effort("low")] })).to_string());
        said_of(&mut acp, "s1", json!({ "sessionUpdate": "available_commands_update", "availableCommands": [{ "name": "compact", "description": "" }] }));
        acp
    };
    let past: Past = serde_json::from_str(&kept).expect("read");
    let mut again = taken_up(past.clone(), "Your words are spoken aloud.");
    // The user was gone for a moment, then for the night.
    assert_eq!(again.tidy(false), (false, vec![]));
    let (_, method, _) = only(&again.tidy_at(false, SystemTime::now() + minutes(480)).1);
    assert_eq!(method, "session/fork");
    // It is told how to behave only if that changed: it keeps what it was
    // started with.
    let first = |acp: &mut acp::Acp| only(&acp.prompt("Go on".into())).2["prompt"][0]["text"].clone();
    assert_eq!(first(&mut taken_up(past.clone(), "Your words are spoken aloud.")), "Go on");
    let mut changed = taken_up(past, "Your words are read.");
    let told = first(&mut changed);
    assert!(told.as_str().is_some_and(|told| told.ends_with("before:\nYour words are read.")), "{told}");
    // And again each time: what it was started with stays.
    writes(&mut changed, "s1", "All right.");
    let past = changed.past().expect("a conversation");
    assert!(first(&mut taken_up(past, "Your words are read.")).as_str().is_some_and(|told| told != "Go on"));
}

#[test]
fn an_agent_that_can_t_copy_is_let_be() {
    let mut acp = acp::Acp::new(AgentKind::Gemini, &Setup::default());
    acp.open();
    acp.read(&answer(&json!(0), json!({ "protocolVersion": 1 })).to_string());
    acp.read(&answer(&json!(1), json!({ "sessionId": "s1" })).to_string());
    remembers(&mut acp, "s1", 900_000);
    assert_eq!(calm(&mut acp), (false, vec![]));
}

#[test]
fn a_question_that_crosses_a_stop_is_answered() {
    let mut acp = long_one();
    let asks = |acp: &mut acp::Acp, id: u64| {
        acp.read(&json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
            "sessionId": "s1",
            "toolCall": { "toolCallId": "c1", "title": "Write", "rawInput": {} },
            "options": [{ "optionId": "once", "name": "Allow", "kind": "allow_once" }],
        } }).to_string())
    };
    acp.prompt("Write it.".into());
    acp.interrupt();
    let reading = asks(&mut acp, 7);
    assert_eq!(reading.events, []);
    let line: Value = serde_json::from_str(&reading.replies[0]).expect("JSON");
    assert_eq!((&line["id"], &line["result"]["outcome"]["outcome"]), (&json!(7), &json!("cancelled")));
    // The next turn's are the user's to answer.
    acp.prompt("Write it after all.".into());
    assert!(matches!(asks(&mut acp, 8).events[..], [Event::Asked(..)]));
}

/// As Claude's adapter 0.119.2 answers a message then.
#[test]
fn a_limit_that_is_reached_is_told_as_one() {
    let mut acp = long_one();
    let mut why = |code: i64, message: &str| {
        let (id, ..) = only(&acp.prompt("Hello".into()));
        let error = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } });
        match acp.read(&error.to_string()).events.as_slice() {
            [Event::Said(Said::Ended { failed: true, text, .. })] => text.clone(),
            events => panic!("{events:?}"),
        }
    };
    let hit = "You've hit your session limit · resets 3pm";
    assert_eq!(why(-32003, hit), format!("Claude reached your usage limit: {hit}"));
    assert_eq!(why(-32603, &format!("Internal error: {hit}")), format!("Claude reached your usage limit: {hit}"));
    assert_eq!(why(-32003, "Quota exceeded"), "Claude reached your usage limit.");
    assert_eq!(why(-32603, "Internal error: fetch failed"), "Claude couldn't answer: fetch failed");
}

/// One that `acp` sent, which is now `state`.
fn sent_is(acp: &mut acp::Acp, of: &str, session: &str, state: Value) -> Vec<Event> {
    let update = json!({ "sessionUpdate": "subagent_update", "sessionId": session, "title": "Write a story", "state": state });
    said_of(acp, of, update).events
}

fn asks_for(acp: &mut acp::Acp, session: &str, id: u64) -> Reading {
    let params = json!({
        "sessionId": session,
        "toolCall": { "toolCallId": format!("t{id}"), "title": "Write b.txt" },
        "options": [{ "optionId": "y", "kind": "allow_once" }, { "optionId": "n", "kind": "reject_once" }],
    });
    acp.read(&json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": params }).to_string())
}

#[test]
fn one_it_sent_goes_on_after_the_turn_and_after_a_stop() {
    let mut acp = long_one();
    remembers(&mut acp, "s1", 30_000);
    let (first, ..) = only(&acp.prompt("Have a story written".into()));
    let events = sent_is(&mut acp, "s1", "a1", json!({ "state": "running" }));
    assert!(matches!(&events[..], [Event::Said(Said::ToolCalled { id, name, .. })] if id == "a1" && name == "Write a story"));
    assert_eq!(sent_is(&mut acp, "s1", "a1", json!({ "state": "requires_action" })), []);
    // It says something else: it doesn't wait for it.
    let events = said_of(&mut acp, "s1", chunk("m1", "I'll tell you.")).events;
    assert!(matches!(&events[..], [Event::Said(Said::ToolAnswered { failed: false, .. }), Event::Said(Said::Text { .. })]));
    told_over(&mut acp, 30_400, "human");
    acp.read(&answer(&first, json!({ "stopReason": "end_turn" })).to_string());
    assert!(acp.is_busy_behind() && acp.left_behind());

    // What it asks outlives what the user stops meanwhile.
    acp.prompt("What time is it?".into());
    assert!(!acp.left_behind(), "it isn't of this one");
    let asked = asks_for(&mut acp, "a1", 70);
    let [Event::AskedBehind(question, ask)] = &asked.events[..] else { panic!("{asked:?}") };
    assert_eq!(ask.tool, "Write b.txt");
    assert!(acp.interrupt().iter().all(|line| !line.contains("outcome")));
    assert!(acp.waits_for(question));
    let late = asks_for(&mut acp, "a1", 71);
    assert!(matches!(&late.events[..], [Event::AskedBehind(..)]), "{late:?}");
    let answered = acp.answer(question, Answer::Allow);
    assert!(answered.len() == 1 && answered[0].contains("\"y\""), "{answered:?}");
    assert_eq!(acp.answer(question, Answer::Allow), Vec::<String>::new());

    // Nobody waits for the other answer once it is done.
    assert_eq!(sent_is(&mut acp, "s1", "a1", json!({ "state": "idle", "stopReason": "end_turn" })), []);
    let [Event::AskedBehind(question, _)] = &late.events[..] else { panic!("{late:?}") };
    assert!(!acp.waits_for(question) && !acp.is_busy_behind());
    // One that nobody sent has nothing to ask.
    assert_eq!(asks_for(&mut acp, "a1", 72).events, []);
}

#[test]
fn one_it_waits_for_is_a_tool_like_any_other() {
    let mut acp = long_one();
    acp.prompt("Have a story written".into());
    sent_is(&mut acp, "s1", "a1", json!({ "state": "running" }));
    // It sent one as well.
    assert_eq!(sent_is(&mut acp, "a1", "a2", json!({ "state": "running" })), []);
    assert!(matches!(&asks_for(&mut acp, "a2", 70).events[..], [Event::AskedBehind(..)]));
    let events = sent_is(&mut acp, "s1", "a1", json!({ "state": "idle", "stopReason": "error" }));
    assert!(matches!(&events[..], [Event::Said(Said::ToolAnswered { failed: true, .. })]), "{events:?}");
    assert!(acp.is_busy_behind());
    sent_is(&mut acp, "a1", "a2", json!({ "state": "unknown" }));
}

#[test]
fn two_messages_in_a_row_are_two_paragraphs() {
    let mut acp = long_one();
    let text = |events: Vec<Event>| match &events[..] {
        [Event::Said(Said::Text { text, .. })] => text.clone(),
        other => panic!("{other:?}"),
    };
    acp.prompt("Have a story written".into());
    assert_eq!(text(said_of(&mut acp, "s1", chunk("m1", "It is being ")).events), "It is being ");
    assert_eq!(text(said_of(&mut acp, "s1", chunk("m1", "written.")).events), "written.");
    // They said something meanwhile.
    assert_eq!(text(said_of(&mut acp, "s1", chunk("m2", "Ro")).events), "\n\nRo");
    assert_eq!(text(said_of(&mut acp, "s1", chunk("m2", "me.")).events), "me.");
    acp.prompt("And of Spain?".into());
    assert_eq!(text(said_of(&mut acp, "s1", chunk("m3", "Madrid.")).events), "Madrid.");
}
