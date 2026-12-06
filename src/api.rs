use reqwest::blocking::Client as Http;
use serde_json::{json, Value};
use std::time::Duration;
const BASE: &str = "https://api.runpod.io/v2";
#[derive(Clone, Debug)]
pub struct Pod {
    pub id: String,
    pub name: String,
    pub status: String,
    pub cost: f64,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub actions: Vec<String>,
    pub gateway: Option<String>,
}
impl Pod {
    pub fn can_start(&self) -> bool {
        self.status == "EXITED" && self.actions.iter().any(|a| a == "start")
    }
}
pub struct Client {
    http: Http,
    key: zeroize::Zeroizing<String>,
    base: String,
}
impl Client {
    pub fn new(key: &str) -> Result<Self, String> {
        if key.trim().is_empty() {
            return Err("RunPod API key required".into());
        }
        Ok(Self {
            http: Http::builder()
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(40))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| "HTTP initialization failed")?,
            key: zeroize::Zeroizing::new(key.trim().to_owned()),
            base: BASE.into(),
        })
    }
    pub fn pods(&self) -> Result<Vec<Pod>, String> {
        let mut out = vec![];
        let mut cursor: Option<String> = None;
        for _ in 0..100 {
            let mut req = self
                .http
                .get(format!("{}/pods", self.base))
                .bearer_auth(&*self.key)
                .query(&[("limit", "100")]);
            if let Some(c) = &cursor {
                req = req.query(&[("cursor", c.as_str())]);
            }
            let r = req.send().map_err(|_| "RunPod API connection failed")?;
            if !r.status().is_success() {
                return Err(format!("RunPod API HTTP {}", r.status()));
            }
            let v: Value = r.json().map_err(|_| "Invalid RunPod response")?;
            for row in v["pods"].as_array().ok_or("Unknown Pod response format")? {
                out.push(parse_pod(row)?);
            }
            if !v["pagination"]["hasNextPage"].as_bool().unwrap_or(false) {
                return Ok(out);
            }
            let next = v["pagination"]["nextCursor"]
                .as_str()
                .ok_or("Missing pagination cursor")?
                .to_owned();
            if cursor.as_ref() == Some(&next) {
                return Err("Repeated pagination cursor".into());
            }
            cursor = Some(next);
        }
        Err("Too many Pod pages".into())
    }
    pub fn pod(&self, id: &str) -> Result<Pod, String> {
        if !valid_id(id) {
            return Err("Invalid Pod ID".into());
        }
        let r = self
            .http
            .get(format!("{}/pods/{id}", self.base))
            .bearer_auth(&*self.key)
            .send()
            .map_err(|_| "Pod lookup failed")?;
        if !r.status().is_success() {
            return Err(format!("Pod lookup HTTP {}", r.status()));
        }
        parse_pod(&r.json().map_err(|_| "Invalid Pod response")?)
    }
    pub fn balance(&self) -> Result<f64, String> {
        let r = self
            .http
            .get(format!("{}/billing/balance", self.base))
            .bearer_auth(&*self.key)
            .send()
            .map_err(|_| "Balance API unavailable")?;
        if !r.status().is_success() {
            return Err(format!("Balance API HTTP {}", r.status()));
        }
        let v: Value = r.json().map_err(|_| "Invalid balance response")?;
        if v["billingMode"] != "PREPAID" {
            return Err("Account is not prepaid; remaining rental time is unavailable".into());
        }
        v["balanceAmount"]
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or("Balance not reported".into())
    }
    /// Start only a previously stopped Pod, after a fresh lifecycle and price check.
    pub fn start(&self, id: &str, approved_rate: f64) -> Result<Pod, String> {
        if !valid_id(id) || !approved_rate.is_finite() || approved_rate < 0.0 {
            return Err("Invalid start request".into());
        }
        let p = self.pod(id)?;
        if p.id != id || !p.can_start() {
            return Err("Pod is no longer eligible to start. Refresh its status.".into());
        }
        if p.cost > approved_rate + 0.000001 {
            return Err("Pod compute rate increased. Refresh and confirm the new price.".into());
        }
        let r = self
            .http
            .post(format!("{}/pods/{id}/action", self.base))
            .bearer_auth(&*self.key)
            .json(&json!({"action":"start"}))
            .send()
            .map_err(|_| {
                "Start request failed; actual state may have changed. Refresh before retrying."
            })?;
        if !r.status().is_success() {
            return Err(self.action_error("Start", r));
        }
        let v: Value = r
            .json()
            .map_err(|_| "Start response invalid; refresh actual Pod status")?;
        let updated = parse_pod(&v)?;
        if updated.id != id {
            return Err("Unexpected start response; refresh actual Pod status".into());
        }
        Ok(updated)
    }
    pub fn stop(&self, id: &str) -> Result<(), String> {
        if !valid_id(id) {
            return Err("Invalid Pod ID".into());
        }
        let r = self
            .http
            .post(format!("{}/pods/{id}/action", self.base))
            .bearer_auth(&*self.key)
            .json(&json!({"action":"stop"}))
            .send()
            .map_err(|_| "Stop request failed; check actual Pod status")?;
        if r.status().is_success() {
            Ok(())
        } else {
            Err(self.action_error("Stop", r))
        }
    }
    fn action_error(&self, action: &str, r: reqwest::blocking::Response) -> String {
        use std::io::Read;
        let status = r.status();
        let mut bytes = Vec::new();
        let _ = r.take(8192).read_to_end(&mut bytes);
        let body = String::from_utf8_lossy(&bytes);
        let detail = match serde_json::from_str::<Value>(&body) {
            Ok(v) => ["message", "error", "detail", "title"]
                .iter()
                .find_map(|k| v[*k].as_str().filter(|s| !s.trim().is_empty()))
                .map(str::to_owned)
                .or_else(|| v["error"]["message"].as_str().map(str::to_owned))
                .unwrap_or_default(),
            Err(_) => {
                if body.trim_start().starts_with('<') {
                    String::new()
                } else {
                    body.into_owned()
                }
            }
        };
        let safe = detail
            .replace(self.key.as_str(), "[redacted]")
            .chars()
            .filter(|c| !c.is_control())
            .take(700)
            .collect::<String>();
        let hint=match status.as_u16(){400 if action=="Start"=>"RunPod can refuse a stopped Pod when its original host has no free GPUs. Check the RunPod console.",409=>"Check Pod state, account limits and capacity.",403=>"Check API permissions.",429=>"Rate limit; do not retry a paid action automatically.",_=>""};
        format!(
            "{action} HTTP {status}{}{}",
            if safe.is_empty() {
                String::new()
            } else {
                format!(": {safe}")
            },
            if hint.is_empty() {
                String::new()
            } else {
                format!(" — {hint}")
            }
        )
    }
    pub fn exec(&self, id: &str, command: &[&str], env: Option<Value>) -> Result<Value, String> {
        if !valid_id(id) {
            return Err("Invalid Pod ID".into());
        }
        let mut body = json!({"command":command,"timeoutSeconds":25});
        if let Some(e) = env {
            body["env"] = e;
        }
        let r = self
            .http
            .post(format!("{}/pods/{id}/exec", self.base))
            .bearer_auth(&*self.key)
            .json(&body)
            .send()
            .map_err(|_| {
                "Exec transport failed; remote command status unknown, inspect Pod before retry"
            })?;
        if !r.status().is_success() {
            return Err(format!(
                "Exec HTTP {} (403: permissions, 409: not ready, 503: host unsupported)",
                r.status()
            ));
        }
        r.json()
            .map_err(|_| "Invalid exec result; inspect Pod before retry".into())
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn parse_pod(v: &Value) -> Result<Pod, String> {
    let id = v["id"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or("Missing or invalid Pod ID")?
        .to_owned();
    let tcp = v
        .pointer("/runtime/ports")
        .and_then(Value::as_array)
        .and_then(|a| {
            a.iter()
                .find(|p| p["private"].as_u64() == Some(22) && p["type"].as_str() == Some("tcp"))
        });
    let direct = &v["ssh"]["direct"];
    let host = direct["host"]
        .as_str()
        .or_else(|| tcp.and_then(|p| p["ip"].as_str()))
        .map(str::to_owned);
    let port = direct["port"]
        .as_u64()
        .or_else(|| tcp.and_then(|p| p["public"].as_u64()))
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p > 0);
    let proxy = &v["ssh"]["proxy"];
    let gateway =
        if proxy["host"].as_str() == Some("ssh.runpod.io") && proxy["port"].as_u64() == Some(22) {
            proxy["username"]
                .as_str()
                .filter(|s| crate::bootstrap::validate_login(s))
                .map(str::to_owned)
        } else {
            None
        };
    let cost = v["cost"]
        .as_f64()
        .filter(|x| x.is_finite() && *x >= 0.0)
        .ok_or("Missing hourly compute rate")?;
    Ok(Pod {
        id,
        name: v["name"].as_str().unwrap_or("Unnamed").into(),
        status: v["status"].as_str().unwrap_or("UNKNOWN").into(),
        cost,
        host,
        port,
        gateway,
        actions: v["actions"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gateway_from_stopped_pod() {
        let p=parse_pod(&json!({"id":"abc","status":"EXITED","cost":0.59,"ssh":{"direct":null,"proxy":{"host":"ssh.runpod.io","port":22,"username":"abc-123"}}})).unwrap();
        assert_eq!(p.gateway.as_deref(), Some("abc-123"));
        assert!(p.port.is_none());
    }
    #[test]
    fn gateway_rejects_untrusted_target() {
        for proxy in [
            json!({"host":"example.org","port":22,"username":"abc-123"}),
            json!({"host":"ssh.runpod.io","port":22,"username":"-oBad"}),
            json!({"host":"ssh.runpod.io","port":23,"username":"abc"}),
        ] {
            let p = parse_pod(&json!({"id":"abc","cost":0.59,"ssh":{"proxy":proxy}})).unwrap();
            assert!(p.gateway.is_none());
        }
    }
    #[test]
    fn direct() {
        let p=parse_pod(&json!({"id":"abc","ssh":{"direct":{"host":"192.0.2.1","port":22022}},"status":"RUNNING","cost":0.59})).unwrap();
        assert_eq!(p.port, Some(22022));
        assert_eq!(p.status, "RUNNING");
    }
    #[test]
    fn tcp_fallback() {
        let p=parse_pod(&json!({"id":"abc","cost":0.35,"runtime":{"ports":[{"private":22,"public":2022,"ip":"192.0.2.2","type":"tcp"}]}})).unwrap();
        assert_eq!(p.port, Some(2022));
    }
    #[test]
    fn missing_mapping() {
        assert!(parse_pod(&json!({"id":"abc","cost":0.0}))
            .unwrap()
            .port
            .is_none());
    }
    #[test]
    fn invalid_id() {
        assert!(parse_pod(&json!({"id":"../x","cost":1})).is_err());
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    fn mock(
        routes: Vec<(&'static str, &'static str, &'static str)>,
    ) -> (Client, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let mut c = Client::new("mock-token").unwrap();
        c.base = format!("http://{addr}");
        c.http = Http::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let h = thread::spawn(move || {
            for (request, status, response) in routes {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut buf = Vec::new();
                let mut b = [0u8; 1024];
                loop {
                    let n = s.read(&mut b).unwrap();
                    assert!(n > 0);
                    buf.extend_from_slice(&b[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&buf[..i]);
                        let len = header
                            .lines()
                            .find_map(|line| {
                                let (k, v) = line.split_once(':')?;
                                if k.eq_ignore_ascii_case("content-length") {
                                    v.trim().parse::<usize>().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);
                        if buf.len() >= i + 4 + len {
                            break;
                        }
                    }
                }
                let got = String::from_utf8_lossy(&buf);
                assert!(got.starts_with(request), "{got}");
                assert!(got
                    .to_ascii_lowercase()
                    .contains("authorization: bearer mock-token"));
                if request.starts_with("POST /pods/a/action") {
                    assert!(got.contains("\"action\":\"stop\""));
                }
                if request.starts_with("POST /pods/b/action") {
                    assert!(got.contains("\"action\":\"start\""));
                }
                if request.starts_with("POST /pods/a/exec") {
                    assert!(got.contains("\"timeoutSeconds\":25"));
                }
                write!(s,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
            }
        });
        (c, h)
    }
    #[test]
    fn pagination_balance_and_stop() {
        let (c, h) = mock(vec![
            (
                "GET /pods?limit=100 ",
                "200 OK",
                r#"{"pods":[{"id":"a","status":"RUNNING","cost":0.59}],"pagination":{"hasNextPage":true,"nextCursor":"next"}}"#,
            ),
            (
                "GET /pods?limit=100&cursor=next ",
                "200 OK",
                r#"{"pods":[{"id":"b","status":"EXITED","cost":0.2}],"pagination":{"hasNextPage":false,"nextCursor":null}}"#,
            ),
            (
                "GET /billing/balance ",
                "200 OK",
                r#"{"balanceAmount":9.86,"billingMode":"PREPAID"}"#,
            ),
            ("POST /pods/a/action ", "200 OK", "{}"),
        ]);
        assert_eq!(c.pods().unwrap().len(), 2);
        assert_eq!(c.balance().unwrap(), 9.86);
        c.stop("a").unwrap();
        h.join().unwrap();
    }
    #[test]
    fn exec_timeout_reported_not_success() {
        let (c, h) = mock(vec![(
            "POST /pods/a/exec ",
            "200 OK",
            r#"{"timedOut":true,"exitCode":null,"stdout":""}"#,
        )]);
        let r = c.exec("a", &["true"], None).unwrap();
        assert_eq!(r["timedOut"], true);
        assert!(r["exitCode"].is_null());
        h.join().unwrap();
    }
    #[test]
    fn permission_denied() {
        let (c, h) = mock(vec![("GET /billing/balance ", "403 Forbidden", "{}")]);
        assert!(c.balance().unwrap_err().contains("403"));
        h.join().unwrap();
    }
    #[test]
    fn start_existing_exited_pod() {
        let (c, h) = mock(vec![
            (
                "GET /pods/b ",
                "200 OK",
                r#"{"id":"b","status":"EXITED","cost":0.59,"actions":["start","terminate"]}"#,
            ),
            (
                "POST /pods/b/action ",
                "200 OK",
                r#"{"id":"b","status":"STARTING","cost":0.59,"actions":["stop","terminate"]}"#,
            ),
        ]);
        assert_eq!(c.start("b", 0.59).unwrap().status, "STARTING");
        h.join().unwrap();
    }
    #[test]
    fn start_rejects_price_increase() {
        let (c, h) = mock(vec![(
            "GET /pods/b ",
            "200 OK",
            r#"{"id":"b","status":"EXITED","cost":0.69,"actions":["start"]}"#,
        )]);
        assert!(c.start("b", 0.59).unwrap_err().contains("rate increased"));
        h.join().unwrap();
    }
    #[test]
    fn start_rejects_invalid_state() {
        let (c, h) = mock(vec![(
            "GET /pods/b ",
            "200 OK",
            r#"{"id":"b","status":"RUNNING","cost":0.59,"actions":["stop"]}"#,
        )]);
        assert!(c.start("b", 0.59).unwrap_err().contains("eligible"));
        h.join().unwrap();
    }
    #[test]
    fn start_conflict() {
        let (c, h) = mock(vec![
            (
                "GET /pods/b ",
                "200 OK",
                r#"{"id":"b","status":"EXITED","cost":0.59,"actions":["start"]}"#,
            ),
            ("POST /pods/b/action ", "409 Conflict", "{}"),
        ]);
        assert!(c.start("b", 0.59).unwrap_err().contains("409"));
        h.join().unwrap();
    }

    #[test]
    fn start_capacity_error_surfaces_message() {
        let (c, h) = mock(vec![
            (
                "GET /pods/b ",
                "200 OK",
                r#"{"id":"b","status":"EXITED","cost":0.59,"actions":["start"]}"#,
            ),
            (
                "POST /pods/b/action ",
                "400 Bad Request",
                r#"{"message":"Not enough free GPUs on the host"}"#,
            ),
        ]);
        let err = c.start("b", 0.59).unwrap_err();
        assert!(err.contains("Not enough free GPUs on the host"));
        assert!(err.contains("400"));
        h.join().unwrap();
    }
    #[test]
    fn action_error_redacts_api_key() {
        let (c, h) = mock(vec![
            (
                "GET /pods/b ",
                "200 OK",
                r#"{"id":"b","status":"EXITED","cost":0.59,"actions":["start"]}"#,
            ),
            (
                "POST /pods/b/action ",
                "400 Bad Request",
                r#"{"message":"Rejected mock-token"}"#,
            ),
        ]);
        let err = c.start("b", 0.59).unwrap_err();
        assert!(!err.contains("mock-token"));
        assert!(err.contains("[redacted]"));
        h.join().unwrap();
    }
}
