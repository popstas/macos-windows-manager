//! Файл окон: что уезжает читателю и когда.

use crate::tracker::Bound;
use serde_json::json;
use std::collections::BTreeMap;

/// Как часто файл переписывается, когда расклад не менялся.
///
/// Читатель судит о свежести по полю `generated` и только по нему: mtime не
/// отличает «демон умер» от «ничего не менялось», а разница между этими
/// случаями — вся суть файла.
pub const HEARTBEAT_MS: u64 = 30_000;

/// Публикуемый вид: у какой сессии открыто окно, на какой машине и когда на
/// него смотрели.
///
/// Формат — тот же, что у Windows-трекера, и это не совпадение, а условие
/// затеи: читатель уже умеет его разбирать. Отличий четыре, и все объявлены.
/// `desktop` всегда `null` — программного интерфейса к Spaces у macOS нет.
/// `projects` пусто — живёт на Windows-стороне. `focus` говорит, умеет ли этот
/// трекер поднимать окно; на этом этапе он не умеет, и без такого признания
/// пикер предложил бы человеку молчащий Enter. `openSession` всегда `false` —
/// терминалы на маке открывает сам пикер. `mqttBase` называет адрес, на
/// который просить: топик живёт в конфиге трекера, а публикует читатель.
/// `snapshots` едет этим же файлом, вторая дорога означала бы вторую точку
/// отказа ради тех же байтов.
///
/// `focus` и `mqttBase` объявляются по-разному, и это не случайный разнобой.
/// `can_focus` зовущий берёт из `link.is_live()` — обещание «подниму окно»
/// имеет смысл ровно пока соединение с брокером живо, и лживое `true` на
/// мёртвой связи выглядело бы для пикера сработавшим Enter, который ничего
/// не сделал. `mqtt_base`, наоборот, берётся из конфига всегда, живо
/// соединение или нет: это не обещание действия, а справочная запись «куда
/// писать, если когда-нибудь будет кому», и знание адреса не зависит от
/// того, поднята ли подписка в эту секунду. Единственный потребитель
/// адреса, не проверяющий `canFocus` на своей стороне, — «Mark unread» в
/// пикере, и это осознанно: отметка приезжает в список на любой машине.
/// Значит у трекера с настроенным, но недоступным брокером просьба «Mark
/// unread» уйдёт на объявленный адрес и потеряется так же, как терялась бы
/// на своей базе, — вреда почти нет, только не-починка.
///
/// Время наружу уезжает в секундах: читатель сравнивает `generated` со своим
/// «сейчас», а оно у него в секундах.
///
/// `last_input_at` - когда человек в последний раз трогал ввод этой машины,
/// секунды Unix по её часам, как `generated`. Нет данных - ключа нет вовсе:
/// читатель отличает «не знаю» от «давно не трогал». В отпечаток не входит
/// намеренно: меняется каждую секунду и едет сердцебиением.
#[allow(clippy::too_many_arguments)] // восьмой аргумент - отметка ввода; структура ради него не нужна
pub fn build_file(
    bound: &BTreeMap<String, Bound>,
    host: &str,
    pid: u32,
    now_ms: u64,
    can_focus: bool,
    mqtt_base: &str,
    snapshots: &[crate::snapshots::Snapshot],
    last_input_at: Option<u64>,
) -> serde_json::Value {
    let mut windows = serde_json::Map::new();
    for (sid, b) in bound {
        windows.insert(
            sid.clone(),
            json!({
                "title": b.title,
                "desktop": serde_json::Value::Null,
                "lastSeen": b.last_seen_ms / 1000,
                "focusedAt": if b.focused_at_ms == 0 { 0 } else { b.focused_at_ms / 1000 },
                // Как зовут терминал. Читатель различает по нему строки
                // поимённо: у kitty и iTerm2 пометка «окно есть» одна и та
                // же, а вопрос человека к строке — «в чём оно открыто».
                // Отображаемое имя, а не идентификатор пакета: показывать в
                // списке `net.kovidgoyal.kitty` нечем. Пустая строка вместо
                // пропуска — то же правило, что у нулей рядом.
                "app": b.app,
                // Свёрнуто ли окно. Читатель гасит по нему строку и не зовёт
                // её в раскладку: сам он этого знать не может — окна видит
                // только трекер. `false` вместо пропуска — то же правило, что
                // у нулей и пустых строк рядом: читателю дешевле лишний ключ,
                // чем проверка на его отсутствие при каждом использовании.
                "minimized": b.minimized,
            }),
        );
    }
    let snaps: Vec<serde_json::Value> = snapshots
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "created": s.created_s,
                "updated": s.updated_s,
                "sessions": s.sessions.iter().map(|m| json!({
                    "id": m.id,
                    "title": m.title,
                    "cwd": m.cwd,
                    "bounds": {
                        "x": m.bounds.x, "y": m.bounds.y,
                        "width": m.bounds.width, "height": m.bounds.height
                    },
                    // Виртуальных столов у macOS программно нет. Ключ есть,
                    // чтобы читатель разбирал запись тем же кодом, что и
                    // запись Windows-трекера.
                    "desktop": serde_json::Value::Null,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut file = json!({
        "generated": now_ms / 1000,
        "host": host,
        "pid": pid,
        "focus": can_focus,
        // Берётся ли этот менеджер открывать сессии и терминалы. Не берётся, и
        // это не заготовка на будущее: на маке терминал открывает сам пикер, и
        // открывает верно. Объяви трекер обратное — пикер на маке увёл бы к
        // нему `claude-session-open`, а разбирать её здесь некому.
        "openSession": false,
        // Куда просить. Пустая строка значит «спроси свой конфиг»: так вёл себя
        // читатель до появления поля, и так он обязан вести себя с трекером
        // прежней версии.
        "mqttBase": mqtt_base,
        "windows": windows,
        "snapshots": snaps,
        "projects": [],
    });
    if let Some(at) = last_input_at {
        file["lastInputAt"] = json!(at);
    }
    file
}

/// Секунда последнего ввода по простою и «сейчас» (мс).
///
/// Вычитание с насыщением; `None`, когда простоя не знаем или результат 0 -
/// ключа в файле тогда нет, как и у Windows-трекера.
pub fn last_input_at(now_ms: u64, since: Option<std::time::Duration>) -> Option<u64> {
    let at = now_ms.saturating_sub(since?.as_millis() as u64) / 1000;
    (at > 0).then_some(at)
}

/// Отпечаток расклада — без времени.
///
/// Считается по тому, что читатель увидит как изменение: набор сессий, их
/// заголовки, имя терминала, отметка взгляда и умение поднимать окно.
/// `lastSeen` в него не входит намеренно — он растёт каждый такт, и включив
/// его, мы получили бы отпечаток, который всегда разный.
///
/// Терминал в отпечатке нужен затем же, зачем заголовок: сессию продолжают в
/// новом окне другого терминала, заголовок при этом тот же, — и без этой
/// строки читатель до получаса видел бы букву прежнего.
///
/// Свёрнутость входит в отпечаток по той же причине, что и `can_focus`: без
/// неё свёрнутое окно доехало бы до пикера только со следующим сердцебиением
/// — до полуминуты спустя, — и человек увидел бы гашение строки не тогда,
/// когда свернул окно, а когда-нибудь потом.
///
/// `can_focus` подмешан отдельным байтом, а не как часть цикла по сессиям:
/// поле `focus` в файле — про машину целиком, не про конкретную сессию, и
/// значение не должно путаться с содержимым чьего-то заголовка. Без него
/// смена `focus` при неизменном раскладе окон не меняла бы отпечаток, и
/// `should_write` отложила бы запись файла до `HEARTBEAT_MS` — на живой
/// проверке «выключи брокер — Enter снова открывает терминал» это выглядит
/// как задержка до получаса и легко принимается за неработающую функцию.
pub fn fingerprint(bound: &BTreeMap<String, Bound>, can_focus: bool) -> String {
    let mut out = String::new();
    out.push(if can_focus { '\u{3}' } else { '\u{4}' });
    for (sid, b) in bound {
        out.push_str(sid);
        out.push('\u{1}');
        out.push_str(&b.title);
        out.push('\u{1}');
        out.push_str(&b.app);
        out.push('\u{1}');
        out.push_str(&b.focused_at_ms.to_string());
        out.push('\u{1}');
        out.push(if b.minimized { '\u{5}' } else { '\u{6}' });
        out.push('\u{2}');
    }
    out
}

/// Узкий отпечаток для сигнала пикеру — только то, из-за чего снимок скрытого
/// пикера соврёт хоткею.
///
/// Второй рядом с `fingerprint`, а не он сам: в тот входит `focused_at`, и
/// сигналь мы по нему — пикер ходил бы по ssh на каждое переключение окна.
/// Сюда входит состав привязанных сессий, свёрнутость (свёрнутое окно уходит
/// из плитки) и `can_focus` (от него зависит сама развилка Enter). Заголовок и
/// терминал не входят: это подпись и буква, а не ответ на вопрос «есть ли
/// здесь окно».
///
/// Проектных хоткеев здесь нет, и это не пропуск: их источник —
/// `claudeWt.projects` у windows11-manager, и маковский трекер о них не знает
/// ничего.
pub fn signal_print(bound: &BTreeMap<String, Bound>, can_focus: bool) -> String {
    let mut out = String::new();
    out.push(if can_focus { 'F' } else { 'f' });
    for (sid, b) in bound {
        out.push('|');
        out.push_str(sid);
        out.push(if b.minimized { 'm' } else { '.' });
    }
    out
}

/// Писать ли файл на этом такте.
///
/// Вернувшийся за комп не ждёт сердцебиения: отметка ввода обогнала
/// опубликованную последней удачной записью на период сердцебиения - пишем
/// сразу. Нет отметки у любой из двух - правило молчит, решает сердцебиение.
pub fn should_write(
    fingerprint: &str,
    last: Option<&str>,
    last_write_ms: u64,
    now_ms: u64,
    input: Option<u64>,
    published_input: Option<u64>,
) -> bool {
    match last {
        None => true,
        Some(prev) if prev != fingerprint => true,
        _ if matches!((input, published_input), (Some(i), Some(p)) if i.saturating_sub(p) >= HEARTBEAT_MS / 1000) => true,
        _ => now_ms.saturating_sub(last_write_ms) >= HEARTBEAT_MS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Bounds;
    use crate::snapshots::{Snapshot, SnapshotSession};
    use crate::tracker::Bound;
    use std::collections::BTreeMap;

    const SID: &str = "aaaaaaaa-1111-2222-3333-444444444444";

    fn bound(title: &str, last_seen_ms: u64) -> BTreeMap<String, Bound> {
        let mut m = BTreeMap::new();
        m.insert(SID.to_string(), Bound {
            session_id: SID.to_string(),
            title: title.to_string(),
            last_seen_ms,
            focused_at_ms: 9_000,
            app: "kitty".to_string(),
            minimized: false,
        });
        m
    }

    fn bound_minimized(title: &str, last_seen_ms: u64) -> BTreeMap<String, Bound> {
        let mut m = bound(title, last_seen_ms);
        m.get_mut(SID).unwrap().minimized = true;
        m
    }

    fn one_snapshot() -> Vec<Snapshot> {
        vec![Snapshot {
            id: "2026-08-14T02-15-30".to_string(),
            created_s: 1_765_000_000,
            updated_s: 1_765_000_600,
            sessions: vec![SnapshotSession {
                id: SID.to_string(),
                title: "ccfzf".to_string(),
                cwd: "~/projects/js/ccfzf-picker".to_string(),
                bounds: Bounds { x: 10, y: 20, width: 800, height: 600 },
            }],
        }]
    }

    #[test]
    fn snapshots_travel_in_the_window_file() {
        // Своей дороги у снимков нет и не заводится: читатель уже разбирает это
        // поле у Windows-трекера, а второй транспорт означал бы вторую точку
        // отказа ради тех же байтов.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &one_snapshot(), None);
        let snaps = v["snapshots"].as_array().unwrap();
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0]["id"], "2026-08-14T02-15-30");
        assert_eq!(snaps[0]["created"], 1_765_000_000_u64);
        assert_eq!(snaps[0]["sessions"][0]["id"], SID);
        assert_eq!(snaps[0]["sessions"][0]["cwd"], "~/projects/js/ccfzf-picker");
    }

    #[test]
    fn a_snapshot_session_carries_its_place() {
        // Координаты читателю не нужны — восстанавливает их та же машина, что
        // и сняла. Но в файле они есть: он же и есть хранилище снимков, а
        // второго у трекера нет.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &one_snapshot(), None);
        let b = &v["snapshots"][0]["sessions"][0]["bounds"];
        assert_eq!(b["x"], 10);
        assert_eq!(b["width"], 800);
    }

    #[test]
    fn no_snapshots_is_an_empty_list_not_a_missing_key() {
        // Отсутствие ключа читатель разберёт как «трекер прежней версии» и
        // промолчит.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &[], None);
        assert!(v["snapshots"].as_array().unwrap().is_empty());
    }

    #[test]
    fn the_window_names_its_terminal() {
        // Единственное, чем читатель отличает kitty от iTerm2 в строке: окно
        // есть у обоих, и пометка ▣ у них одна и та же. Имя отображаемое, а
        // не идентификатор пакета — показывать `net.kovidgoyal.kitty` в
        // списке нечем.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &[], None);
        assert_eq!(v["windows"][SID]["app"], "kitty");
    }

    #[test]
    fn a_new_terminal_rewrites_the_file_without_waiting_for_the_heartbeat() {
        // Сессию продолжили в окне другого терминала: заголовок тот же, буква
        // в списке другая. Не будь имени в отпечатке, читатель до получаса
        // показывал бы прежнюю.
        let mut other = bound("ccfzf", 60_000);
        other.get_mut(SID).unwrap().app = "WezTerm".to_string();
        assert_ne!(fingerprint(&bound("ccfzf", 60_000), true), fingerprint(&other, true));
    }

    #[test]
    fn file_shape_matches_what_the_reader_expects() {
        // Формат — тот же, что у Windows-трекера, и это условие всей затеи:
        // читатель уже умеет его разбирать, и переучивать его не пришлось.
        // Время в файле — в секундах: читатель сравнивает `generated` со своим
        // «сейчас», а оно у него в секундах.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, false, "", &[], None);
        assert_eq!(v["host"], "mac-host");
        assert_eq!(v["pid"], 7);
        assert_eq!(v["generated"], 60);
        assert_eq!(v["focus"], false);
        assert_eq!(v["windows"][SID]["title"], "ccfzf");
        assert_eq!(v["windows"][SID]["lastSeen"], 60);
        assert_eq!(v["windows"][SID]["focusedAt"], 9);
        // Виртуальных столов у macOS программно нет, и подменять их нечем.
        assert!(v["windows"][SID]["desktop"].is_null());
        // Снимки и хоткеи — не этого этапа и не этой машины, но ключи должны
        // быть: читатель разбирает их терпимо, а вот отсутствие разберёт как
        // «трекер прежней версии» и промолчит.
        assert!(v["snapshots"].as_array().unwrap().is_empty());
        assert!(v["projects"].as_array().unwrap().is_empty());
    }

    #[test]
    fn file_names_the_address_of_this_machine() {
        // Читателю неоткуда узнать, куда просить о подъёме: топик живёт в
        // конфиге трекера, а публикует читатель. Поэтому адрес называет тот,
        // кто его знает.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true,
                           "home/room/mac/windows", &[], None);
        assert_eq!(v["mqttBase"], "home/room/mac/windows");
        assert_eq!(v["focus"], true);
    }

    #[test]
    fn this_machine_does_not_open_sessions() {
        // Терминалы на маке открывает сам пикер, и это работает. Объявив
        // обратное, трекер увёл бы к себе просьбу `claude-session-open`,
        // которую здесь никто не разбирает, — и Enter замолчал бы.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &[], None);
        assert_eq!(v["openSession"], false);
    }

    #[test]
    fn an_unset_broker_leaves_the_address_empty() {
        // Пустая строка читается агрегатором как «спроси свой конфиг» — так
        // себя вёл читатель до появления поля.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, false, "", &[], None);
        assert_eq!(v["mqttBase"], "");
        assert_eq!(v["focus"], false);
    }

    #[test]
    fn fingerprint_ignores_time() {
        // `generated` меняется на каждом такте. Отпечаток, включивший его, не
        // сэкономил бы ни одной записи, а выглядело бы это работающей
        // экономией.
        assert_eq!(
            fingerprint(&bound("ccfzf", 1_000), true),
            fingerprint(&bound("ccfzf", 90_000), true),
        );
    }

    #[test]
    fn fingerprint_notices_a_new_title() {
        assert_ne!(
            fingerprint(&bound("ccfzf", 1_000), true),
            fingerprint(&bound("other", 1_000), true),
        );
    }

    #[test]
    fn a_window_says_whether_it_is_minimized() {
        // Пикер по этому полю гасит строку и не зовёт её в раскладку, а сам
        // знать этого не может: окна видит только трекер.
        let open = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &[], None);
        assert_eq!(open["windows"][SID]["minimized"], false);
        let hidden =
            build_file(&bound_minimized("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &[], None);
        assert_eq!(hidden["windows"][SID]["minimized"], true);
    }

    #[test]
    fn fingerprint_notices_a_minimize() {
        // Расклад окон тот же, сменилась только свёрнутость. Не различи её
        // отпечаток — `should_write` отложила бы запись до `HEARTBEAT_MS`, и
        // строка в пикере гасла бы не тогда, когда человек свернул окно, а до
        // получаса спустя.
        assert_ne!(
            fingerprint(&bound("ccfzf", 1_000), true),
            fingerprint(&bound_minimized("ccfzf", 1_000), true),
        );
    }

    #[test]
    fn fingerprint_notices_a_focus_flip() {
        // Раскладка окон та же самая, меняется только умение поднимать окно —
        // ровно то, что происходит при потере и восстановлении связи с
        // брокером. Не различи отпечаток эти два случая, `should_write`
        // отложила бы запись файла до `HEARTBEAT_MS` (тридцать секунд), и на
        // живой проверке «выключи брокер — Enter снова открывает терминал»
        // это выглядело бы неработающей функцией, а не просто задержкой.
        assert_ne!(
            fingerprint(&bound("ccfzf", 1_000), true),
            fingerprint(&bound("ccfzf", 1_000), false),
        );
    }

    #[test]
    fn heartbeat_writes_even_when_nothing_changed() {
        // Читатель судит о живости по `generated` и только по нему. Без
        // сердцебиения отметка залипала бы у здорового трекера, и читатель
        // погасил бы пометки об окнах, которые открыты.
        assert!(!should_write("abc", Some("abc"), 1_000, 1_000 + HEARTBEAT_MS - 1, None, None));
        assert!(should_write("abc", Some("abc"), 1_000, 1_000 + HEARTBEAT_MS, None, None));
    }

    #[test]
    fn change_writes_at_once() {
        assert!(should_write("abc", Some("xyz"), 1_000, 1_001, None, None));
        assert!(should_write("abc", None, 0, 1, None, None), "первая запись обязана состояться");
    }

    #[test]
    fn a_narrow_print_ignores_a_look_at_the_window() {
        // То же правило и та же причина, что у Windows-трекера: focused_at
        // меняется на каждое переключение окна, и сигналь мы по нему — пикер
        // ходил бы по ssh десятки раз в минуту. Заголовок и терминал не входят
        // по той же мерке: это подпись и буква, а не «есть ли здесь окно».
        let a = bound("имя", 1_000);
        let mut b = bound("другой заголовок", 9_999);
        b.get_mut(SID).unwrap().focused_at_ms = 123;
        b.get_mut(SID).unwrap().app = "wezterm".to_string();
        assert_eq!(signal_print(&a, true), signal_print(&b, true));
    }

    #[test]
    fn a_narrow_print_notices_a_new_binding() {
        let a = bound("имя", 1_000);
        let mut b = bound("имя", 1_000);
        let mut second = b[SID].clone();
        second.session_id = "bbbbbbbb-1111-2222-3333-444444444444".to_string();
        b.insert(second.session_id.clone(), second);
        assert_ne!(signal_print(&a, true), signal_print(&b, true));
    }

    #[test]
    fn a_narrow_print_notices_a_minimized_window() {
        // Свёрнутое окно уходит из плитки, и снимок пикера обязан это знать.
        assert_ne!(
            signal_print(&bound("имя", 1_000), true),
            signal_print(&bound_minimized("имя", 1_000), true)
        );
    }

    #[test]
    fn a_narrow_print_notices_can_focus_flipping() {
        // От него зависит сама развилка Enter: выключился брокер — подъём окна
        // перестал быть возможен, а снимок пикера об этом не знает.
        let a = bound("имя", 1_000);
        assert_ne!(signal_print(&a, true), signal_print(&a, false));
    }

    #[test]
    fn last_input_at_travels_in_seconds_when_known() {
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &[], Some(1_797_113_000));
        assert_eq!(v["lastInputAt"], 1_797_113_000_u64);
    }

    #[test]
    fn no_last_input_means_no_key() {
        // «Не знаю» читатель отличает от «давно не трогал» только по отсутствию
        // ключа, поэтому ни нуля, ни null здесь быть не должно.
        let v = build_file(&bound("ccfzf", 60_000), "mac-host", 7, 60_000, true, "", &[], None);
        assert!(v.get("lastInputAt").is_none());
    }

    #[test]
    fn last_input_at_is_now_minus_idle_in_seconds() {
        use std::time::Duration;
        assert_eq!(last_input_at(1_797_113_000_000, Some(Duration::from_millis(10_500))), Some(1_797_112_989));
        assert_eq!(last_input_at(1_797_113_000_000, Some(Duration::ZERO)), Some(1_797_113_000));
    }

    #[test]
    fn last_input_at_is_unknown_without_an_answer_or_a_sane_result() {
        use std::time::Duration;
        assert_eq!(last_input_at(1_797_113_000_000, None), None);
        // Простой больше возраста эпохи: вычитание насыщается, а отметка 0
        // ключом не становится - ровно как на Windows-стороне.
        assert_eq!(last_input_at(5_000, Some(Duration::from_secs(3600))), None);
    }

    #[test]
    fn last_input_does_not_touch_the_fingerprint() {
        // Отпечаток считается по раскладу и от отметки ввода не зависит по
        // построению: она меняется каждую секунду и ехать должна сердцебиением.
        let b = bound("ccfzf", 60_000);
        let a = fingerprint(&b, true);
        let _ = build_file(&b, "mac-host", 7, 60_000, true, "", &[], Some(1_797_113_999));
        assert_eq!(a, fingerprint(&b, true));
    }

    #[test]
    fn a_return_after_a_pause_is_written_at_once() {
        // Отметка ввода обогнала опубликованную на период сердцебиения: ждать
        // сердцебиения незачем, читатель считал бы человека отошедшим.
        let gap = HEARTBEAT_MS / 1000;
        assert!(should_write("abc", Some("abc"), 1_000, 1_001, Some(5_000 + gap), Some(5_000)));
        assert!(!should_write("abc", Some("abc"), 1_000, 1_001, Some(5_000 + gap - 1), Some(5_000)));
    }

    #[test]
    fn without_a_mark_on_either_side_the_heartbeat_decides() {
        assert!(!should_write("abc", Some("abc"), 1_000, 1_001, None, Some(5_000)));
        assert!(!should_write("abc", Some("abc"), 1_000, 1_001, Some(9_000), None));
        assert!(!should_write("abc", Some("abc"), 1_000, 1_001, None, None));
    }
}
