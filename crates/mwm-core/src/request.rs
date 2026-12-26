//! Просьбы пикера: что просят и о какой сессии.
//!
//! Разбор живёт здесь, а не рядом с сервером, по той же причине, по какой
//! здесь живёт весь `mwm-core`: тесты этого крейта гоняются на любой машине, а
//! на маке их гонять неудобно.

use crate::layout::Layout;
use serde_json::Value;

/// О чём просят.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Поднять окно этой сессии.
    Focus(String),
    /// Вернуть сессию в непрочитанное.
    Unread(String),
    /// Разложить окна. Порядок сессий — тот, в котором их видит просящий;
    /// пустой список значит «все ведомые окна, порядком этой машины».
    Arrange { mode: Layout, ids: Vec<String> },
}

/// Что ответить на http-запрос.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Do(Request),
    /// Просьба понятна, а делать маку нечего.
    Ignored,
    /// Код ответа и причина: её пикер показывает человеку.
    Refused(u16, String),
}

/// Решение по запросу. Пути и тела те же, что у windows11-manager
/// (`src/http-server.js`): пикер не различает, чей менеджер перед ним.
pub fn route(method: &str, path: &str, origin: Option<&str>, body: &str) -> Reply {
    let refused = |code, reason: &str| Reply::Refused(code, reason.to_string());
    // Порт открыт без токена, а `Origin` браузер ставит сам: открытая в нём
    // страница командовать окнами не должна.
    if origin.is_some() {
        return refused(403, "requests from a browser page are not allowed");
    }
    let parse: Option<fn(&Value) -> Option<Request>> = match path.trim_end_matches('/') {
        "/claude-wt/focus" => Some(|body| id_of(body).map(Request::Focus)),
        "/claude-wt/session-unread" => Some(|body| id_of(body).map(Request::Unread)),
        "/claude-wt/place" => Some(arrange_of),
        // Наборы, которые пикер рассылает всем трекерам.
        "/claude-wt/session-seen" | "/claude-wt/cache-warn" | "/claude-wt/taskbar-hide" => None,
        _ => return refused(404, "not found"),
    };
    if method != "POST" {
        return refused(405, "only POST is served");
    }
    let Some(parse) = parse else { return Reply::Ignored };
    serde_json::from_str(body)
        .ok()
        .and_then(|body| parse(&body))
        .map_or_else(|| refused(400, "bad request body"), Reply::Do)
}

/// Просьба о раскладке: `{"mode": …, "ids": [...]}`.
///
/// Список сессий необязателен: пустой не отказ, а «разложи всё, что ведёшь».
fn arrange_of(body: &Value) -> Option<Request> {
    let name = body.get("mode")?.as_str()?;
    // Нет ключа — все окна; есть, но не список — отказ, а не «тоже все».
    let ids = match body.get("ids") {
        None => Vec::new(),
        Some(list) => {
            let list = list.as_array()?;
            let mut seen = std::collections::HashSet::new();
            let ids: Vec<String> = list
                .iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && seen.insert(s.clone()))
                .collect();
            if ids.is_empty() && !list.is_empty() {
                return None;
            }
            ids
        }
    };
    Some(Request::Arrange { mode: Layout::from_name(name)?, ids })
}

/// Id сессии из тела `{"id": …}`.
///
/// Незнакомый id уезжает в лог и в строку трея, поэтому переносы строк и
/// простыни отсекаются здесь: настоящий id — это uuid.
fn id_of(body: &Value) -> Option<String> {
    let id = body.get("id")?.as_str()?.trim();
    let sane = !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control);
    sane.then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "aaaaaaaa-1111-2222-3333-444444444444";

    fn post(path: &str, body: &str) -> Reply {
        route("POST", path, None, body)
    }

    fn code(reply: Reply) -> u16 {
        match reply {
            Reply::Refused(code, reason) => {
                assert!(!reason.is_empty(), "пикер показывает причину человеку");
                code
            }
            other => panic!("ждали отказ, а не {other:?}"),
        }
    }

    #[test]
    fn focus_and_unread_are_understood() {
        let body = format!("{{\"id\":\"{SID}\"}}");
        assert_eq!(post("/claude-wt/focus", &body), Reply::Do(Request::Focus(SID.to_string())));
        assert_eq!(
            post("/claude-wt/session-unread", &body),
            Reply::Do(Request::Unread(SID.to_string()))
        );
        // Клик по имени в режиме ответов шлёт лишний ключ — подъём тот же.
        let raise = format!("{{\"id\":\"{SID}\",\"raiseOnly\":true}}");
        assert_eq!(post("/claude-wt/focus/", &raise), Reply::Do(Request::Focus(SID.to_string())));
    }

    #[test]
    fn a_layout_request_carries_its_order() {
        // Соль списка: «в порядке сортировки списка» на этой стороне не
        // восстановить — порядок знает только тот, кто список показывает.
        let body = format!("{{\"mode\":\"tile\",\"ids\":[\"{SID}\",\"b\"]}}");
        assert_eq!(
            post("/claude-wt/place", &body),
            Reply::Do(Request::Arrange {
                mode: Layout::Tile,
                ids: vec![SID.to_string(), "b".to_string()],
            })
        );
    }

    #[test]
    fn a_layout_request_without_a_list_is_still_a_request() {
        // Пустой список — не отказ, а «разложи всё, что ведёшь».
        let empty = Reply::Do(Request::Arrange { mode: Layout::Tile, ids: Vec::new() });
        assert_eq!(post("/claude-wt/place", "{\"mode\":\"tile\",\"ids\":[]}"), empty);
        assert_eq!(post("/claude-wt/place", "{\"mode\":\"tile\"}"), empty);
    }

    #[test]
    fn a_list_of_things_that_are_not_ids_is_dropped_quietly() {
        // Числа и пустые строки в списке — не повод отказать в раскладке
        // целиком.
        let body = format!("{{\"mode\":\"tile\",\"ids\":[\"{SID}\",17,\"  \"]}}");
        assert_eq!(
            post("/claude-wt/place", &body),
            Reply::Do(Request::Arrange { mode: Layout::Tile, ids: vec![SID.to_string()] })
        );
    }

    #[test]
    fn sets_sent_to_every_tracker_are_accepted_and_ignored() {
        for path in ["/claude-wt/session-seen", "/claude-wt/cache-warn", "/claude-wt/taskbar-hide"] {
            assert_eq!(post(path, "{\"sessions\":[]}"), Reply::Ignored, "{path}");
        }
    }

    #[test]
    fn an_unknown_path_is_not_found() {
        assert_eq!(code(post("/claude-wt/snapshot-restore", "{}")), 404);
        assert_eq!(code(post("/", "{}")), 404);
        assert_eq!(code(route("GET", "/nope", None, "")), 404);
    }

    #[test]
    fn only_post_is_served() {
        for method in ["GET", "PUT", "OPTIONS"] {
            assert_eq!(code(route(method, "/claude-wt/focus", None, "")), 405, "{method}");
            assert_eq!(code(route(method, "/claude-wt/cache-warn", None, "")), 405, "{method}");
        }
    }

    #[test]
    fn a_bad_body_is_a_bad_request() {
        for body in ["", "not json", SID, "17", "[]", "{}", "{\"id\":\"\"}", "{\"id\":17}"] {
            assert_eq!(code(post("/claude-wt/focus", body)), 400, "{body:?}");
        }
        // Имя раскладки, которого мы не знаем, — отказ, а не расстановка наугад.
        for body in ["", "tile", "{}", "{\"mode\":\"mosaic\"}"] {
            assert_eq!(code(post("/claude-wt/place", body)), 400, "{body:?}");
        }
    }

    #[test]
    fn a_repeated_id_takes_one_cell() {
        // Иначе окно двигалось бы дважды, а в сетке осталась бы дыра.
        assert_eq!(
            post("/claude-wt/place", "{\"mode\":\"tile\",\"ids\":[\"b\",\"a\",\" b \"]}"),
            Reply::Do(Request::Arrange { mode: Layout::Tile, ids: vec!["b".to_string(), "a".to_string()] })
        );
    }

    #[test]
    fn ids_of_the_wrong_shape_do_not_mean_every_window() {
        // Пустой список — «разложи всё»; мусор на его месте так читаться не
        // должен.
        for ids in ["\"a\"", "null", "{}", "7", "[17,\" \"]"] {
            let body = format!("{{\"mode\":\"tile\",\"ids\":{ids}}}");
            assert_eq!(code(post("/claude-wt/place", &body)), 400, "{ids}");
        }
    }

    #[test]
    fn an_id_that_could_forge_a_log_line_is_refused() {
        // Незнакомый id уезжает в лог и в строку трея как есть.
        let long = "a".repeat(129);
        for id in ["a\\nfake line", "a\\u001b[2J", long.as_str()] {
            let body = format!("{{\"id\":\"{id}\"}}");
            assert_eq!(code(post("/claude-wt/focus", &body)), 400, "{id}");
            assert_eq!(code(post("/claude-wt/session-unread", &body)), 400, "{id}");
        }
    }

    #[test]
    fn a_browser_page_is_refused_whatever_it_asks() {
        // Порт открыт в сеть без токена; `Origin` браузер ставит сам, и по нему
        // открытая в браузере страница не командует окнами.
        let body = format!("{{\"id\":\"{SID}\"}}");
        for origin in ["https://evil.example", "http://127.0.0.1:9722", "null", ""] {
            assert_eq!(code(route("POST", "/claude-wt/focus", Some(origin), &body)), 403, "{origin:?}");
        }
        assert_eq!(code(route("OPTIONS", "/nope", Some("null"), "")), 403);
    }
}
