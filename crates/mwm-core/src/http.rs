//! Разбор http-запроса пикера: ровно то, что нужно его трём путям, а не общий
//! сервер. Сокет, сроки и очередь — в `src-tauri/src/http.rs`.
//!
//! Свой, а не `tiny_http`: тот при недочитанном теле выделяет память на весь
//! заявленный `Content-Length`, и один запрос роняет процесс.

use crate::request::{route, Reply, Request};
use std::io::Read;

/// Потолок строки запроса с заголовками: у ureq их сотня байт.
pub const MAX_HEAD: usize = 8 * 1024;
/// Потолок тела: самое большое — список сессий раскладки.
pub const MAX_BODY: usize = 64 * 1024;

#[derive(Debug, PartialEq)]
pub struct Incoming {
    pub method: String,
    pub path: String,
    pub origin: Option<String>,
    pub body: String,
}

/// Отказ до разбора пути: код ответа и причина.
pub type Refusal = (u16, &'static str);

/// Один запрос из потока. Память растёт по мере прихода байтов и не дальше
/// потолков: заявленному `Content-Length` веры нет.
pub fn read_request(src: &mut impl Read) -> Result<Incoming, Refusal> {
    let mut buf = Vec::new();
    let end = loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
        if buf.len() >= MAX_HEAD {
            break MAX_HEAD;
        }
        read_more(src, &mut buf, usize::MAX)?;
    };
    if end + 4 > MAX_HEAD {
        return Err((431, "request headers are too large"));
    }
    let mut body = buf.split_off(end + 4);

    let head = String::from_utf8_lossy(&buf[..end]);
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split_whitespace();
    let (Some(method), Some(path), Some(version)) = (first.next(), first.next(), first.next()) else {
        return Err((400, "bad request line"));
    };
    if !version.starts_with("HTTP/1.") {
        return Err((400, "bad request line"));
    }
    let mut length = None;
    let mut origin = None;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or((400, "bad header"))?;
        let (name, value) = (name.trim(), value.trim());
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err((411, "a body is accepted with Content-Length only"));
        }
        if name.eq_ignore_ascii_case("origin") {
            origin = Some(value.to_string());
        }
        if name.eq_ignore_ascii_case("content-length") {
            let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
            if !digits || length.is_some() {
                return Err((400, "bad Content-Length"));
            }
            // Из одних цифр не разбирается только переполнение.
            length = Some(value.parse::<usize>().unwrap_or(usize::MAX));
        }
    }

    let length = length.unwrap_or(0);
    if length > MAX_BODY {
        return Err((413, "request body is too large"));
    }
    body.truncate(length);
    while body.len() < length {
        let left = length - body.len();
        read_more(src, &mut body, left)?;
    }
    Ok(Incoming {
        method: method.to_string(),
        path: path.to_string(),
        origin,
        body: String::from_utf8(body).map_err(|_| (400, "request body is not UTF-8"))?,
    })
}

/// Дочитать в буфер очередную порцию, не больше `limit` байт.
fn read_more(src: &mut impl Read, buf: &mut Vec<u8>, limit: usize) -> Result<(), Refusal> {
    let mut chunk = [0u8; 1024];
    let size = limit.min(chunk.len());
    match src.read(&mut chunk[..size]) {
        Ok(0) => Err((400, "request is cut off")),
        Ok(n) => {
            buf.extend_from_slice(&chunk[..n]);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Ok(()),
        Err(_) => Err((408, "request did not arrive in time")),
    }
}

/// Что ответить и что отдать в очередь трекера.
///
/// `{"error": …}` — тело отказа, которое читает `reason_of` пикера.
pub fn answer(read: Result<Incoming, Refusal>) -> (u16, String, Option<Request>) {
    let reply = match read {
        Ok(r) => route(&r.method, &r.path, r.origin.as_deref(), &r.body),
        Err((code, reason)) => Reply::Refused(code, reason.to_string()),
    };
    let ok = || serde_json::json!({ "ok": true }).to_string();
    match reply {
        Reply::Do(request) => (200, ok(), Some(request)),
        Reply::Ignored => (200, ok(), None),
        Reply::Refused(code, reason) => (code, serde_json::json!({ "error": reason }).to_string(), None),
    }
}

/// Ответ целиком. Соединение на один запрос, и ответ это говорит.
pub fn response(code: u16, body: &str) -> String {
    let phrase = if code == 200 { "OK" } else { "Refused" };
    format!(
        "HTTP/1.1 {code} {phrase}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "aaaaaaaa-1111-2222-3333-444444444444";

    /// Отдаёт по байту за вызов — так приезжает запрос медленного клиента.
    struct ByByte<'a>(&'a [u8]);
    impl Read for ByByte<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let Some((first, rest)) = self.0.split_first() else { return Ok(0) };
            buf[0] = *first;
            self.0 = rest;
            Ok(1)
        }
    }

    fn read(text: &str) -> Result<Incoming, (u16, &'static str)> {
        read_request(&mut text.as_bytes())
    }

    fn code(text: &str) -> u16 {
        read(text).expect_err(text).0
    }

    fn focus() -> String {
        let body = format!("{{\"id\":\"{SID}\"}}");
        format!(
            "POST /claude-wt/focus HTTP/1.1\r\nHost: mac:9722\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_picker_request_is_read() {
        let got = read(&focus()).unwrap();
        assert_eq!(got.method, "POST");
        assert_eq!(got.path, "/claude-wt/focus");
        assert_eq!(got.origin, None);
        assert_eq!(got.body, format!("{{\"id\":\"{SID}\"}}"));
    }

    #[test]
    fn a_request_arriving_byte_by_byte_is_read() {
        let text = focus();
        assert_eq!(read_request(&mut ByByte(text.as_bytes())), read(&text));
    }

    #[test]
    fn header_names_ignore_case() {
        let got = read("POST /x HTTP/1.1\r\ncontent-LENGTH: 2\r\noRiGiN: null\r\n\r\n{}").unwrap();
        assert_eq!(got.body, "{}");
        assert_eq!(got.origin.as_deref(), Some("null"));
        // Пробел перед двоеточием не прячет заголовок от проверки.
        let got = read("GET /x HTTP/1.1\r\nOrigin : a\r\n\r\n").unwrap();
        assert_eq!(got.origin.as_deref(), Some("a"));
    }

    #[test]
    fn no_content_length_means_an_empty_body() {
        assert_eq!(read("GET /x HTTP/1.1\r\n\r\ntail").unwrap().body, "");
    }

    #[test]
    fn the_head_is_limited() {
        let long = "a".repeat(MAX_HEAD);
        assert_eq!(code(&format!("GET /{long} HTTP/1.1\r\n\r\n")), 431);
        assert_eq!(code(&format!("GET /x HTTP/1.1\r\nX: {long}\r\n\r\n")), 431);
        // Заголовки без конца не копятся в памяти.
        assert_eq!(code(&format!("GET /x HTTP/1.1\r\n{}", "X: y\r\n".repeat(10_000))), 431);
    }

    #[test]
    fn the_body_is_limited() {
        let head = |len: &str| format!("POST /x HTTP/1.1\r\nContent-Length: {len}\r\n\r\n");
        assert_eq!(code(&head(&(MAX_BODY + 1).to_string())), 413);
        // Заявленный объём не выделяется: иначе этот тест не пережил бы и сам.
        assert_eq!(code(&head("100000000000000")), 413);
        // Не влезло и в u64 — всё то же «слишком большое», а не мусор.
        assert_eq!(code(&head("999999999999999999999999")), 413);
        let body = "a".repeat(MAX_BODY);
        assert_eq!(read(&format!("{}{body}", head(&MAX_BODY.to_string()))).unwrap().body, body);
    }

    #[test]
    fn a_bad_content_length_is_refused() {
        for len in ["", "-1", "+2", "0x2", "2 2", "two"] {
            assert_eq!(code(&format!("POST /x HTTP/1.1\r\nContent-Length: {len}\r\n\r\n{{}}")), 400, "{len:?}");
        }
        assert_eq!(code("POST /x HTTP/1.1\r\nContent-Length: 2\r\ncontent-length: 2\r\n\r\n{}"), 400);
    }

    #[test]
    fn transfer_encoding_is_refused() {
        assert_eq!(code("POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"), 411);
        assert_eq!(code("POST /x HTTP/1.1\r\ntransfer-encoding: gzip\r\nContent-Length: 2\r\n\r\n{}"), 411);
    }

    #[test]
    fn junk_and_cut_off_requests_are_refused() {
        for text in ["junk\r\n\r\n", "GET /x\r\n\r\n", "GET /x FTP\r\n\r\n", "GET /x HTTP/1.1\r\nno colon\r\n\r\n"] {
            assert_eq!(code(text), 400, "{text:?}");
        }
        assert_eq!(code(""), 400);
        assert_eq!(code("GET /x HTTP/1.1\r\n"), 400);
        assert_eq!(code("POST /x HTTP/1.1\r\nContent-Length: 5\r\n\r\n{}"), 400);
        assert_eq!(read_request(&mut &b"POST /x HTTP/1.1\r\nContent-Length: 1\r\n\r\n\xff"[..]).unwrap_err().0, 400);
    }

    #[test]
    fn a_failing_read_is_a_request_timeout() {
        struct Stuck;
        impl Read for Stuck {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::TimedOut.into())
            }
        }
        assert_eq!(read_request(&mut Stuck).unwrap_err().0, 408);
    }

    #[test]
    fn an_answer_carries_the_reason_the_picker_reads() {
        let (code, body, request) = answer(read(&focus()));
        assert_eq!((code, body.as_str()), (200, r#"{"ok":true}"#));
        assert_eq!(request, Some(Request::Focus(SID.to_string())));

        let (code, body, request) = answer(read("POST /claude-wt/cache-warn HTTP/1.1\r\n\r\n"));
        assert_eq!((code, body.as_str(), request), (200, r#"{"ok":true}"#, None));

        // `reason_of` пикера читает ключ `error`.
        let (code, body, request) = answer(read("POST /nope HTTP/1.1\r\n\r\n"));
        assert_eq!((code, body.as_str(), request), (404, r#"{"error":"not found"}"#, None));

        let (code, body, _) = answer(Err((413, "request body is too large")));
        assert_eq!((code, body.as_str()), (413, r#"{"error":"request body is too large"}"#));
    }

    #[test]
    fn every_response_closes_the_connection() {
        for code in [200, 413] {
            let text = response(code, r#"{"ok":true}"#);
            assert!(text.starts_with(&format!("HTTP/1.1 {code} ")), "{text}");
            assert!(text.contains("\r\nConnection: close\r\n"), "{text}");
            assert!(text.contains("\r\nContent-Type: application/json\r\n"), "{text}");
            assert!(text.ends_with("\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}"), "{text}");
        }
    }
}
