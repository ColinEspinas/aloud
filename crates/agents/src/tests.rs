//! The seam, tried against fake agents: each answers the lines the chat
//! writes as the real one does, with lines recorded from it where one could
//! be run without signing in.

use super::*;
use serde_json::json;
use std::{cell::RefCell, ffi::OsString, rc::Rc};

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
}

impl FakeRunner {
    fn new(answers: impl FnMut(&Value) -> Vec<Value> + 'static) -> Self {
        Self {
            wire: Rc::default(),
            answers: Rc::new(RefCell::new(Box::new(answers))),
            launched: RefCell::default(),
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

#[test]
fn a_conversation_is_taken_up_again() {
    let folder = tempfile::tempdir().expect("a folder");
    let resumes = Setup { resumes: Some("s7".into()), ..setup(folder.path()) };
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

    // One that can't take any up isn't asked to.
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &resumes);
    acp.open();
    let asked = acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#).replies;
    assert!(asked[0].contains("session/new"));
}
