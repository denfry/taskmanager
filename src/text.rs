//! Every string the interface shows, in one place, so taskmanager can be translated without hunting through the code.
//! (rustyfiles writes `t!("<Turkish>")` with English in `i18n_en.rs`; whether its add-ons must do the same is an open
//! question for its maintainer, so the strings wait here until that is settled.)

pub const APP_NAME: &str = "Task Manager";

// Pages
pub const TAB_PROCESSES: &str = "Процессы";
pub const TAB_PERFORMANCE: &str = "Производительность";
pub const TAB_STARTUP: &str = "Автозагрузка";
pub const TAB_SERVICES: &str = "Службы";

pub fn not_built_yet(page: &str) -> String {
    format!("Вкладка «{page}» ещё не реализована")
}

// Sidebar cards
pub const CARD_CPU: &str = "ЦП";
pub const CARD_MEMORY: &str = "Память";
pub const CARD_DISK: &str = "Диск";
pub const CARD_NETWORK: &str = "Сеть";
pub const CARD_GPU: &str = "ГП";

// Performance page
pub const NO_DATA: &str = "Нет данных";
pub const CPU_FREQUENCY: &str = "Частота";
pub const UPTIME: &str = "Время работы";
pub const MEM_IN_USE: &str = "Используется";
pub const MEM_AVAILABLE: &str = "Доступно";
pub const MEM_COMMITTED: &str = "Выделено";
pub const MEM_CACHED: &str = "Кэшировано";

pub fn detail(label: &str, value: &str) -> String {
    format!("{label}: {value}")
}

/// A chart point's age in the tooltip: "−12 с".
pub fn seconds_ago(n: usize) -> String {
    format!("−{n} с")
}

// Elevation
pub const RUN_AS_ADMIN: &str = "Запустить как администратор";
pub const ADMIN: &str = "Администратор";
pub const ELEVATION_CANCELLED: &str = "Запуск от имени администратора отменён";

// Status line
pub const COLLECTING: &str = "Сбор данных…";

pub fn processes_count(n: usize) -> String {
    format!("Процессов: {n}")
}

pub fn threads_count(value: &str) -> String {
    format!("Потоков: {value}")
}

/// taskmanager's own cost, shown so its frugality can be checked at a glance.
pub fn own_usage(cpu: &str, memory: &str) -> String {
    format!("taskmanager: {cpu} ЦП, {memory}")
}

pub fn stale_data(secs: u64) -> String {
    format!("Данные не обновлялись {secs} с: система отвечает медленно")
}

pub fn collect_time(ms: u32) -> String {
    format!("сбор {ms} мс")
}

// Processes table
pub const COL_NAME: &str = "Имя";
pub const COL_PID: &str = "PID";
pub const COL_CPU: &str = "ЦП";
pub const COL_MEMORY: &str = "Память";
pub const COL_IO: &str = "I/O";
/// The I/O column's header tooltip: the counters Windows keeps per process are not disk-only.
pub const COL_IO_TOOLTIP: &str =
    "Чтение и запись в секунду через файлы, устройства и каналы: не только диск";
pub const COL_NETWORK: &str = "Сеть";
/// A value taskmanager does not collect (yet): shown honestly instead of an invented number.
pub const NO_VALUE: &str = "—";

// Processes toolbar and menus
pub const SEARCH_PLACEHOLDER: &str = "Поиск по имени или PID";
pub const MODE_LIST: &str = "Список";
pub const MODE_TREE: &str = "Дерево";
pub const MODE_APPS: &str = "Приложения";
pub const OPEN_LOCATION: &str = "Расположение";
pub const OPEN_FILE_LOCATION: &str = "Открыть расположение файла";
pub const END_TREE: &str = "Завершить дерево";
pub const END_PROCESS_TREE: &str = "Завершить дерево процессов";
pub const END_TASK: &str = "Завершить задачу";
pub const END_APP: &str = "Завершить все процессы приложения";

// Ending processes
pub const END: &str = "Завершить";
pub const CANCEL: &str = "Отмена";
pub const UNSAVED_DATA_LOST: &str = "Несохранённые данные в этих программах будут потеряны.";
pub const ALREADY_ENDED_ALL: &str = "Процессы уже завершились";
pub const RESTART_AS_ADMIN_HINT: &str =
    " Перезапустите taskmanager от имени администратора (кнопка внизу боковой панели).";

pub fn already_ended(name: &str) -> String {
    format!("«{name}» уже завершился")
}

pub fn confirm_end_process(name: &str, pid: u32) -> String {
    format!("Завершить «{name}» (PID {pid})?")
}

pub fn confirm_end_app(name: &str, count: usize) -> String {
    format!("Завершить все процессы «{name}» ({count})?")
}

pub fn confirm_end_tree(name: &str, count: usize) -> String {
    format!("Завершить «{name}» и дочерние процессы ({count} всего)?")
}

pub fn ended_count(n: usize) -> String {
    format!("Завершено процессов: {n}")
}

pub fn pid_label(pid: u32) -> String {
    format!("PID {pid}")
}

pub fn could_not_end(name: &str, why: &str) -> String {
    format!("Не удалось завершить «{name}»: {why}.")
}

pub fn still_running(n: usize) -> String {
    format!(" Ещё не завершено: {n}.")
}

pub fn ended_too(n: usize) -> String {
    format!(" Завершено: {n}.")
}

pub fn path_hidden(name: &str) -> String {
    format!(
        "Путь к файлу «{name}» недоступен: Windows не даёт его прочитать без прав администратора"
    )
}

pub fn explorer_failed(err: &str) -> String {
    format!("Не удалось открыть Проводник: {err}")
}

// Why a process could not be ended
pub const KILL_GONE: &str = "процесс уже завершился";
pub const KILL_REUSED: &str = "процесс уже завершился, его PID занят другим процессом";
pub const KILL_ACCESS_DENIED: &str = "нет прав — нужен запуск от имени администратора";
pub const KILL_PROTECTED: &str = "системный процесс, его завершение остановит Windows";

// Units
pub const UNIT_B: &str = "Б";
pub const UNIT_KB: &str = "КБ";
pub const UNIT_MB: &str = "МБ";
pub const UNIT_GB: &str = "ГБ";
/// Appended to a size unit for a rate: "МБ" + "/с".
pub const PER_SECOND: &str = "/с";
