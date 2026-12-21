# macos-windows-manager

Оконный трекер claude-wt для macOS: привязывает окна терминалов к сессиям по
заголовкам, отдаёт список агрегатору `ccfzf`, раскладывает и поднимает окна по
просьбе пикера. Приложение — Tauri 2, только значок в строке меню. Начинать с
[README.md](README.md).

Подробные правила и факты - `claude-wt kb search <что>`, карта - `claude-wt kb toc`; команды нет - читай `docs/`.

## Сборка и тесты

```
cargo test -p mwm-core     # вся логика трекера, идёт на любой машине
cargo test --workspace     # плюс тесты оболочки; проходит и на Linux
cargo build --release      # само приложение, на маке
```

`crates/mwm-core` не знает ни про macOS, ни про Tauri — новую логику класть туда:
в `src-tauri` её нечем проверить, кроме живого мака. CI тесты не гоняет
(`release.yml` только собирает релиз по тегу), так что гонять их до PR.

## Выкатка

Скрипт `data/scripts/deploy-mac.sh` лежит вне git: он знает имена хостов и пути
конкретной установки.

```
MWM_HOST=<ssh host> MWM_BRANCH=<ветка> ./data/scripts/deploy-mac.sh
```

Уезжает только запушенное, ветка по умолчанию — `master`. Доехало, если последняя
строка вывода — `deployed to <host>`; одному коду выхода не верить. Подробности —
[docs/deploy.md](docs/deploy.md).

## Правила, за которые уже заплачено

- **Репозиторий публичный.** Имена машин, хосты и IP не писать; в примерах —
  заглушки вроде `broker.example`.
- **Без разрешения Accessibility файл окон не пишется вовсе.** Пустой файл значил
  бы «окон нет» и погасил бы пометки трекеров других машин.
- **`mqtt.base` трекера — полный префикс вместе с `/windows`**, а у пикера —
  голый префикс машины. Скопированное значение подпишет мак на чужие топики.
- **Список `terminals` из конфига заменяет умолчание, а не дополняет его.** Окна
  терминала вне списка трекер не видит и об этом молчит.

Остальное — в [docs/lessons-learned.md](docs/lessons-learned.md): **открывай
раздел по теме до правки, а не после**.

## Где читать подробности

| Задача касается | Прочитай | Код |
|---|---|---|
| привязки окон к сессиям, заголовков терминалов | `docs/lessons-learned.md`, «Tracking and titles» | `crates/mwm-core/src/{tracker,index,title,diag}.rs` |
| файла окон и его доставки на агрегатор, двух агрегаторов | `docs/lessons-learned.md`, «Publishing and MQTT», «Two aggregators» | `crates/mwm-core/src/publish.rs`, `src-tauri/src/{deliver,dump}.rs` |
| MQTT, просьб пикера, `focus: false` на живом брокере | `docs/deploy.md`, «MQTT configuration»; `docs/lessons-learned.md`, «`focus` stays false on a live broker» | `crates/mwm-core/src/request.rs`, `src-tauri/src/mqtt.rs` |
| раскладок: плитка, каскад, свёрнутые окна, `claude-place` | `docs/layouts.md` | `crates/mwm-core/src/{layout,geometry}.rs` |
| подъёма окон, всего, что трогает macOS | `docs/lessons-learned.md`, «Raising windows» | `src-tauri/src/ax.rs` |
| меню трея, строки состояния | `docs/tray.md` | `src-tauri/src/main.rs`, `crates/mwm-core/src/status.rs` |
| окна настроек, записи `config.yaml`, тумблеров | `docs/settings.md` | `frontend/settings.html`, `src-tauri/src/config_file.rs`, `crates/mwm-core/src/config.rs` |
| запомненных мест окон и снимков раскладки | `docs/deploy.md`, «State files» | `crates/mwm-core/src/{state,snapshots}.rs` |
| разрешений и подписи кода | `docs/lessons-learned.md`, «Signing and permissions» | `crates/mwm-core/src/permissions.rs` |
| автозапуска, `launchctl` | `docs/launchagent.md`; `docs/lessons-learned.md`, «launchd and deploy» | — |
| сборки, штампа в трее, проверки «доехало ли» | `docs/deploy.md`; `docs/lessons-learned.md`, «Packaging and build system» | `src-tauri/build.rs` |
| changelog и релиза | `docs/changelog.md` | `cliff.toml`, `.github/workflows/release.yml` |
| что осталось сделать | `docs/TODO.md` | — |

## Что держать в синхроне

- Версия — в `Cargo.toml` (`[workspace.package]`) и `src-tauri/tauri.conf.json`,
  плюс `Cargo.lock`; тег сверяет `scripts/check-version.sh vX.Y.Z`.
- Новый ключ конфига — в `config.example.yml`. Терминалы по умолчанию —
  `default_terminals()` и тот же список в образце.
- Поля файла окон читает [ccfzf-picker](https://github.com/popstas/ccfzf-picker),
  команды `claude-focus`, `claude-session-unread`, `claude-place` общие с
  [windows11-manager](https://github.com/popstas/windows11-manager): переименование
  молча ломает другую сторону.
- `README.md` — по-английски, `README_ru.md` — подробнее и по-русски; `docs/`
  повторяет часть его разделов. Правя факт, поправить все копии.
- Коммиты — conventional (`feat:`, `fix:`, `docs:`): без префикса в changelog не
  попадут. `CHANGELOG.md` руками не править.
