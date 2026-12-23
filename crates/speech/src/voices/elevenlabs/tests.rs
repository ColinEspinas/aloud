//! The voice, tried against a socket on this computer that answers as the
//! documentation of ElevenLabs says theirs does.

use super::*;
use std::net::TcpListener;
use tungstenite::handshake::server::{Request, Response};

/// What the server was sent.
type Sent = Receiver<Value>;

/// A server that says a sound for each piece, and the end of a context
/// once it is closed.
fn server() -> (Place, Receiver<(String, String)>, Sent) {
    server_leaving_at(None)
}

/// The same, whose first connection is gone once it is told of the turn
/// `leaves`.
fn server_leaving_at(leaves: Option<u64>) -> (Place, Receiver<(String, String)>, Sent) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");
    let (opened, opens) = channel();
    let (sent, receives) = channel();
    std::thread::spawn(move || {
        let mut leaves = leaves.map(context);
        for stream in listener.incoming().flatten() {
            let opened = opened.clone();
            let mut socket =
                tungstenite::accept_hdr(stream, |request: &Request, response: Response| {
                    let key = request.headers()["xi-api-key"].to_str().unwrap_or_default();
                    let _ = opened.send((request.uri().to_string(), key.to_string()));
                    Ok(response)
                })
                .expect("a socket");
            while let Ok(message) = socket.read() {
                let Ok(text) = message.to_text() else { continue };
                let Ok(message) = serde_json::from_str::<Value>(text) else {
                    continue;
                };
                let _ = sent.send(message.clone());
                let context = message["context_id"].clone();
                if leaves.as_deref() == context.as_str() {
                    leaves = None;
                    break;
                }
                let answer = if message["close_context"] == true {
                    json!({ "isFinal": true, "contextId": context })
                } else if message["flush"] == true {
                    let sound = STANDARD.encode([0x00, 0x40, 0x00, 0xc0]);
                    json!({ "audio": sound, "contextId": context, "alignment": null })
                } else {
                    continue;
                };
                if socket.send(Message::text(answer.to_string())).is_err() {
                    break;
                }
            }
        }
    });
    let place = Place {
        socket: format!("ws://{address}"),
        web: format!("http://{address}"),
    };
    (place, opens, receives)
}

fn manner() -> Manner {
    Manner {
        elevenlabs_voice: "abc123".into(),
        language: crate::Language::French,
        speed: 3.0,
        ..Default::default()
    }
}

const SOON: Duration = Duration::from_secs(5);

fn started(place: Place, key: &str) -> (Sender<Say>, Receiver<Spoken>, Floor) {
    let (spoken, hears) = channel();
    let floor = Floor::default();
    let voice = start(place, key.into(), floor.clone(), move |said| {
        let _ = spoken.send(said);
    })
    .expect("a thread");
    voice.send(Say::Manner(manner())).expect("told");
    (voice, hears, floor)
}

#[test]
fn a_turn_is_said_a_piece_at_a_time_on_one_connection() {
    let (place, opens, sent) = server();
    let (voice, hears, _) = started(place, "secret");
    voice.send(Say::Soon).expect("told");
    let (address, key) = opens.recv_timeout(SOON).expect("opened ahead");
    assert_eq!(key, "secret");
    assert!(!address.contains("secret"));
    assert!(address.starts_with("/v1/text-to-speech/abc123/multi-stream-input?"));
    for asked in ["model_id=eleven_flash_v2_5", "output_format=pcm_24000", "language_code=fr"] {
        assert!(address.contains(asked), "{address}");
    }
    for turn in [1, 2] {
        for text in ["Bonjour,", "ça marche."] {
            let text = text.to_string();
            voice.send(Say::Piece { turn, text }).expect("told");
        }
        voice.send(Say::End { turn }).expect("told");
        for _ in 0..2 {
            assert_eq!(
                hears.recv_timeout(SOON).expect("sound"),
                Spoken::Sound {
                    turn,
                    rate: 24_000,
                    samples: vec![0.5, -0.5]
                }
            );
        }
        assert_eq!(hears.recv_timeout(SOON), Ok(Spoken::Done { turn }));
        // The computer's own voice can rest.
        assert_eq!(hears.recv_timeout(SOON), Ok(Spoken::Works(true)));
    }
    // One connection said both.
    assert!(opens.try_recv().is_err());
    let first = sent.recv_timeout(SOON).expect("sent");
    assert_eq!(first["text"], " ");
    // Kept to what ElevenLabs takes.
    assert_eq!(first["voice_settings"]["speed"], json!(1.2_f32));
    let second = sent.recv_timeout(SOON).expect("sent");
    assert_eq!(second["text"], "Bonjour, ");
}

#[test]
fn a_turn_that_is_cut_is_closed_and_not_heard() {
    let (place, _opens, sent) = server();
    let (voice, hears, floor) = started(place, "secret");
    let piece = |turn, text: &str| Say::Piece {
        turn,
        text: text.into(),
    };
    voice.send(piece(1, "A long story.")).expect("told");
    assert!(matches!(
        hears.recv_timeout(SOON),
        Ok(Spoken::Sound { turn: 1, .. })
    ));
    floor.give(2);
    voice.send(piece(1, "That goes on.")).expect("told");
    voice.send(piece(2, "Yes?")).expect("told");
    assert!(matches!(
        hears.recv_timeout(SOON),
        Ok(Spoken::Sound { turn: 2, .. })
    ));
    let sent: Vec<Value> = std::iter::from_fn(|| sent.recv_timeout(SOON / 10).ok()).collect();
    assert!(sent.contains(&json!({ "context_id": "turn-1", "close_context": true })));
    assert!(!sent.iter().any(|message| message["text"] == "That goes on. "));
}

#[test]
fn a_turn_is_not_lost_when_the_connection_left_alone_is_gone() {
    let (place, opens, _sent) = server_leaving_at(Some(2));
    let (voice, hears, _) = started(place, "secret");
    for turn in [1, 2] {
        let text = "Bonjour.".to_string();
        voice.send(Say::Piece { turn, text }).expect("told");
        voice.send(Say::End { turn }).expect("told");
        if turn == 2 {
            // Another is to be ready, until it is known that it isn't needed.
            assert_eq!(hears.recv_timeout(SOON), Ok(Spoken::Works(false)));
        }
        assert!(matches!(
            hears.recv_timeout(SOON),
            Ok(Spoken::Sound { turn: said, .. }) if said == turn
        ));
        assert_eq!(hears.recv_timeout(SOON), Ok(Spoken::Done { turn }));
        assert_eq!(hears.recv_timeout(SOON), Ok(Spoken::Works(true)));
    }
    assert_eq!(opens.try_iter().count(), 2);
}

#[test]
fn a_voice_that_cannot_speak_says_why_once() {
    let nowhere = Place {
        socket: "ws://127.0.0.1:9".into(),
        web: "http://127.0.0.1:9".into(),
    };
    for (key, why) in [("", Failure::Key), ("secret", Failure::Unreachable)] {
        let (voice, hears, _) = started(nowhere.clone(), key);
        for text in ["One.", "Two."] {
            let text = text.to_string();
            voice.send(Say::Piece { turn: 1, text }).expect("told");
        }
        voice.send(Say::End { turn: 1 }).expect("told");
        assert_eq!(
            hears.recv_timeout(SOON),
            Ok(Spoken::Failed { turn: 1, why })
        );
        assert!(hears.recv_timeout(Duration::from_millis(200)).is_err());
    }
}

#[test]
fn a_refusal_is_read() {
    let body = |code: &str| {
        json!({ "detail": { "type": "x", "code": code, "message": "No." } }).to_string()
    };
    assert_eq!(failure(401, None), Failure::Key);
    assert_eq!(
        failure(0, Some(body("invalid_api_key").as_bytes())),
        Failure::Key
    );
    assert_eq!(
        failure(402, Some(body("insufficient_credits").as_bytes())),
        Failure::Credits
    );
    assert_eq!(
        failure(429, Some(body("concurrent_limit_exceeded").as_bytes())),
        Failure::Other("No.".into())
    );
}
