# P1.0.2 · Очистка продуктовой ветки после merge

Проверено 30 декабря 2026 года. Изменения подготовлены в рабочем дереве
`asset-cache`, без commit и push. P1.1 не начат; репозиторий `flc-assets` не создан.

## Ветки и выполненное слияние

| Ветка                   | Локальный SHA и SHA на origin              |
| ----------------------- | ------------------------------------------ |
| `asset-cache`           | `5b3d609e7204d05d3d223d1537642186c77c1046` |
| `poc/local-asset-cache` | `56bd484818219cc62e7cdb1186f113816f5e32dd` |
| `main`                  | `5dc6ebcbb54f0f74e177211ec6b938802426b3af` |

Удалённые вершины проверены через `git ls-remote origin` для этих трёх веток.
Родители merge `5b3d609` — продуктовая база
`51f0fe44f1bbf509165d5d8e7becb6c3eb586655` и снимок `56bd484`.
Дерево merge совпадает с деревом снимка: `git diff --exit-code 56bd484 HEAD`
завершился с кодом 0. До очистки рабочее дерево и индекс были чистыми.

Снимок остаётся вершиной локальной и удалённой PoC-веток и предком merge.
Повторное слияние, revert, изменение истории, переключение веток, commit и push
не выполнялись. `main` и `poc/local-asset-cache` не изменены; индекс не изменён.

## Состав и архитектурное решение

Изучены AGENTS.md, [POC_HANDOFF](POC_HANDOFF.md), [PRD](PRD.md),
[TECH_DESIGN](TECH_DESIGN.md), [план MVP](MVP_IMPLEMENTATION_PLAN.md),
инструкции Docker, исходники, манифесты, lock-файлы и CI.

Первоначальный handoff предусматривал выборочный перенос только трёх документов.
Фактически владелец выполнил полный merge. Текущее задание P1.0.2 явно требует
сохранить в продуктовой ветке также отчёты и согласованные SW/Revalidation-тесты.
Поэтому исходный handoff сохранён как исторический протокол; данный отчёт фиксирует
актуальный состав после merge. Требования PRD и архитектура MVP не изменены.

| Компоненты                                                                                              | Результат                                                                                                                                   |
| ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `src-tauri/src/poc/{body,diagnostics,loopback,mod,tests,webview2}.rs`                                   | Удалены: нативная подмена, конфигурация, loopback-стенд, диагностика и тесты interceptor                                                    |
| `src-tauri/tests/origin_research/{fixture.rs,main.rs,foundry.js,page.html,policy.html,public_image.js}` | Удалён временный стенд исследований нативного ответа и инициатора                                                                           |
| `src-tauri/src/lib.rs`                                                                                  | Восстановлен точно до базы `51f0fe4`: штатное открытие URL без промежуточного `about:blank`, PoC-конфигурации и регистрации перехвата       |
| `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`                                                          | Восстановлены точно до той же продуктовой базы                                                                                              |
| `.github/workflows/windows-baseline.yml`                                                                | Восстановлен базовый workflow: убраны input `poc_interception`, feature/debug-параметры, экспериментальные артефакты и test manifest из PoC |
| `dev-docs/PRODUCT_BRANCH_CLEANUP.md`                                                                    | Добавлен этот отчёт                                                                                                                         |

Сохранены без изменений:

- PRD, TECH_DESIGN, MVP_IMPLEMENTATION_PLAN и POC_HANDOFF; все шесть отчётов:
  POC_REPORT, WORKER_ORIGIN_RESEARCH, NATIVE_RESPONSE_SECURITY,
  BROWSER_CACHE_FEASIBILITY, SERVICE_WORKER_POC, CACHE_REVALIDATION_POC.
- Весь `experiments/modules/flc-sw-poc/`: манифест, диагностика, Gate 2–4,
  `sw.js`, `p04.js`, `revalidate.js`; `experiments/revalidation/{server,matrix}.js`.
- `experiments/proxy/Caddyfile` и `experiments/Measure-FlcMemory.ps1` как части
  воспроизводимого SW/Revalidation-стенда и методики измерений.
- Dockerfile, Compose, Dev Container, DEVELOPMENT.md, AGENTS.md,
  Windows baseline overlay, остальные workflows, MIT и атрибуция.
- Frontend, функции FLC, runtime по ОС, настройки приложения и capabilities.

Все оставшиеся `experiments/` используются только как исследовательские тесты.
Включая исходный Gate 2 с подменой без актуализации, они не импортируются
приложением и не включаются в frontend build или baseline artifact.
Инструкции нативных исследований в сохранённых отчётах относятся к
[снимку 56bd484](https://github.com/KirKozyrev/flc-ic/tree/56bd484818219cc62e7cdb1186f113816f5e32dd),
а не к очищенной продуктовой рабочей копии.

Исправление Windows test manifest не переносилось отдельно: handoff требует
сначала воспроизвести его необходимость на продуктовых Windows-тестах.
Такой запуск в этой задаче не выполнялся. Это остаётся риском следующего Windows CI.

## Зависимости и отсутствие лишнего кода

Удалён feature `poc-interception`, прямые опциональные Windows-зависимости
`webview2-com =0.39.1`, `windows =0.62.2`, `tokio =1.54.1` и dev-зависимость
`tempfile =3.27.0`. Из записи приложения `flc` в Cargo.lock удалены только эти
четыре ссылки. Версии пакетов и остальные записи lock-файла не изменены.
Библиотеки остаются транзитивными зависимостями исходного Tauri/runtime;
удалять их записи из lock-файла нельзя. `package.json` и `bun.lock` не изменены.

Cargo metadata подтвердил отсутствие features и этих четырёх прямых зависимостей
у `flc`. Сравнение с `51f0fe4` для `src`, `src-tauri`, `package.json`, `bun.lock`,
`.github`, `compose.yaml`, `docker`, `.devcontainer`, `LICENSE.md` пустое.
Тем самым исходный код приложения и инфраструктура возвращены к продуктовой базе
без переноса изменений из новой upstream-ветки.

Поиск `poc-interception`, `poc_interception`, `origin_research`, `mod poc`,
`poc::`, `register_before_navigation`, `flc-sw-poc`, `?p04` в `src`,
`src-tauri/src`, Cargo.toml, `.github` и заново собранном `build/` не дал совпадений.
Экспериментальная подмена не стала продуктовым SW: реализация MVP не выполнялась.

## Команды и результаты

Все Bun/Rust-команды выполнены через `docker compose exec -T dev`.
Использован существующий image и named volumes; зависимости на Windows не
устанавливались. Изначально сервис был остановлен, запущен через
`docker compose up -d dev`. `docker compose config --quiet` прошёл.

| Команда внутри `dev`                                                                        | Результат                                                                                                |
| ------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `bun install --frozen-lockfile`                                                             | PASS, 183 installs / 218 packages, без изменений                                                         |
| `bun run build` до очистки                                                                  | PASS, проверка исходного frontend baseline                                                               |
| `cargo check --locked --manifest-path src-tauri/Cargo.toml` до очистки                      | PASS                                                                                                     |
| `bun run check` после очистки                                                               | PASS, 0 ошибок и предупреждений                                                                          |
| `bun run lint`                                                                              | FAIL на Prettier: 75 файлов; ESLint в цепочке не запускался                                              |
| `bunx --no-install prettier --list-different .`                                             | Те же 75 файлов; `git diff --exit-code HEAD -- <список>` подтвердил, что все они не менялись при очистке |
| `bunx --no-install eslint .`                                                                | PASS, отдельный запуск полного ESLint                                                                    |
| `bunx --no-install eslint experiments/modules/flc-sw-poc experiments/revalidation`          | PASS                                                                                                     |
| `bun run build` после очистки                                                               | PASS, статический frontend заново создан в `build/`                                                      |
| `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`                                 | PASS                                                                                                     |
| `cargo check --locked --manifest-path src-tauri/Cargo.toml`                                 | PASS                                                                                                     |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml`                                  | PASS, 0 тестов в lib/main/doc harness; прежние 13 Linux-тестов удалены вместе с нативным PoC             |
| `cargo metadata --locked --no-deps --format-version 1 --manifest-path src-tauri/Cargo.toml` | PASS, проверен прямой граф приложения                                                                    |
| `git diff --check` на хосте                                                                 | PASS                                                                                                     |

Часть первых вызовов Docker и `git ls-remote` блокировалась sandbox-доступом;
повторные запуски с разрешённым доступом завершились успешно. Попытка
`git restore --worktree` не смогла создать `.git/index.lock`; четыре файла
восстановлены чтением `git show 51f0fe4:<path>` и записью только рабочего дерева.
Итоговое равенство с базой проверено отдельно. Обхода проверок и изменения
настроек безопасности или Git не было.

Полный lint остаётся незелёным. Число 75 описывает текущий checkout; историческое
число 65 из P0.4 не выдаётся за результат этой задачи. Массовое форматирование
не выполнялось. Новые поведенческие тесты не добавлены: задача удаляет отдельный
эксперимент и восстанавливает проверяемую базу, не вводит новое поведение.

Windows MSVC/EXE, WebView2, Linux CEF GUI и ручные Foundry-сценарии не запускались.
Браузерная матрица P0.4 с полным перезапуском и измерениями сети не повторялась;
исходники и её исторические результаты сохранены, ESLint не заменяет её исполнение.
Новых замеров байтов и времени загрузки сцены нет. Влияние на вход, WebSocket,
сцены и инкогнито проверено сравнением исходников с базой, но не runtime-прогоном.

## Приёмка и следующий шаг

Очистка рабочего дерева выполнена: нативные компоненты и их параметры удалены,
согласованные материалы сохранены, snapshot доступен, версии зависимостей
сохранены, доступные Docker-проверки выполнены. Регрессий по check/build/Cargo/ESLint
не обнаружено; полного подтверждения отсутствия runtime-регрессий нет.

Ветка подготовлена к отдельному решению владельца о начале P1.1 после принятия
этого diff. Это не готовый MVP и не разрешение на выпуск: остаются baseline lint,
Windows CI (включая риск test manifest) и ручная проверка штатной игры.
Существующий основной updater и идентичность upstream не менялись; для передачи
baseline EXE сохраняется изолирующий overlay, для продукта остаются работы плана MVP.

Следующий шаг — проверить и подтвердить коммит очистки, затем отдельно согласовать
P1.1. Рекомендуемое сообщение коммита:

```text
chore: remove native PoC experiments from asset-cache
```
