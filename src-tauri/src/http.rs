//! Приём просьб пикера по http: поднять окно, вернуть в непрочитанное,
//! разложить.
//!
//! Слушает сам трей, а не пикер и не команда по ssh. Причин три, и все три
//! оплачены на выкатке первого этапа: ssh-сессия живёт в фоновом домене
//! безопасности и до графической не достаёт; подъём из пикера стоил бы второго
//! разрешения Accessibility на бинарь, который пересобирается чаще; а реестр
//! окон (`AXUIElement`) не `Send` и живёт в потоке трекера.
//!
//! Здесь только сокет и очередь: разбор и ответы — в `mwm_core::http`.

use mwm_core::http::{answer, read_request, response};
use mwm_core::mwm_log;
use mwm_core::request::Request;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Пауза перед новой попыткой занять порт: занят он может быть сколько угодно,
/// а трекер всё это время обязан публиковать окна.
const RETRY: Duration = Duration::from_secs(5);
/// Срок на всё соединение — приём запроса и отдачу ответа.
const DEADLINE: Duration = Duration::from_secs(5);
/// Сколько соединений обслуживаются разом; лишние закрываются.
const MAX_CONNECTIONS: usize = 16;
/// Сколько непрочитанного хвоста дослушать после ответа.
const MAX_DRAIN: u64 = 1024 * 1024;

type Handler = fn(&TcpStream, &SyncSender<Request>, Duration);

pub struct Link {
    live: Arc<AtomicBool>,
    /// Порт, на котором слушаем: в конфиге он меняется на ходу, здесь — нет.
    pub port: u16,
}

impl Link {
    /// Слушает ли сервер прямо сейчас.
    ///
    /// По этому ответу трекер объявляет `focus` и `http` в файле окон. Объявить
    /// умение поднимать окно, не имея транспорта, значит подарить человеку
    /// молчащий Enter — а это хуже открытого терминала.
    pub fn is_live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }
}

/// Поднять сервер просьб.
///
/// Канал заводит не этот модуль: тот же конец нужен пунктам меню трея, а те
/// живут на главном потоке. Отсюда и `tx` в аргументах — сервер лишь один из
/// двух источников просьб.
pub fn spawn(port: u16, tx: SyncSender<Request>) -> Link {
    spawn_with(port, tx, RETRY)
}

fn spawn_with(port: u16, tx: SyncSender<Request>, retry: Duration) -> Link {
    let live = Arc::new(AtomicBool::new(false));
    let worker_live = live.clone();
    std::thread::spawn(move || {
        let listener = bind(port, retry);
        worker_live.store(true, Ordering::Relaxed);
        serve(listener, tx, DEADLINE, handle);
    });
    Link { live, port }
}

/// Занять порт, сколько бы это ни заняло. В лог — по строке на причину, а не на
/// попытку.
fn bind(port: u16, retry: Duration) -> TcpListener {
    let mut told = String::new();
    loop {
        match TcpListener::bind(("0.0.0.0", port)) {
            Ok(listener) => return listener,
            Err(e) => {
                let reason = format!("http: cannot listen on port {port}: {e}");
                if reason != told {
                    mwm_log!("{reason}");
                    told = reason;
                }
            }
        }
        std::thread::sleep(retry);
    }
}

/// Занятое место среди соединений. Освобождается и при панике обработчика.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn serve(listener: TcpListener, tx: SyncSender<Request>, deadline: Duration, handler: Handler) {
    let open = Arc::new(AtomicUsize::new(0));
    let mut told = String::new();
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(e) => {
                let reason = format!("http: accept failed: {e}");
                if reason != told {
                    mwm_log!("{reason}");
                    told = reason;
                }
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        // Лишнее соединение закрывается тем, что `stream` уходит из области.
        if open.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
            continue;
        }
        open.fetch_add(1, Ordering::Relaxed);
        let slot = Slot(open.clone());
        let tx = tx.clone();
        // Поток на соединение: молчащий клиент не держит остальных. `Builder`, а
        // не `thread::spawn`: тот при отказе паникует и унёс бы весь сервер.
        let spawned = std::thread::Builder::new().spawn(move || {
            let _slot = slot;
            handler(&stream, &tx, deadline);
        });
        if let Err(e) = spawned {
            mwm_log!("http: cannot start a thread: {e}");
        }
    }
}

fn handle(stream: &TcpStream, tx: &SyncSender<Request>, deadline: Duration) {
    let mut io = Timed { stream, until: Instant::now() + deadline };
    let (mut code, mut body, request) = answer(read_request(&mut io));
    // Порт без токена: очередь ограничена, и лишняя просьба получает отказ.
    if request.is_some_and(|request| tx.try_send(request).is_err()) {
        (code, body, _) = answer(Err((503, "the tracker is busy")));
    }
    if io.write_all(response(code, &body).as_bytes()).is_err() {
        return;
    }
    // Закрыться с непрочитанным телом — значит послать RST, и клиент вместо
    // причины отказа увидит обрыв.
    let _ = stream.shutdown(Shutdown::Write);
    let _ = std::io::copy(&mut io.take(MAX_DRAIN), &mut std::io::sink());
}

/// Сокет с общим сроком: таймаут каждой операции — остаток этого срока, и
/// клиент, шлющий по байту, соединение не продлевает.
struct Timed<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Timed<'_> {
    fn left(&self) -> std::io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(left)
    }
}

impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(Some(self.left()?))?;
        self.stream.read(buf)
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;
    use std::sync::mpsc::Receiver;

    const SID: &str = "aaaaaaaa-1111-2222-3333-444444444444";
    const WAIT: Duration = Duration::from_secs(10);

    fn focus() -> String {
        let body = format!("{{\"id\":\"{SID}\"}}");
        format!("POST /claude-wt/focus HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len())
    }

    /// Сервер на свободном порту с заданными сроком и обработчиком.
    fn start(deadline: Duration, handler: Handler) -> (u16, Receiver<Request>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || serve(listener, tx, deadline, handler));
        (port, rx)
    }

    fn connect(port: u16) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream
    }

    fn ask(port: u16, text: &str) -> String {
        let mut stream = connect(port);
        stream.write_all(text.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    /// Дождаться, пока сервер закроет соединение; вернуть, сколько ждали.
    fn closed_after(mut stream: TcpStream) -> Duration {
        let started = Instant::now();
        let mut out = Vec::new();
        // Обрыв вместо конца потока — тоже «закрыто».
        let _ = stream.read_to_end(&mut out);
        assert!(started.elapsed() < WAIT, "соединение так и не закрыли");
        started.elapsed()
    }

    #[test]
    fn a_picker_request_reaches_the_queue() {
        let (port, rx) = start(DEADLINE, handle);
        let reply = ask(port, &focus());
        assert!(reply.starts_with("HTTP/1.1 200 "), "{reply}");
        assert!(reply.contains("\r\nConnection: close\r\n"), "{reply}");
        assert!(reply.ends_with(r#"{"ok":true}"#), "{reply}");
        assert_eq!(rx.recv_timeout(WAIT), Ok(Request::Focus(SID.to_string())));
    }

    #[test]
    fn a_full_queue_is_refused_not_grown() {
        // Очередь на одну просьбу, читать её некому.
        let (port, rx) = start(DEADLINE, handle);
        assert!(ask(port, &focus()).starts_with("HTTP/1.1 200 "));
        let reply = ask(port, &focus());
        assert!(reply.starts_with("HTTP/1.1 503 "), "{reply}");
        assert!(reply.contains(r#"{"error":"#), "{reply}");
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err(), "отказанная просьба в очередь не встала");
    }

    #[test]
    fn a_silent_client_is_cut_off_and_blocks_nobody() {
        let (port, _rx) = start(Duration::from_secs(1), handle);
        let silent = connect(port);
        let started = Instant::now();
        assert!(ask(port, &focus()).starts_with("HTTP/1.1 200 "));
        assert!(started.elapsed() < Duration::from_millis(900), "ждали молчащего");
        assert!(closed_after(silent) < Duration::from_secs(5));
    }

    #[test]
    fn the_deadline_covers_the_request_not_each_read() {
        // Байт каждые 100 мс: таймаут на один read такого не оборвал бы никогда.
        let (port, _rx) = start(Duration::from_millis(500), handle);
        let slow = connect(port);
        let mut writer = slow.try_clone().unwrap();
        std::thread::spawn(move || {
            for _ in 0..100 {
                if writer.write_all(b"G").is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        assert!(closed_after(slow) < Duration::from_secs(3));
    }

    #[test]
    fn an_expired_deadline_stops_reading_and_writing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut io = Timed { stream: &stream, until: Instant::now() };
        assert_eq!(io.read(&mut [0]).unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert_eq!(io.write(b"a").unwrap_err().kind(), std::io::ErrorKind::TimedOut);
    }

    #[test]
    fn connections_over_the_limit_are_closed() {
        let (port, _rx) = start(Duration::from_secs(30), handle);
        let held: Vec<TcpStream> = (0..MAX_CONNECTIONS).map(|_| connect(port)).collect();
        assert!(closed_after(connect(port)) < Duration::from_secs(5));
        // Ушедшие освобождают места.
        drop(held);
        std::thread::sleep(Duration::from_millis(200));
        assert!(ask(port, &focus()).starts_with("HTTP/1.1 200 "));
    }

    fn panics_on_bang(stream: &TcpStream, tx: &SyncSender<Request>, deadline: Duration) {
        let mut first = [0];
        if stream.peek(&mut first).is_ok() && first[0] == b'!' {
            panic!("проверка: паника в обработчике");
        }
        handle(stream, tx, deadline);
    }

    #[test]
    fn a_panic_in_a_handler_costs_one_connection() {
        let (port, _rx) = start(DEADLINE, panics_on_bang);
        // Больше потолка соединений: паника обязана освобождать своё место.
        for _ in 0..MAX_CONNECTIONS + 4 {
            let mut stream = connect(port);
            stream.write_all(b"!").unwrap();
            closed_after(stream);
        }
        assert!(ask(port, &focus()).starts_with("HTTP/1.1 200 "));
    }

    #[test]
    fn panics_still_unwind_in_the_release_profile() {
        // С `panic = "abort"` тест выше остался бы зелёным, а трекер падал бы
        // целиком от паники в любом обработчике.
        assert!(!include_str!("../../Cargo.toml").contains("panic ="));
    }

    #[test]
    fn a_too_large_body_still_gets_its_reason() {
        // Тело уже в пути, когда приходит отказ: закройся сервер, не дочитав,
        // клиент получил бы обрыв вместо 413.
        let (port, rx) = start(DEADLINE, handle);
        let body = "a".repeat(200_000);
        let reply = ask(port, &format!("POST /claude-wt/place HTTP/1.1\r\nContent-Length: 200000\r\n\r\n{body}"));
        assert!(reply.starts_with("HTTP/1.1 413 "), "{reply}");
        assert!(reply.contains(r#"{"error":"#), "{reply}");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_huge_declared_body_does_not_kill_the_process() {
        let (port, _rx) = start(DEADLINE, handle);
        let mut stream = connect(port);
        stream.write_all(b"POST /claude-wt/focus HTTP/1.1\r\nContent-Length: 100000000000000\r\n\r\n{}").unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 413 "), "{reply}");
        assert!(ask(port, &focus()).starts_with("HTTP/1.1 200 "));
    }

    #[test]
    fn a_busy_port_is_retried_until_it_frees() {
        let occupant = TcpListener::bind("0.0.0.0:0").unwrap();
        let port = occupant.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let link = spawn_with(port, tx, Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(150));
        assert!(!link.is_live(), "занятый порт — не «слушаем»");
        drop(occupant);
        let started = Instant::now();
        while !link.is_live() {
            assert!(started.elapsed() < WAIT, "порт освободился, а сервер не поднялся");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(link.port, port);
        assert!(ask(port, &focus()).starts_with("HTTP/1.1 200 "));
        assert_eq!(rx.recv_timeout(WAIT), Ok(Request::Focus(SID.to_string())));
    }
}
