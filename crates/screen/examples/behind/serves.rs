//! Gives browsers the page they are tried on, and writes down what happens
//! to it. It is heard on this computer only.

use std::{
    fs::File,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const PAGE: &str = include_str!("page.html");

fn answer(stream: &mut TcpStream, kind: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
}

fn serve(mut stream: TcpStream, book: &Mutex<File>, shelf: Option<&Path>) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let asked = line.split(' ').nth(1)?.to_string();
    let mut length = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        if line.trim().is_empty() {
            break;
        }
        if let Some(said) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = said.trim().parse().ok()?;
        }
    }
    if asked == "/note" {
        let mut said = vec![0; length];
        reader.read_exact(&mut said).ok()?;
        let said = String::from_utf8_lossy(&said).replace('\n', "⏎");
        if let Ok(mut book) = book.lock() {
            let _ = writeln!(book, "{said}");
        }
        answer(&mut stream, "text/plain", b"");
        return Some(());
    }
    // The editors other sites are made with, from the folder given.
    if let (Some(name), Some(shelf)) = (asked.strip_prefix("/shelf/"), shelf)
        && !name.contains("..")
    {
        let body = std::fs::read(shelf.join(name)).ok()?;
        let kind = match name.rsplit('.').next() {
            Some("css") => "text/css",
            Some("html") => "text/html; charset=utf-8",
            _ => "text/javascript; charset=utf-8",
        };
        answer(&mut stream, kind, &body);
        return Some(());
    }
    answer(&mut stream, "text/html; charset=utf-8", PAGE.as_bytes());
    Some(())
}

/// Serves until the program ends: where.
pub fn begin(book: File, shelf: Option<PathBuf>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a place to be heard at");
    let at = listener.local_addr().expect("where").to_string();
    let book = Arc::new(Mutex::new(book));
    let shelf = Arc::new(shelf);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (book, shelf) = (book.clone(), shelf.clone());
            std::thread::spawn(move || serve(stream, &book, shelf.as_deref()));
        }
    });
    format!("http://{at}/")
}
