#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Level{Info,Warning,Error}
impl Level{
 pub fn index(self)->usize{match self{Self::Info=>1,Self::Warning=>2,Self::Error=>3}}
 pub fn label(self)->&'static str{match self{Self::Info=>"INFO",Self::Warning=>"WARN",Self::Error=>"ERROR"}}
}
pub struct Entry{pub time:String,pub message:String,pub level:Level}
impl Entry{pub fn new(message:String,level:Level)->Self{Self{time:chrono::Local::now().format("%H:%M:%S").to_string(),message,level}}}
pub fn classify(s:&str)->Level{
 let s=s.to_ascii_lowercase();
 if ["failed","error","cannot ","denied","invalid","not found","refused","unauthorized","timed out","occupied","host key verification"].iter().any(|p|s.contains(p)){Level::Error}
 else if ["retry limit","not ready","unavailable","inspect","disconnected"].iter().any(|p|s.contains(p)){Level::Warning}
 else{Level::Info}
}
pub fn localized(s:&str,ru:bool)->&str{if !ru{return s}match s{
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
 _=>s}}
#[cfg(test)]mod tests{use super::*;#[test]fn severity(){assert_eq!(classify("SSH failed"),Level::Error);assert_eq!(classify("Retry limit reached"),Level::Warning);assert_eq!(classify("Pod list refreshed."),Level::Info);}#[test]fn translation(){assert_eq!(localized("Pod list refreshed.",true),"Список Pods обновлён.");assert_eq!(localized("unknown detail",true),"unknown detail");}}
