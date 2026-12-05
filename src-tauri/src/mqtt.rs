//! Подписка на просьбы: поднять окно, вернуть в непрочитанное.
//!
//! Слушает сам трей, а не пикер и не команда по ssh. Причин три, и все три
//! оплачены на выкатке первого этапа: ssh-сессия живёт в фоновом домене
//! безопасности и до графической не достаёт; подъём из пикера стоил бы второго
//! разрешения Accessibility на бинарь, который пересобирается чаще; а реестр
//! окон (`AXUIElement`) не `Send` и живёт в потоке трекера.
//!
//! Отсюда и форма: свой поток на соединение, канал наружу, исполняет просьбу
//! поток трекера.

use mwm_core::config::MqttConfig;
use mwm_core::mwm_log;
use mwm_core::request::{command_from_topic, parse_request, Request};
use rumqttc::tokio_rustls::rustls::{ClientConfig, RootCertStore};
use rumqttc::{Client, Event, MqttOptions, Packet, QoS, TlsConfiguration, Transport};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

/// Пауза перед новой попыткой соединения. Брокер может лежать сколько угодно,
/// а трекер обязан продолжать публиковать окна: без паузы отказ соединения
/// крутился бы в горячем цикле и съел бы такт.
const RETRY: Duration = Duration::from_secs(5);

pub struct Link {
    live: Arc<AtomicBool>,
}

impl Link {
    /// Установлено ли соединение прямо сейчас.
    ///
    /// По этому ответу трекер объявляет `focus` в файле окон. Объявить умение
    /// поднимать окно, не имея транспорта, значит подарить человеку молчащий
    /// Enter — а это хуже открытого терминала.
    pub fn is_live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }
}

/// Поднять подписку. Ненастроенный брокер — не отказ: канал просто молчит, а
/// `is_live()` всегда отвечает «нет».
///
/// Канал заводит не этот модуль: тот же конец нужен пунктам меню трея, а те
/// живут на главном потоке. Отсюда и `tx` в аргументах — подписка лишь один из
/// двух источников просьб.
pub fn spawn(cfg: &MqttConfig, tx: Sender<Request>) -> Link {
    let live = Arc::new(AtomicBool::new(false));
    if !cfg.is_configured() {
        return Link { live };
    }
    let worker_live = live.clone();
    let cfg = cfg.clone();
    std::thread::spawn(move || run(cfg, tx, worker_live));
    Link { live }
}

/// Транспорт соединения: открытый TCP или TLS.
///
/// Для TLS без `ca` — набор корней Mozilla, вшитый в бинарь (`webpki-roots`),
/// а не системное хранилище, которое берёт `TlsConfiguration::default()`: сбой
/// чтения хранилища у `rumqttc` кончается `expect`, то есть паникой потока.
/// Набор тот же, что у пикера, — один адрес брокера ведёт себя одинаково в
/// обеих программах.
///
/// С `ca` доверяем только ему, и нечитаемый файл — отказ: откат на общий набор
/// молча отменил бы то, ради чего файл назван.
fn transport(cfg: &MqttConfig) -> Result<Transport, String> {
    if !cfg.tls {
        return Ok(Transport::Tcp);
    }
    if !cfg.ca.is_empty() {
        let ca = std::fs::read(&cfg.ca).map_err(|e| format!("mqtt.ca {}: {e}", cfg.ca))?;
        return Ok(Transport::Tls(TlsConfiguration::Simple { ca, alpn: None, client_auth: None }));
    }
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Transport::Tls(TlsConfiguration::Rustls(Arc::new(config))))
}

fn run(cfg: MqttConfig, tx: Sender<Request>, live: Arc<AtomicBool>) {
    let base = cfg.base.clone();
    let filter = format!("{base}/#");
    loop {
        let mut opts = MqttOptions::new(format!("mwm-{}", std::process::id()), &cfg.host, cfg.port);
        opts.set_keep_alive(Duration::from_secs(30));
        if !cfg.user.is_empty() {
            opts.set_credentials(&cfg.user, &cfg.password);
        }
        // Внутри цикла, а не до него: файл `mqtt.ca`, появившийся позже,
        // подхватывается следующей попыткой, без перезапуска трекера.
        let transport = match transport(&cfg) {
            Ok(t) => t,
            Err(e) => {
                mwm_log!("mqtt transport failed: {e}");
                live.store(false, Ordering::Relaxed);
                std::thread::sleep(RETRY);
                continue;
            }
        };
        opts.set_transport(transport);
        let (client, mut connection) = Client::new(opts, 16);
        if let Err(e) = client.subscribe(&filter, QoS::AtMostOnce) {
            mwm_log!("subscribe failed: {e}");
            live.store(false, Ordering::Relaxed);
            std::thread::sleep(RETRY);
            continue;
        }
        for event in connection.iter() {
            match event {
                // Живым соединение считается с подтверждения брокера, а не с
                // вызова `Client::new`: тот возвращает клиент сразу, до всякой
                // сети, и по нему трекер объявил бы умение, которого нет.
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    live.store(true, Ordering::Relaxed);
                }
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    let payload = String::from_utf8_lossy(&p.payload).to_string();
                    let Some(command) = command_from_topic(&p.topic, &base) else { continue };
                    // Незнакомая команда — молчание: на своей базе может
                    // оказаться что угодно, и жалоба на каждое сообщение забила
                    // бы журнал.
                    let Some(req) = parse_request(command, &payload) else { continue };
                    if tx.send(req).is_err() {
                        // Читателя не стало — трекер остановлен, и держать
                        // соединение больше не для кого.
                        return;
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    mwm_log!("mqtt connection lost: {e}");
                    live.store(false, Ordering::Relaxed);
                    break;
                }
            }
        }
        live.store(false, Ordering::Relaxed);
        std::thread::sleep(RETRY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mwm_core::config::parse_config;

    fn mqtt_at(host: &str) -> MqttConfig {
        parse_config(&format!("mqtt:\n  host: \"{host}\"\n  base: home\n"), "mac-host").mqtt
    }

    #[test]
    fn plain_address_stays_on_tcp() {
        for host in ["broker.example", "mqtt://broker.example"] {
            assert!(matches!(transport(&mqtt_at(host)).unwrap(), Transport::Tcp), "{host}");
        }
    }

    #[test]
    fn tls_without_ca_trusts_the_bundled_roots() {
        assert!(matches!(
            transport(&mqtt_at("mqtts://broker.example")).unwrap(),
            Transport::Tls(TlsConfiguration::Rustls(_))
        ));
    }

    // С `ca` доверяем только ему, а нечитаемый файл — отказ: откат на общий
    // набор молча отменил бы то, ради чего файл назван.
    #[test]
    fn tls_with_ca_trusts_only_that_file() {
        let dir = std::env::temp_dir().join(format!("mwm-mqtt-ca-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ca = dir.join("ca.pem");
        std::fs::write(&ca, "-----BEGIN CERTIFICATE-----\n-----END CERTIFICATE-----\n").unwrap();
        let mut cfg = mqtt_at("mqtts://broker.example");
        cfg.ca = ca.to_string_lossy().into_owned();
        match transport(&cfg).unwrap() {
            Transport::Tls(TlsConfiguration::Simple { ca: pem, .. }) => {
                assert!(pem.starts_with(b"-----BEGIN CERTIFICATE-----"));
            }
            _ => panic!("ждали TLS с корнем из файла"),
        }
        cfg.ca = dir.join("missing.pem").to_string_lossy().into_owned();
        let err = transport(&cfg).err().expect("нечитаемый ca — отказ");
        assert!(err.contains("missing.pem"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
