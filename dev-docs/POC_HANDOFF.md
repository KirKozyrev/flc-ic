# P1.0.1 · Снимок P0.4 и перенос в asset-cache

**Подготовлено к подтверждению, 30 декабря 2026 года.** Родитель будущего снимка — `poc/local-asset-cache@5c0696b2c72430fcba60e999a3fe09d942cbc071`. Продуктовая база — `asset-cache@51f0fe44f1bbf509165d5d8e7becb6c3eb586655`. На момент проверки индекс чист, в локальной PoC-ветке уже есть один коммит сверх известного `origin/poc/local-asset-cache@cbd7404`. Сохранение снимка и перенос документации — два отдельных коммита.

## Что войдёт в снимок

| Состояние относительно HEAD | Файл                                           | Назначение                                                                        |
| --------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------- |
| Изменён                     | `dev-docs/PRD.md`                              | Согласованные рамки MVP и граница P1.6                                            |
| Изменён                     | `dev-docs/TECH_DESIGN.md`                      | Доставка через SW, проверка версии и решения по итогам Windows-пробы              |
| Новый                       | `dev-docs/CACHE_REVALIDATION_POC.md`           | Исторические результаты P0.4, команды воспроизведения Edge и ручной серии Foundry |
| Новый                       | `dev-docs/MVP_IMPLEMENTATION_PLAN.md`          | Согласованный план разработки, включая минимальную интеграцию в P1.1              |
| Новый                       | `dev-docs/POC_HANDOFF.md`                      | Состав передачи, повторная проверка и команды для владельца                       |
| Изменён                     | `experiments/modules/flc-sw-poc/sw.js`         | Выбор обработчика P0.4 через `?p04` с сохранением Gate 2                          |
| Новый                       | `experiments/modules/flc-sw-poc/p04.js`        | Ручная регистрация, команды и проверка состояния                                  |
| Новый                       | `experiments/modules/flc-sw-poc/revalidate.js` | Условный GET, проверка локального тела, обновление и обработка ошибок             |
| Новый                       | `experiments/revalidation/matrix.js`           | Сценарии, проверки статусов, SHA, количества сетевых тел и рестарта               |
| Новый                       | `experiments/revalidation/server.js`           | Локальный HTTP-стенд для вариантов ответов и учёта байтов                         |

Уже в родителе снимка есть [отчёт четырёх Gate](SERVICE_WORKER_POC.md), `experiments/modules/flc-sw-poc/{module.json,diagnose.js,gate2.js,gate3.js,gate4.js}`, `experiments/proxy/Caddyfile` и `experiments/Measure-FlcMemory.ps1`. Там же находятся Cargo-тесты и конфигурация изолированного Windows EXE. Эти файлы наследуются новым коммитом. Отдельно добавлять их в индекс не требуется.

### Условия воспроизведения

1. Использовать версию исходников по полному SHA снимка, Docker Compose `dev`, Windows, Edge и выделенный экземпляр Foundry v14. Для игровой серии нужен FLC-IC с WebView2, отдельный профиль и две тестовые сцены. Сервер слушает 30000, Caddy — только loopback:30001, временный сервис матрицы — только loopback:30003. Настройки Caddy и команда с digest образа приведены в [P0.3.4](SERVICE_WORKER_POC.md).
2. Оригинал A хранит владелец тестового стенда вне Git. Нужен **тот же публичный PNG** размером 7 181 байт, 379 × 263, SHA-256 `0be39df4e3baa0ca31f5fb383ec5b0346e45e14f97f140eb04f175097ab4a251`. Источник действующего стенда — анонимный GET `http://localhost:30001/maps/server-test.png`. Для переноса на другой ПК сохранить этот оригинал отдельно в наборе данных стенда и заново опубликовать на выделенном Foundry под тем же путём. Для игровой замены достаточно второй разрешённой версии PNG с другими байтами и валидатором. Исторический замер 2 126 Б относится к конкретной замене G. Тело B для синтетической матрицы — встроенная тестовая константа PNG 1 × 1. В Git не входят мир, изображения сцены или сессии игроков. Одна копия репозитория без внешнего оригинала и Foundry не воспроизводит исходные измерения.
3. Из каталога модуля в снимке развернуть статические файлы на выделенном Foundry. Проверить, что `sw.js?p04` возвращает 200, JS и `Service-Worker-Allowed: /game`. Запустить Edge на `/game` с новым профилем. Сохранить результат `complete: matrix`, полностью завершить этот экземпляр Edge, открыть `/game?restart` с тем же профилем и получить `complete: reopen`. Полная процедура и порядок остановки стенда приведены в [P0.4](CACHE_REVALIDATION_POC.md).
4. Для проверки реальной сцены использовать ручную серию из того же отчёта. Отдельно записать видимость фона и байты Caddy. Переигровка синтетической матрицы может идти без входа в мир. Валидатор берётся из фактического серверного ответа для подлинного тела.

### Проверки этой подготовки

- Для контроля комплектности в одноразовом контейнере создан чистый экспорт `git archive HEAD` и поверх добавлены только десять файлов из перечня. Bun запустил сервис из экспортированного дерева. В новом профиле Edge прошла 21 проверка основной серии и ещё одна после полного перезапуска, всего 22 проверки для 12 сценариев. Получены `complete: matrix` и `complete: reopen`. Сервису понадобился только документированный внешний стенд с оригинальным PNG. Тестовые контейнер и профиль убраны.
- Из источников рабочей копии запущен временный сервис P0.4. На Windows в Edge 159.0.4402.78 прошли все 12 сценариев, включая полный перезапуск с тем же профилем, отказы, Vary, повреждение и шесть одновременных читателей. Получены обе отметки завершения. Сверены размер и SHA исходника A, содержимое опубликованных `module.json`, `sw.js`, `p04.js`, `revalidate.js` с репозиторием (с учётом окончаний строк) и заголовок scope. `caddy validate` прошёл. Временный контейнер и профиль Edge убраны. Ручная серия в игровом окне в этой итерации не повторялась; четыре PASS в Foundry относятся к оригинальному отчёту.
- В существующем Compose-окружении прошли `bun run check` (0 ошибок и предупреждений), `bun run build`, ESLint пяти JS-файлов P0.4, `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, `cargo check --offline --locked --manifest-path src-tauri/Cargo.toml`, `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml` (13 тестов Linux). Windows-релиз и новый EXE для этой JS-матрицы не собирались.
- Список файлов сравнен с HEAD и `asset-cache`, включая неотслеживаемые пути. В текстах проверены маркеры токенов, private key, реальные значения заголовков, подписанные URL, userinfo, приватные адреса и абсолютные пути хоста. Разобраны совпадения: отрицательный URL-тест с фиктивными данными, публичный идентификатор сборки Common Controls и демонстрационный путь в историческом отчёте. Настройки стенда используют loopback, `host.docker.internal` и путь журнала внутри контейнера. В списке снимка не обнаружены секреты, личные данные, игровые ресурсы, архивы, локальные конфиги, HAR, профили или сборочные результаты. Проверка охватывает содержимое снимка и дельту PoC относительно продуктовой базы, без аудита всей истории upstream.

Полный `bun run lint` завершился с кодом 1 на Prettier в 65 файлах. Такое же число замечаний записано в P0.4. Целевой Prettier для плана и этой инструкции прошёл. `git diff --check` прошёл, манифесты и lock-файлы совпадают с HEAD. Без изменения Git проверены синтаксис трёх блоков PowerShell, соответствие десяти путей рабочему дереву и разрешимость ссылок после подстановки SHA снимка (20 ссылок на отчёты).

## Что переносится в asset-cache

Для первого продуктового коммита выбран перенос трёх документов. Пути ниже заданы от корней соответствующих веток. Пути к отчётам в продуктовых документах будут привязаны к полному SHA снимка. Отчёт и соответствующая версия его исполняемых файлов таким образом остаются рядом.

| Источник в снимке PoC                 | Цель в asset-cache                    | Назначение                                     | Способ                                                                  | Рефакторинг   |
| ------------------------------------- | ------------------------------------- | ---------------------------------------------- | ----------------------------------------------------------------------- | ------------- |
| `dev-docs/PRD.md`                     | `dev-docs/PRD.md`                     | Актуальные требования вместо исходной редакции | Выборочное восстановление файла из снимка, закрепление ссылок на отчёты | Только ссылки |
| `dev-docs/TECH_DESIGN.md`             | `dev-docs/TECH_DESIGN.md`             | Архитектура MVP и границы исследований         | Аналогично PRD                                                          | Только ссылки |
| `dev-docs/MVP_IMPLEMENTATION_PLAN.md` | `dev-docs/MVP_IMPLEMENTATION_PLAN.md` | Порядок разработки и приёмки                   | Добавление из снимка, закрепление ссылок                                | Только ссылки |

**Остальные компоненты.** У следующих строк нет целевого файла в этом коммите. Позднейшее использование явно отделено от операций ниже.

| Источник                                                                                                                                       | Где использовать                                                            | Способ и необходимость переработки                                                                                                                                                                                   |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dev-docs/{POC_REPORT,WORKER_ORIGIN_RESEARCH,NATIVE_RESPONSE_SECURITY,BROWSER_CACHE_FEASIBILITY,SERVICE_WORKER_POC,CACHE_REVALIDATION_POC}.md` | Ссылки из трёх продуктовых документов                                       | Хранить оригиналы на SHA PoC, без копирования и переработки. Настоящая инструкция также остаётся со снимком.                                                                                                         |
| `experiments/revalidation/{server,matrix}.js`                                                                                                  | Позднее в `flc-assets/tests/`                                               | В P1.2 выделить переносимые сценарии, проверки байтов и рестарта. Переработать привязку к одному PNG, портам и тестовым командам; сохранить исходную матрицу для сравнения.                                          |
| `experiments/modules/flc-sw-poc/{module.json,p04.js,revalidate.js,sw.js}`                                                                      | Позднее в `flc-assets/module/{module.json,scripts/bootstrap.js,sw.js,lib/}` | В P1.1 и P1.2 использовать подтверждённое поведение при реализации против контракта. Нужны привязка подключения, потоки, поколения, отключение и политика доступа. Экспериментальный runtime целиком остаётся в PoC. |
| `experiments/modules/flc-sw-poc/{diagnose,gate2,gate3,gate4}.js`, `experiments/Measure-FlcMemory.ps1`, `experiments/proxy/Caddyfile`           | Стенд PoC                                                                   | Только воспроизведение и методики измерений. Для документации хостинга позже описать минимальный заголовок на пути продуктового SW.                                                                                  |
| `src-tauri/src/poc/`, `src-tauri/tests/origin_research/`, нативные изменения `src-tauri/src/lib.rs`, `src-tauri/{Cargo.toml,Cargo.lock}`       | Только PoC                                                                  | Исключены вместе с `poc-interception`, прямыми экспериментальными зависимостями и изменением навигации.                                                                                                              |
| Дельта `.github/workflows/windows-baseline.yml`                                                                                                | Только PoC на этом шаге                                                     | Оставить продуктовый workflow базовой ветки. Исправление test manifest из `44ac9cb` оценить отдельно, если проблему воспроизведут продуктовые Windows-тесты.                                                         |
| `AGENTS.md`, `dev-docs/DEVELOPMENT.md`, `compose.yaml`, `src-tauri/tauri.windows-baseline.conf.json`, Bun/Cargo lock-файлы продуктовой базы    | Уже в `asset-cache` по исходным путям                                       | Перенос не требуется. Запуск P1.1 будет отдельной задачей.                                                                                                                                                           |

## Git-команды после подтверждения

PowerShell, из корня репозитория. Блоки используют одну сессию. В первом создаётся локальный снимок, во втором — продуктовый коммит. Публикация указана отдельно. Проверки ветки, базы и состава индекса останавливают команды при расхождении.

### 1. Сохранить PoC

```powershell
function Invoke-TransferGit {
    & git @args
    if ($LASTEXITCODE -ne 0) { throw "Git завершился с кодом $LASTEXITCODE" }
}
$pocBranch = 'poc/local-asset-cache'
$productBase = '51f0fe44f1bbf509165d5d8e7becb6c3eb586655'
$pocParent = '5c0696b2c72430fcba60e999a3fe09d942cbc071'
$productFiles = @(
    'dev-docs/PRD.md'
    'dev-docs/TECH_DESIGN.md'
    'dev-docs/MVP_IMPLEMENTATION_PLAN.md'
)
$snapshotFiles = $productFiles + @(
    'dev-docs/CACHE_REVALIDATION_POC.md'
    'dev-docs/POC_HANDOFF.md'
    'experiments/modules/flc-sw-poc/sw.js'
    'experiments/modules/flc-sw-poc/p04.js'
    'experiments/modules/flc-sw-poc/revalidate.js'
    'experiments/revalidation/matrix.js'
    'experiments/revalidation/server.js'
)
if ((Invoke-TransferGit branch --show-current) -ne $pocBranch -or
    (Invoke-TransferGit rev-parse HEAD) -ne $pocParent) { throw 'Изменилась база PoC' }
if (Invoke-TransferGit diff --cached --name-only) { throw 'В индексе уже есть изменения' }
Invoke-TransferGit status --short --branch --untracked-files=all
Invoke-TransferGit add -- @snapshotFiles
if (Compare-Object ($snapshotFiles | Sort-Object) (@(Invoke-TransferGit diff --cached --name-only) | Sort-Object)) {
    throw 'Состав снимка расходится с перечнем'
}
Invoke-TransferGit diff --cached --check
Invoke-TransferGit diff --cached --stat
Invoke-TransferGit commit -m 'test(poc): preserve P0.4 revalidation evidence and approved MVP plan'
$snapshot = Invoke-TransferGit rev-parse HEAD
Write-Output "PoC snapshot: $snapshot"
```

### 2. Перенести документы на согласованную базу

После отдельного разрешения на переключение и продуктовый коммит. Ссылки GitHub на новый SHA станут доступны другим участникам после публикации PoC. До этого отчёты доступны локально через `git show` по тому же SHA.

```powershell
if ((Invoke-TransferGit branch --show-current) -ne $pocBranch -or
    (Invoke-TransferGit rev-parse HEAD) -ne $snapshot -or
    (Invoke-TransferGit rev-parse asset-cache) -ne $productBase) { throw 'Изменились ветки' }
if (Invoke-TransferGit status --porcelain --untracked-files=all) { throw 'Есть несохранённые файлы' }
Invoke-TransferGit switch asset-cache
Invoke-TransferGit restore "--source=$snapshot" --staged --worktree -- @productFiles
$reports = @(
    'POC_REPORT.md', 'WORKER_ORIGIN_RESEARCH.md', 'NATIVE_RESPONSE_SECURITY.md',
    'BROWSER_CACHE_FEASIBILITY.md', 'SERVICE_WORKER_POC.md', 'CACHE_REVALIDATION_POC.md'
)
$prefix = "https://github.com/KirKozyrev/flc-ic/blob/$snapshot/dev-docs/"
foreach ($file in $productFiles) {
    $path = (Resolve-Path -LiteralPath $file).Path
    $content = [IO.File]::ReadAllText($path)
    foreach ($report in $reports) {
        $pattern = '\]\(' + [regex]::Escape($report) + '(?=[)#])'
        $content = [regex]::Replace($content, $pattern, ('](' + $prefix + $report))
    }
    [IO.File]::WriteAllText($path, $content, [Text.UTF8Encoding]::new($false))
}
Invoke-TransferGit add -- @productFiles
if (Compare-Object ($productFiles | Sort-Object) (@(Invoke-TransferGit diff --cached --name-only) | Sort-Object)) {
    throw 'Продуктовый diff должен содержать ровно три документа'
}
Invoke-TransferGit diff --cached --check
Invoke-TransferGit diff --cached --stat
Invoke-TransferGit commit -m 'docs: adopt the approved Windows MVP plan' -m "Research snapshot: $snapshot"
Invoke-TransferGit diff --name-status $productBase HEAD
Invoke-TransferGit status --short --branch
```

### 3. Опубликовать только после разрешения на push

```powershell
Invoke-TransferGit push origin refs/heads/poc/local-asset-cache:refs/heads/poc/local-asset-cache
Invoke-TransferGit push origin refs/heads/asset-cache:refs/heads/asset-cache
```
