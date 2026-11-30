//! Настройки трекера.

/// Брокер, через который приезжают просьбы о подъёме окна и о пометке
/// непрочитанным.
///
/// Пароль живёт здесь, а не приезжает откуда-то ещё: у трея нет ни фронтенда,
/// ни аргументов командной строки, а argv виден в списке процессов.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MqttConfig {
    /// Голое имя брокера: схема и порт из `mqtt.host` сюда не доезжают, их
    /// разбирает `parse_address`.
    pub host: String,
    pub port: u16,
    /// `mqtts://` в адресе. Голое имя — открытый текст, как было до TLS:
    /// машина в домашней сети ходит к брокеру напрямую, и ей ничего не меняется.
    pub tls: bool,
    /// Путь к PEM-файлу корня, которому одному и доверять. Пусто — набор
    /// корней Mozilla, вшитый в бинарь (см. `transport` в `src-tauri/src/mqtt.rs`).
    pub ca: String,
    pub user: String,
    pub password: String,
    /// Префикс топиков этой машины. Подписка идёт на `<base>/#`.
    pub base: String,
}

impl MqttConfig {
    /// Настроен, если известны и адрес, и префикс: без второго подписываться
    /// некуда, а угадывать чужой префикс нельзя. То же правило, что у
    /// `Broker::is_configured` в пикере.
    pub fn is_configured(&self) -> bool {
        !self.host.is_empty() && !self.base.is_empty()
    }
}

/// Что трекеру разрешено делать.
///
/// Всё включено по умолчанию, и это не вкусовщина: блока `features:` нет ни в
/// одном конфиге, который уже лежит на маках, и появление флагов не имеет права
/// ничего у них выключить.
#[derive(Debug, Clone, PartialEq)]
pub struct Features {
    /// Ставить ли появившееся окно на запомненное место.
    pub placement: bool,
    /// Вести ли снимки раскладки.
    pub snapshots: bool,
    /// Исполнять ли просьбы, приехавшие по MQTT.
    pub requests: bool,
    /// Считать ли, что агрегатор есть и на этой машине.
    ///
    /// Включённый, он добавляет по половинке с каждой стороны: индекс сессий
    /// читается ещё и из местного дампа, а файл окон кладётся ещё и рядом с
    /// собой — туда, где его прочтёт местный агрегатор. Половинки поодиночке
    /// бесполезны, поэтому выключатель один: индекс без местной публикации
    /// привязал бы сессию, чьё окно никто не увидит, а публикация без индекса
    /// записала бы файл, в котором местных сессий нет.
    ///
    /// Умолчание `true` ничего не стоит машине без местного агрегатора: дампа
    /// там нет, значит и индекс пуст, а лишний файл окон читать некому.
    pub local_source: bool,
    /// Раскладывать ли свёрнутые окна.
    ///
    /// Выключенный убирает свёрнутое окно из плитки и каскада — и только
    /// оттуда: сессия за ним жива, пункт меню остаётся, и читатель файла окон
    /// про неё знает. Разложить свёрнутое нечем — на экране его нет, — а
    /// клетку сетки оно заняло бы, и соседи ужались бы ради пустого места.
    ///
    /// Умолчание `true` — прежнее поведение: до этого флага раскладка брала
    /// все ведомые окна подряд.
    pub show_minimized: bool,
}

impl Default for Features {
    fn default() -> Self {
        Self {
            placement: true,
            snapshots: true,
            requests: true,
            local_source: true,
            show_minimized: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Машина, где живут сессии и агрегатор. Умолчания нет намеренно.
    pub ssh_host: String,
    /// Каталог файлов трекеров на той машине.
    pub remote_dir: String,
    /// Имя этой машины — то самое, которое человек пишет в `windowHost`
    /// конфига пикера. По нему пикер решает, поднимать ли окно.
    pub host: String,
    /// Bundle id приложений, чьи окна считаются терминалами.
    pub terminals: Vec<String>,
    pub tick_ms: u64,
    /// Срок годности индекса сессий. Ходить за дампом на каждом такте незачем:
    /// заголовок меняется на каждый ответ агента, а дамп и так отстаёт.
    pub dump_cache_ms: u64,
    /// Брокер просьб. Пустой блок значит «просьб не будет», и тогда трекер не
    /// объявляет умения поднимать окно.
    pub mqtt: MqttConfig,
    /// Где лежат слоты сессий. Не рядом с конфигом намеренно: конфиг человек
    /// правит руками, состояние пишет машина, и соседство приглашает спутать
    /// резервную копию одного с рабочим файлом другого.
    pub state_path: String,
    pub snapshots_path: String,
    pub snapshots_keep: usize,
    pub snapshots_debounce_ms: u64,
    /// Выключатели фич. Пустой блок значит «всё включено».
    pub features: Features,
}

/// Терминалы, чьи окна считаются терминалами, пока человек не сказал иначе.
///
/// Список один и живёт здесь: разойдись он с копией, часть проверок доказывала
/// бы умолчание, которого нет. Не названного здесь терминала трекер не видит
/// вовсе — `list_windows` перебирает только приложения из этого списка, — и
/// отказ этот молчащий: окна нет ни в файле, ни в логе. Так пропал WezTerm,
/// на который пикер переехал раньше трекера.
pub fn default_terminals() -> Vec<String> {
    vec![
        "net.kovidgoyal.kitty".to_string(),
        "com.mitchellh.ghostty".to_string(),
        "com.googlecode.iterm2".to_string(),
        "com.github.wez.wezterm".to_string(),
    ]
}

/// Разобранный `mqtt.host`.
#[derive(Debug, Default)]
struct Address {
    host: String,
    tls: bool,
    port: Option<u16>,
}

/// `mqtt.host` → адрес брокера: голое имя, `mqtt://имя[:порт]` или
/// `mqtts://имя[:порт]`.
///
/// Схема нужна ради машины вне дома: брокер выставлен наружу только через TLS,
/// а у голого имени схемы нет. Правило одно на всю связку — пикер
/// (`parse_address` в его `mqtt.rs`), windows11-manager и windows-mqtt, — и
/// расходиться им нельзя: один конфиг брокера у человека переписывается из
/// одной программы в другую. До 2026-11-29 трекер схемы не знал вовсе и
/// отдавал строку `mqtts://…:8883` сокету как имя хоста — молчаливый
/// `Network timeout` каждые десять секунд.
///
/// `None` — форма, которую мы не понимаем: чужая схема, логин в адресе, путь,
/// негодный порт. Брокер тогда выключен, а не подключён «как получилось».
fn parse_address(raw: &str) -> Option<Address> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let (tls, rest) = match raw.find("://") {
        None => (false, raw),
        Some(i) => match raw[..i].to_ascii_lowercase().as_str() {
            "mqtt" => (false, &raw[i + 3..]),
            "mqtts" => (true, &raw[i + 3..]),
            _ => return None,
        },
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => (host, Some(port.parse::<u16>().ok().filter(|p| *p != 0)?)),
        None => (rest, None),
    };
    let bad = |c: char| c.is_whitespace() || "/@?#:[]".contains(c);
    if host.is_empty() || host.contains(bad) {
        return None;
    }
    Some(Address { host: host.to_string(), tls, port })
}

/// Разобрать конфиг, подставив умолчания всему, чего в нём нет.
///
/// Испорченный файл стоит настроек, а не запуска: трекер без настроек хотя бы
/// скажет об этом в трее, а не поднявшийся не скажет ничего.
///
/// Парсит каждое поле независимо: если одно поле неправильного типа, остальные
/// остаются нетронутыми, только это поле получает умолчание.
pub fn parse_config(text: &str, hostname: &str) -> Config {
    // `HOME` на маке выставлен всегда — в отличие от Windows, где `load_config`
    // в пикере знает про запасной `USERPROFILE`. Пустая строка дала бы
    // относительный путь, и это заметили бы на первом же запуске: файл лёг бы
    // рядом с бинарём.
    let home = std::env::var("HOME").unwrap_or_default();

    // Разобрать документ один раз в Value; если текст не парсится, использовать пустой mapping.
    let value: serde_yaml::Value = serde_yaml::from_str(text)
        .unwrap_or(serde_yaml::Value::Mapping(serde_yaml::Mapping::new()));

    let map = match value {
        serde_yaml::Value::Mapping(m) => m,
        _ => serde_yaml::Mapping::new(),
    };

    // Читать каждое поле независимо по ключам.
    let ssh_host = map
        .get("sshHost")
        .and_then(|v| v.as_str())
        .or_else(|| map.get("ssh_host").and_then(|v| v.as_str()))
        .unwrap_or_default()
        .to_string();

    let remote_dir = map
        .get("remoteDir")
        .and_then(|v| v.as_str())
        .unwrap_or("~/.ccfzf/windows")
        .to_string();

    let host = map
        .get("windowHost")
        .and_then(|v| v.as_str())
        .filter(|h| !h.trim().is_empty())
        .unwrap_or(hostname)
        .to_string();

    let terminals = map
        .get("terminals")
        .and_then(|v| v.as_sequence())
        .and_then(|seq| {
            let vec: Vec<String> = seq
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect();
            if vec.is_empty() {
                None
            } else {
                Some(vec)
            }
        })
        .unwrap_or_else(default_terminals);

    let tick_ms = map
        .get("tickMs")
        .and_then(|v| v.as_u64())
        .unwrap_or(1_000);

    let dump_cache_ms = map
        .get("dumpCacheMs")
        .and_then(|v| v.as_u64())
        .unwrap_or(15_000);

    // Блок читается по полям, как и всё остальное: опечатка в порту не должна
    // стоить адреса брокера. Отсутствующий или не-словарь блок даёт
    // выключенный брокер, а не отказ.
    let mqtt_map = map
        .get("mqtt")
        .and_then(|v| v.as_mapping())
        .cloned()
        .unwrap_or_default();
    let mqtt_text = |key: &str| {
        mqtt_map
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let field_port = mqtt_map
        .get("port")
        .and_then(|v| v.as_u64())
        .and_then(|v| u16::try_from(v).ok())
        .filter(|p| *p != 0);
    // Непонятый адрес — пустой хост, то есть выключенный брокер (см.
    // `parse_address`); порт тогда не важен, но остаётся осмысленным.
    let address = parse_address(&mqtt_text("host")).unwrap_or_default();
    let default_port = if address.tls { 8883 } else { 1883 };
    let mqtt = MqttConfig {
        host: address.host,
        // Порт из адреса старше поля `port`, поле — старше умолчания схемы.
        // Иначе `host: mqtts://…:8883` рядом со старым `port: 1883`, оставшимся
        // от открытого текста, увёл бы TLS на порт без TLS.
        port: address.port.or(field_port).unwrap_or(default_port),
        tls: address.tls,
        ca: mqtt_text("ca"),
        user: mqtt_text("user"),
        password: mqtt_map
            .get("password")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        base: mqtt_text("base").trim_end_matches('/').to_string(),
    };

    let state_map = map
        .get("state")
        .and_then(|v| v.as_mapping())
        .cloned()
        .unwrap_or_default();
    let state_text = |key: &str| {
        state_map.get(key).and_then(|v| v.as_str()).unwrap_or_default().trim().to_string()
    };
    let state_dir = format!("{home}/.local/state/macos-windows-manager");
    let state_path = {
        let p = state_text("path");
        if p.is_empty() { format!("{state_dir}/state.json") } else { p }
    };
    let snapshots_path = {
        let p = state_text("snapshotsPath");
        if p.is_empty() { format!("{state_dir}/snapshots.json") } else { p }
    };
    let snapshots_keep = state_map
        .get("keep")
        .and_then(|v| v.as_u64())
        .and_then(|v| usize::try_from(v).ok())
        .filter(|v| *v > 0)
        .unwrap_or(crate::snapshots::KEEP);
    let snapshots_debounce_ms = state_map
        .get("debounceMs")
        .and_then(|v| v.as_u64())
        .unwrap_or(crate::snapshots::DEBOUNCE_MS);

    // Флаги читаются по одному, а не структурой целиком: нечитаемое значение
    // одного не должно включать обратно два соседних, которые человек выключил
    // осознанно.
    let features_map = map
        .get("features")
        .and_then(|v| v.as_mapping())
        .cloned()
        .unwrap_or_default();
    let flag = |key: &str| features_map.get(key).and_then(|v| v.as_bool()).unwrap_or(true);
    let features = Features {
        placement: flag("placement"),
        snapshots: flag("snapshots"),
        requests: flag("requests"),
        local_source: flag("localSource"),
        show_minimized: flag("showMinimized"),
    };

    Config {
        ssh_host,
        remote_dir,
        host,
        terminals,
        tick_ms,
        dump_cache_ms,
        mqtt,
        state_path,
        snapshots_path,
        snapshots_keep,
        snapshots_debounce_ms,
        features,
    }
}

/// Конфиг как его увидит окно настроек.
///
/// Ключи — те же, что читает `parse_config`, и круговой тест это сторожит:
/// окно показывает человеку действующие значения, и разъехавшееся имя ключа
/// означало бы, что показано не то, что подхвачено.
///
/// Пароля здесь нет намеренно. Он едет только в одну сторону — от человека в
/// файл; форма показывает пустое поле и шлёт его, лишь когда в него что-то
/// ввели.
pub fn to_json(cfg: &Config) -> serde_json::Value {
    // Схема возвращается в адрес: отдельного ключа у TLS в конфиге нет, и без
    // неё `mqtts://` прочитался бы обратно открытым текстом.
    let scheme = if cfg.mqtt.tls { "mqtts://" } else { "" };
    serde_json::json!({
        "sshHost": cfg.ssh_host,
        "remoteDir": cfg.remote_dir,
        "windowHost": cfg.host,
        "terminals": cfg.terminals,
        "tickMs": cfg.tick_ms,
        "dumpCacheMs": cfg.dump_cache_ms,
        "mqtt": {
            "host": format!("{scheme}{}", cfg.mqtt.host),
            "port": cfg.mqtt.port,
            "ca": cfg.mqtt.ca,
            "user": cfg.mqtt.user,
            "base": cfg.mqtt.base,
        },
        "state": {
            "path": cfg.state_path,
            "snapshotsPath": cfg.snapshots_path,
            "keep": cfg.snapshots_keep,
            "debounceMs": cfg.snapshots_debounce_ms,
        },
        "features": {
            "placement": cfg.features.placement,
            "snapshots": cfg.features.snapshots,
            "requests": cfg.features.requests,
            "localSource": cfg.features.local_source,
            "showMinimized": cfg.features.show_minimized,
        },
    })
}

/// Где лежит конфиг. Тот же вид пути, что у пикера, — человеку их настраивать
/// рядом.
pub fn config_path(home: &str) -> String {
    format!("{home}/.config/macos-windows-manager/config.yaml")
}

/// Дамп агрегатора этой машины — там, где его пишет сам агрегатор.
///
/// Своего ключа в конфиге у пути нет намеренно: это умолчание `ccfzf`
/// (`CCFZF_SESSIONS_FILE`), и второе место, где его можно назвать, разошлось
/// бы с первым молча — трекер читал бы файл, которого агрегатор не пишет.
pub fn local_dump_path(home: &str) -> String {
    format!("{home}/.ccfzf.sessions.json")
}

/// Каталог файлов трекеров на этой машине — умолчание `CCFZF_WINDOWS_DIR`.
///
/// Тот же `~/.ccfzf/windows`, что стоит умолчанием в `remoteDir`, но
/// разворачивается он здесь и от своего дома: `remoteDir` — путь на **чужой**
/// машине, и брать его для местной записи значило бы писать по тильде,
/// которую некому разворачивать.
pub fn local_windows_dir(home: &str) -> String {
    format!("{home}/.ccfzf/windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_cover_everything_but_the_ssh_host() {
        // Умолчания отвечают на вопрос «что делать, когда не сказали ничего».
        // У имени машины с сессиями ответа нет и быть не может — пустое поле
        // значит «настроить забыли», и трекер об этом скажет.
        let c = parse_config("", "mac-host");
        assert_eq!(c.ssh_host, "");
        assert_eq!(c.remote_dir, "~/.ccfzf/windows");
        assert_eq!(c.host, "mac-host", "имя своей машины берётся у системы");
        assert_eq!(c.tick_ms, 1_000);
        assert_eq!(c.dump_cache_ms, 15_000);
        // Список выписан здесь дословно, а не сверен с `default_terminals()`:
        // сверка с самой собой не доказала бы ничего, а терминал, выпавший из
        // умолчания, не виден трекеру вовсе и молча.
        assert_eq!(c.terminals, vec![
            "net.kovidgoyal.kitty".to_string(),
            "com.mitchellh.ghostty".to_string(),
            "com.googlecode.iterm2".to_string(),
            "com.github.wez.wezterm".to_string(),
        ]);
    }

    #[test]
    fn fields_are_read() {
        let c = parse_config(
            "sshHost: remote-host\nwindowHost: my-mac\nterminals:\n  - com.apple.Terminal\n",
            "mac-host",
        );
        assert_eq!(c.ssh_host, "remote-host");
        assert_eq!(c.host, "my-mac", "имя из конфига главнее системного");
        assert_eq!(c.terminals, vec!["com.apple.Terminal".to_string()]);
    }

    #[test]
    fn broken_config_is_defaults_not_a_crash() {
        // Испорченный конфиг стоит настроек, а не запуска: трекер без настроек
        // хотя бы скажет об этом в трее, а не поднявшийся не скажет ничего.
        let c = parse_config("sshHost: [unclosed\n\t\tnonsense", "mac-host");
        assert_eq!(c.host, "mac-host");
        assert_eq!(c.tick_ms, 1_000);
    }

    #[test]
    fn config_path_formats_correctly() {
        // Проверка пути к файлу конфига.
        let path = config_path("/home/user");
        assert_eq!(path, "/home/user/.config/macos-windows-manager/config.yaml");
    }

    #[test]
    fn numeric_and_remote_dir_fields_are_read() {
        // Проверка, что tickMs, dumpCacheMs и remoteDir читаются правильно.
        // Renaming #[serde(rename)] для этих полей должно сломать этот тест.
        let c = parse_config(
            "sshHost: remote-host\nremoteDir: /custom/path\ntickMs: 5000\ndumpCacheMs: 30000\n",
            "mac-host",
        );
        assert_eq!(c.remote_dir, "/custom/path", "remoteDir читается из remoteDir");
        assert_eq!(c.tick_ms, 5000, "tick_ms читается из tickMs");
        assert_eq!(c.dump_cache_ms, 30000, "dumpCacheMs читается из dumpCacheMs");
    }

    #[test]
    fn ssh_host_snake_case_alias_works() {
        // Проверка, что ssh_host (snake_case) тоже читается, если sshHost не задан.
        let c = parse_config(
            "ssh_host: snake-host\nwindowHost: my-mac\n",
            "mac-host",
        );
        assert_eq!(c.ssh_host, "snake-host", "ssh_host (snake_case) должен быть прочитан");
        assert_eq!(c.host, "my-mac");
    }

    #[test]
    fn ssh_host_camel_case_takes_precedence() {
        // Проверка, что sshHost (camelCase) главнее ssh_host.
        let c = parse_config(
            "sshHost: camel-host\nssh_host: snake-host\n",
            "mac-host",
        );
        assert_eq!(c.ssh_host, "camel-host", "sshHost должен быть главнее ssh_host");
    }

    #[test]
    fn empty_window_host_falls_back_to_system_hostname() {
        // Проверка, что пустой windowHost не используется и берётся имя системы.
        let c = parse_config(
            "sshHost: remote-host\nwindowHost: \"\"\n",
            "system-hostname",
        );
        assert_eq!(c.host, "system-hostname", "пустой windowHost должен быть проигнорирован");
    }

    #[test]
    fn empty_terminals_list_falls_back_to_defaults() {
        // Проверка, что пустой список терминалов используется по умолчанию.
        let c = parse_config(
            "sshHost: remote-host\nterminals: []\n",
            "mac-host",
        );
        assert_eq!(c.terminals, default_terminals(),
            "пустой список терминалов должен быть заменён на умолчания");
    }

    #[test]
    fn ssh_host_survives_wrong_typed_field() {
        // Проверка, что валидный sshHost не теряется, если другое поле неправильного типа.
        // Это тест per-field parsing: terminals неправильного типа не должен повредить sshHost.
        let c = parse_config(
            "sshHost: remote-host\nterminals: \"not-a-list\"\n",
            "mac-host",
        );
        assert_eq!(c.ssh_host, "remote-host", "sshHost должен выжить при ошибке в другом поле");
        assert_eq!(c.terminals, default_terminals(),
            "неправильно типизированное поле terminals должно получить умолчание");
    }

    #[test]
    fn mqtt_block_is_read() {
        let c = parse_config(
            "sshHost: remote-host\nmqtt:\n  host: broker.lan\n  port: 8883\n  user: picker\n  password: secret\n  base: home/room/mac/windows\n",
            "mac-host",
        );
        assert_eq!(c.mqtt.host, "broker.lan");
        assert_eq!(c.mqtt.port, 8883);
        assert_eq!(c.mqtt.user, "picker");
        assert_eq!(c.mqtt.password, "secret");
        assert_eq!(c.mqtt.base, "home/room/mac/windows");
        assert!(c.mqtt.is_configured());
    }

    #[test]
    fn missing_mqtt_block_is_a_switched_off_broker() {
        // Трекер без брокера работает: он просто не объявляет умения поднимать
        // окно, и Enter на маке остаётся тем, чем был.
        let c = parse_config("sshHost: remote-host\n", "mac-host");
        assert!(!c.mqtt.is_configured());
        assert_eq!(c.mqtt.port, 1883, "порт по умолчанию нужен и выключенному");
    }

    #[test]
    fn mqtt_without_base_is_not_configured() {
        // Угадывать чужой префикс топиков нельзя: публиковать было бы некуда,
        // а выглядело бы это настроенным брокером.
        let c = parse_config("mqtt:\n  host: broker.lan\n", "mac-host");
        assert!(!c.mqtt.is_configured());
    }

    #[test]
    fn trailing_slash_in_base_is_cut() {
        // Топик склеивается как `<base>/claude-focus`; лишняя косая дала бы
        // двойную, и подписка разошлась бы с публикацией на один символ.
        let c = parse_config("mqtt:\n  host: broker.lan\n  base: home/room/mac/windows/\n", "mac-host");
        assert_eq!(c.mqtt.base, "home/room/mac/windows");
    }

    #[test]
    fn junk_in_one_mqtt_field_does_not_cost_the_others() {
        // То же правило, что и у остальных полей конфига: опечатка стоит поля,
        // а не всех настроек.
        let c = parse_config(
            "mqtt:\n  host: broker.lan\n  port: \"не число\"\n  base: home/room/mac/windows\n",
            "mac-host",
        );
        assert_eq!(c.mqtt.host, "broker.lan");
        assert_eq!(c.mqtt.port, 1883);
        assert!(c.mqtt.is_configured());
    }

    fn mqtt_at(host: &str, port: Option<u16>) -> MqttConfig {
        let port = port.map(|p| format!("  port: {p}\n")).unwrap_or_default();
        parse_config(&format!("mqtt:\n  host: \"{host}\"\n{port}  base: home\n"), "mac-host").mqtt
    }

    #[test]
    fn bare_host_stays_plain_text() {
        let m = mqtt_at("broker.example", None);
        assert_eq!((m.host.as_str(), m.port, m.tls), ("broker.example", 1883, false));
    }

    #[test]
    fn mqtts_scheme_turns_tls_on_with_its_port() {
        let m = mqtt_at("mqtts://broker.example", None);
        assert_eq!((m.host.as_str(), m.port, m.tls), ("broker.example", 8883, true));
        let m = mqtt_at("mqtt://broker.example", None);
        assert_eq!((m.host.as_str(), m.port, m.tls), ("broker.example", 1883, false));
    }

    // Ровно так был записан конфиг на маке 2026-11-29: новый адрес со схемой и
    // портом, рядом — старый `port: 1883` от открытого текста.
    #[test]
    fn port_in_address_beats_the_port_field() {
        let m = mqtt_at("mqtts://broker.example:8883", Some(1883));
        assert_eq!((m.host.as_str(), m.port, m.tls), ("broker.example", 8883, true));
        let m = mqtt_at("mqtts://broker.example", Some(9883));
        assert_eq!(m.port, 9883, "поле порта старше умолчания схемы");
    }

    #[test]
    fn unknown_address_forms_disable_the_broker() {
        for bad in [
            "ws://broker.example",
            "mqtts://user:secret@broker.example",
            "mqtts://broker.example/path",
            "mqtts://broker.example?x=1",
            "mqtts://broker.example:99999",
            "mqtts://broker.example:0",
            "mqtts://broker.example:port",
            "mqtts://",
            "broker example",
        ] {
            assert!(!mqtt_at(bad, None).is_configured(), "{bad} не должен включать брокер");
        }
    }

    #[test]
    fn ca_path_is_read_as_text() {
        let c = parse_config(
            "mqtt:\n  host: mqtts://broker.example\n  base: home\n  ca: \" /etc/ca.pem \"\n",
            "mac-host",
        );
        assert_eq!(c.mqtt.ca, "/etc/ca.pem");
    }

    #[test]
    fn ssh_host_survives_a_broken_mqtt_block() {
        let c = parse_config("sshHost: remote-host\nmqtt: \"not-a-map\"\n", "mac-host");
        assert_eq!(c.ssh_host, "remote-host");
        assert!(!c.mqtt.is_configured());
    }

    #[test]
    fn state_paths_have_defaults() {
        // Трекер обязан работать с конфигом, в котором про состояние не сказано
        // ни слова: этап 3 добавил файлы, а конфиги у людей остались прежние.
        let c = parse_config("sshHost: remote-host\n", "mac-host");
        assert!(c.state_path.ends_with("macos-windows-manager/state.json"), "{}", c.state_path);
        assert!(c.snapshots_path.ends_with("macos-windows-manager/snapshots.json"), "{}", c.snapshots_path);
        assert_eq!(c.snapshots_keep, 20);
        assert_eq!(c.snapshots_debounce_ms, 60_000);
    }

    #[test]
    fn state_paths_can_be_moved() {
        let c = parse_config(
            "state:\n  path: /tmp/s.json\n  snapshotsPath: /tmp/snap.json\n  keep: 3\n  debounceMs: 5000\n",
            "mac-host",
        );
        assert_eq!(c.state_path, "/tmp/s.json");
        assert_eq!(c.snapshots_path, "/tmp/snap.json");
        assert_eq!(c.snapshots_keep, 3);
        assert_eq!(c.snapshots_debounce_ms, 5_000);
    }

    #[test]
    fn junk_in_one_state_field_does_not_cost_the_others() {
        // То же правило, что у остальных полей конфига: опечатка стоит поля, а
        // не всех настроек.
        let c = parse_config("state:\n  path: /tmp/s.json\n  keep: \"не число\"\n", "mac-host");
        assert_eq!(c.state_path, "/tmp/s.json");
        assert_eq!(c.snapshots_keep, 20);
    }

    #[test]
    fn features_are_all_on_when_the_block_is_missing() {
        // Конфиги, которые уже лежат на маках, обязаны вести себя ровно как
        // раньше: блока `features:` в них нет и не будет, пока человек его не
        // напишет.
        let c = parse_config("sshHost: remote-host\n", "mac-host");
        assert_eq!(
            c.features,
            Features {
                placement: true,
                snapshots: true,
                requests: true,
                local_source: true,
                show_minimized: true,
            }
        );
    }

    #[test]
    fn features_are_read() {
        let c = parse_config(
            "features:\n  placement: false\n  snapshots: false\n  requests: false\n  localSource: false\n  showMinimized: false\n",
            "mac-host",
        );
        assert_eq!(
            c.features,
            Features {
                placement: false,
                snapshots: false,
                requests: false,
                local_source: false,
                show_minimized: false,
            }
        );
    }

    #[test]
    fn junk_in_one_feature_does_not_cost_the_others() {
        // То же правило, что у остальных полей конфига: опечатка стоит поля, а
        // не всех настроек. Выключить человек хотел одно, и выключиться должно
        // ровно одно.
        let c = parse_config("features:\n  placement: \"нет\"\n  snapshots: false\n", "mac-host");
        assert!(c.features.placement, "нечитаемый флаг остаётся включённым");
        assert!(!c.features.snapshots);
        assert!(c.features.requests);
        assert!(c.features.show_minimized);
    }

    #[test]
    fn features_not_a_mapping_leaves_everything_on() {
        let c = parse_config("features: \"да\"\n", "mac-host");
        assert_eq!(c.features, Features::default());
    }

    #[test]
    fn to_json_uses_the_keys_parse_config_reads() {
        // Круговой тест: окно настроек показывает `to_json`, а трекер читает
        // `parse_config`. Разойдись они в имени хоть одного ключа — окно
        // показывало бы не то, что подхвачено, и заметить это можно было бы
        // только глазами на маке.
        let src = parse_config(
            "sshHost: remote-host\nremoteDir: /custom\nwindowHost: my-mac\ntickMs: 5000\ndumpCacheMs: 30000\nterminals:\n  - com.apple.Terminal\nmqtt:\n  host: broker.lan\n  port: 8883\n  user: picker\n  base: home/room/mac/windows\nfeatures:\n  snapshots: false\n",
            "mac-host",
        );
        let text = serde_yaml::to_string(&to_json(&src)).unwrap();
        assert_eq!(parse_config(&text, "mac-host"), src);
    }

    #[test]
    fn to_json_keeps_the_tls_address() {
        let src = parse_config(
            "mqtt:\n  host: mqtts://broker.example:9883\n  port: 1883\n  ca: /etc/ca.pem\n  base: home\n",
            "mac-host",
        );
        let text = serde_yaml::to_string(&to_json(&src)).unwrap();
        assert_eq!(parse_config(&text, "mac-host"), src);
    }

    #[test]
    fn to_json_never_carries_the_password() {
        // Пароль уезжает в окно настроек только в одну сторону — от человека к
        // файлу. Показать его форме значило бы разложить его по webview и по
        // истории IPC ради поля, которое и так не показывается.
        let c = parse_config("mqtt:\n  host: broker.lan\n  password: secret\n", "mac-host");
        let text = serde_json::to_string(&to_json(&c)).unwrap();
        assert!(!text.contains("secret"), "{text}");
    }
}
