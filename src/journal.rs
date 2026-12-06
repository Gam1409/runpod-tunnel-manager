#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}
impl Level {
    pub fn index(self) -> usize {
        match self {
            Self::Info => 1,
            Self::Warning => 2,
            Self::Error => 3,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Error => "ERROR",
        }
    }
}
pub struct Entry {
    pub time: String,
    pub message: String,
    pub level: Level,
}
impl Entry {
    pub fn new(message: String, level: Level) -> Self {
        Self {
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            message,
            level,
        }
    }
}
pub fn classify(s: &str) -> Level {
    let s = s.to_ascii_lowercase();
    if s.contains("not enough free gpus on the host") {
        return Level::Warning;
    }
    if s.split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .any(|w| {
            w[0] == "http"
                && w[1]
                    .parse::<u16>()
                    .is_ok_and(|code| (400..600).contains(&code))
        })
    {
        return Level::Error;
    }
    if [
        "failed",
        "error",
        "cannot ",
        "denied",
        "invalid",
        "not found",
        "refused",
        "unauthorized",
        "timed out",
        "occupied",
        "host key verification",
    ]
    .iter()
    .any(|p| s.contains(p))
    {
        Level::Error
    } else if [
        "retry limit",
        "not ready",
        "unavailable",
        "inspect",
        "disconnected",
    ]
    .iter()
    .any(|p| s.contains(p))
    {
        Level::Warning
    } else {
        Level::Info
    }
}
pub fn localized(s: &str, lang: crate::i18n::Language) -> &str {
    if lang != crate::i18n::Language::Russian {
        return s;
    }
    match s{
 "Host key verification failed. Automatic reconnect paused; verify the host key before reconnecting."=>"Проверка ключа SSH-хоста не пройдена. Автоподключение остановлено; проверьте ключ хоста перед подключением.",
 "SSH configuration access failed. Automatic reconnect paused."=>"Не удалось прочитать конфигурацию SSH. Автоматические повторные подключения остановлены.",
 "SSH host key approved."=>"Ключ SSH-хоста подтверждён.",
 "Sending paid start request..."=>"Отправка запроса платного запуска…",
 "Pod list refreshed."=>"Список Pods обновлён.",
 "Ready. Refresh Pods to begin."=>"Готово. Обновите список Pods.",
 "Settings saved."=>"Настройки сохранены.",
 "Disconnected. GPU billing is not stopped."=>"Туннели отключены. Оплата GPU не остановлена.",
 "Retry limit reached. Inspect the journal."=>"Лимит попыток исчерпан. Проверьте журнал.",
 "Resolving fresh Pod address..."=>"Получение актуального адреса Pod…",
 "SSH process started. Checking services..."=>"SSH запущен. Проверяем сервисы…",
 "API credential saved."=>"API-ключ сохранён.",
 "Cannot save API credential."=>"Не удалось сохранить API-ключ.",
 "Stop request accepted. Verify refreshed status."=>"Запрос остановки принят. Проверьте статус Pod.",
 "Bootstrap complete. Verify direct host key before connecting."=>"Настройка SSH завершена. Проверьте ключ хоста перед подключением.",
 "Start request accepted. Pod status: STARTING"=>"Запрос запуска принят. Pod запускается.",
 "Start request accepted. Pod status: PROVISIONING"=>"Запрос запуска принят. Выделяются ресурсы.",
 "Start request accepted. Pod status: RUNNING"=>"Запрос запуска принят. Pod запущен.",
 "Pod is no longer eligible to start. Refresh its status."=>"Запуск сейчас недоступен. Обновите статус Pod.",
 "Pod compute rate increased. Refresh and confirm the new price."=>"Тариф увеличился. Обновите данные и подтвердите новую цену.",
 "Key name already exists."=>"Ключ с таким именем уже существует.",
 "SSH key imported."=>"SSH-ключ импортирован.",
 "Expected OpenSSH private key"=>"Ожидается приватный ключ OpenSSH.",
 "Invalid OpenSSH private key"=>"Некорректный приватный ключ OpenSSH.",
 "Selected public key has no matching private key"=>"Рядом с выбранным .pub не найден приватный ключ.",
 "Public and private keys do not match"=>"Публичный и приватный ключи не соответствуют друг другу.",
 "Invalid companion public key"=>"Некорректный файл публичного ключа.",
 "Cannot read companion public key"=>"Не удалось прочитать файл публичного ключа.",
 "Cannot read private key file"=>"Не удалось прочитать файл приватного ключа.",
 "Key name already exists"=>"Ключ с таким названием уже существует.",
 "Invalid key name"=>"Недопустимое название ключа.",
 "Credential vault unavailable"=>"Хранилище учётных данных Windows недоступно.",
 "Cannot save key (credential vault size limit or access error)"=>"Не удалось сохранить ключ: ограничение размера или доступа хранилища Windows.",
 "Encrypted key: load it into the system SSH agent interactively"=>"Ключ защищён паролем. Загрузите его в системный SSH-агент интерактивно.",
 "Unsupported SSH key algorithm"=>"Неподдерживаемый тип SSH-ключа.",
 "SSH agent is running and has keys"=>"SSH-агент работает, ключи загружены.",
 "SSH agent is running, no keys loaded"=>"SSH-агент работает, но ключи ещё не загружены.",
 "SSH agent unavailable; start OpenSSH Authentication Agent"=>"SSH-агент недоступен. Запустите службу OpenSSH Authentication Agent.",
 "Cannot launch ssh-add; install Windows OpenSSH Client"=>"Не удалось запустить ssh-add. Установите клиент OpenSSH для Windows.",
 "Selected key loaded into SSH agent"=>"Выбранный ключ загружен в SSH-агент.",
 "SSH agent check timed out"=>"Истекло время проверки SSH-агента.",
 "Saved SSH key not found"=>"Сохранённый ключ не найден.",
 "Invalid saved public key"=>"Некорректный сохранённый публичный ключ.",
 "Cannot delete saved key"=>"Не удалось удалить сохранённый ключ.",
 "ssh-add failed: check agent service or encrypted key; load passphrase-protected keys interactively"=>"Не удалось загрузить ключ: проверьте службу агента или пароль ключа.",
 "Cannot launch ssh-add; enable Windows OpenSSH Authentication Agent"=>"Не удалось запустить ssh-add. Включите службу OpenSSH Authentication Agent.",
 "Cannot request administrator privileges"=>"Не удалось запросить права администратора.",
 "SSH agent start failed or UAC was cancelled"=>"Не удалось запустить SSH-агент или запрос UAC отменён.",
 "SSH agent start timed out; check the service manually"=>"Время запуска SSH-агента истекло. Проверьте службу вручную.",
 _=>s}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn severity() {
        assert_eq!(classify("SSH failed"), Level::Error);
        assert_eq!(classify("Retry limit reached"), Level::Warning);
        assert_eq!(classify("Pod list refreshed."), Level::Info);
    }
    #[test]
    fn translation() {
        assert_eq!(
            localized("Pod list refreshed.", crate::i18n::Language::Russian),
            "Список Pods обновлён."
        );
        assert_eq!(
            localized("unknown detail", crate::i18n::Language::Russian),
            "unknown detail"
        );
    }
}

#[cfg(test)]
mod http_tests {
    use super::*;
    #[test]
    fn http_errors_have_correct_level() {
        assert_eq!(
            classify(
                "Start HTTP 400 Bad Request: There are not enough free GPUs on the host machine"
            ),
            Level::Warning
        );
        assert_eq!(
            classify("Start HTTP 400 Bad Request: Invalid state"),
            Level::Error
        );
        assert_eq!(classify("RunPod API HTTP 403 Forbidden"), Level::Error);
    }
}
