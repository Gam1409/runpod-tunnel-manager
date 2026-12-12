use super::*;
use crate::App;

impl App {
    pub(crate) fn mobile_requests(&mut self, ctx: &egui::Context) {
        self.remote.reconcile(ctx, self.section == 4);
        for _ in 0..16 {
            let Some(server) = &self.remote.server else {
                break;
            };
            let req = match server.requests.try_recv() {
                Ok(req) => req,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.remote.server = None;
                    break;
                }
                Err(_) => break,
            };
            if req.reply.is_closed() {
                continue;
            }
            let res = if req.action == "pair" {
                self.remote.pair(&req.payload)
            } else if self.remote.auth.authorized(&req.token) {
                self.remote.last_seen = Some(Instant::now());
                self.mobile_action(&req.action, &req.payload)
            } else {
                Err(StatusCode::UNAUTHORIZED)
            };
            let _ = req.reply.send(res);
        }
    }

    // Only expose explicitly selected fields. Never serialize Settings, journal or raw errors.
    fn mobile_state(&mut self) -> Value {
        let pods: Vec<_> = self
            .pods
            .iter()
            .map(|p| {
                json!({
                    "id":p.id,"name":p.name,"status":p.status,"cost":p.cost,"canStart":p.can_start()
                })
            })
            .collect();
        let profiles: Vec<_> = self
            .settings
            .profiles
            .iter()
            .map(|p| {
                let tunnels: Vec<_> = p
                    .forwards
                    .iter()
                    .filter(|f| f.enabled)
                    .map(|f| json!({"name":f.name,"local":f.local,"remote":f.remote}))
                    .collect();
                json!({"name":p.name,"valid":p.validate().is_ok(),"tunnels":tunnels})
            })
            .collect();
        let trust = self.host_approval.as_ref().map(|h| {
            let previous = self
                .settings
                .trusted_hosts
                .iter()
                .find(|old| old.pod_id == h.pod_id);
            json!({"pod":h.pod_id,"ip":h.ip,"port":h.port,"fingerprint":h.fingerprint,
                   "previous":previous.map(|old|&old.fingerprint)})
        });
        let busy = self.pending
            || self.confirm_start
            || self.confirm_stop
            || self.confirm_bootstrap
            || self.agent_pending
            || self.api_check_pending
            || self.new_tunnel.is_some()
            || self.delete_key.is_some();
        let mut data = json!({
            "pc":std::env::var("COMPUTERNAME").unwrap_or_else(|_|"RunPod PC".to_owned()),
            "pods":pods,"profiles":profiles,"selected":self.selected,"profile":self.settings.selected,
            "busy":busy,"hasKey":!self.key.trim().is_empty(),"loaded":self.pods_loaded,
            "connected":self.tunnel.is_some(),"connecting":self.connecting || self.wanted && self.tunnel.is_none(),
            "trust":trust
        });
        // A random single-use command ID binds the action to this session and its exact
        // profile, Pod, approval and lifecycle. Health and balance polling are independent.
        let fingerprint = hash(format!(
            "{}:{}:{}:{}",
            self.epoch,
            data,
            hash(self.key.as_bytes()),
            hash(serde_json::to_vec(&self.settings.profiles).expect("profile JSON"))
        ));
        if self.remote.snapshot != fingerprint {
            self.remote.revision = secret();
            self.remote.snapshot = fingerprint;
        }
        data["revision"] = json!(self.remote.revision);
        data["balance"] = json!(self.balance);
        data["health"] = json!(self.health.iter().map(|(_, ok)| ok).collect::<Vec<_>>());
        data["issue"] = json!(self.remote.issue);
        data
    }

    fn mobile_action(&mut self, action: &str, body: &Value) -> Response {
        let state = self.mobile_state();
        if action == "state" {
            return Ok(Json(state));
        }
        if body["revision"] != state["revision"] {
            return Err(StatusCode::CONFLICT);
        }
        let pod = body["pod"].as_str().unwrap_or("");
        let active = self.wanted || self.connecting || self.tunnel.is_some();
        let busy = state["busy"] == true;
        let idle = self.idle() && !self.key.trim().is_empty();
        match action {
            "refresh"
                if !busy
                    && !self.connecting
                    && self.host_approval.is_none()
                    && !self.key.trim().is_empty() =>
            {
                self.refresh();
                self.refresh_balance();
            }
            "tunnels/disconnect" if active && !busy && pod == self.selected => {
                self.disconnect();
            }
            "ssh/approve" | "ssh/reject" if !busy && pod == self.selected => {
                let Some(candidate) = self.host_approval.as_ref() else {
                    return Err(StatusCode::CONFLICT);
                };
                if candidate.pod_id != pod || body["fingerprint"] != candidate.fingerprint {
                    return Err(StatusCode::CONFLICT);
                }
                let candidate = self.host_approval.take().unwrap();
                if action == "ssh/approve" {
                    self.trust_and_connect(candidate);
                }
            }
            "tunnels/connect"
                if idle
                    && self
                        .pods
                        .iter()
                        .any(|p| p.id == pod && p.status == "RUNNING") =>
            {
                let index = body["profile"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or(StatusCode::BAD_REQUEST)?;
                if !self
                    .settings
                    .profiles
                    .get(index)
                    .is_some_and(|p| p.validate().is_ok())
                {
                    return Err(StatusCode::CONFLICT);
                }
                self.selected = pod.into();
                self.settings.selected = index;
                self.request_connection();
            }
            "pods/start" | "pods/stop"
                if !busy
                    && !self.connecting
                    && self.host_approval.is_none()
                    && !self.key.trim().is_empty() =>
            {
                let p = self
                    .pods
                    .iter()
                    .find(|p| p.id == pod)
                    .cloned()
                    .ok_or(StatusCode::CONFLICT)?;
                let start = action == "pods/start";
                if start {
                    if !idle || !p.can_start() || body["rate"].as_f64() != Some(p.cost) {
                        return Err(StatusCode::CONFLICT);
                    }
                } else if p.status != "RUNNING" || active && pod != self.selected {
                    return Err(StatusCode::CONFLICT);
                }
                self.selected = pod.into();
                self.pod_action(&p, start);
            }
            _ => return Err(StatusCode::CONFLICT),
        }
        self.remote.revision = secret();
        Ok(Json(self.mobile_state()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HostTrust, Pod, Settings};
    fn app() -> App {
        let mut app = App::with_settings(Settings::default(), "private-api-key".into(), vec![]);
        app.selected = "p1".into();
        app.pods.push(Pod {
            id: "p1".into(),
            name: "Home".into(),
            status: "RUNNING".into(),
            cost: 0.25,
            host: None,
            port: None,
            actions: vec!["start".into()],
            gateway: None,
        });
        app.pods_loaded = true;
        app
    }
    #[test]
    fn no_private_fields_and_no_command_replay() {
        let mut app = app();
        app.settings.profiles[0].identity = "personal-key".into();
        app.status = "secret-error".into();
        let state = app.mobile_state();
        for field in [
            "private-api-key",
            "personal-key",
            "secret-error",
            "identity",
            "gateway",
            "trusted_hosts",
        ] {
            assert!(!state.to_string().contains(field));
        }
        let cmd = json!({"revision":state["revision"],"profile":0,"pod":"p1"});
        let active = app.mobile_action("tunnels/connect", &cmd).unwrap().0;
        assert!(app.wanted);
        let stop = json!({"revision":active["revision"],"pod":"p1"});
        assert!(app.mobile_action("tunnels/disconnect", &stop).is_ok());
        assert!(!app.wanted);
        assert!(app.mobile_action("tunnels/connect", &cmd).is_err());
        assert!(app.mobile_action("tunnels/disconnect", &stop).is_err());
    }
    #[test]
    fn reject_changed_rate_profile_and_desktop_conflicts() {
        let mut app = app();
        app.pods[0].status = "EXITED".into();
        let mut cmd = json!({"revision":app.mobile_state()["revision"],"pod":"p1","rate":0.24});
        assert!(app.mobile_action("pods/start", &cmd).is_err());
        cmd["rate"] = json!(0.25);
        app.pods[0].cost = 0.28;
        assert!(app.mobile_action("pods/start", &cmd).is_err());
        assert!(!app.pending);
        app.pods[0].status = "RUNNING".into();
        cmd = json!({"revision":app.mobile_state()["revision"],"pod":"p1","profile":0});
        app.settings.profiles[0].identity = "other-key".into();
        assert!(app.mobile_action("tunnels/connect", &cmd).is_err());
        app.confirm_stop = true;
        cmd["revision"] = app.mobile_state()["revision"].clone();
        assert!(app.mobile_action("tunnels/connect", &cmd).is_err());
        assert!(!app.wanted);
    }
    #[test]
    fn ssh_decision_is_bound_to_pending_candidate() {
        let mut app = app();
        app.host_approval = Some(HostTrust {
            pod_id: "p1".into(),
            ip: "10.1.1.1".parse().unwrap(),
            port: 2222,
            public: "server-public-key".into(),
            fingerprint: "new".into(),
        });
        let state = app.mobile_state();
        assert!(!state.to_string().contains("server-public-key"));
        let mut cmd = json!({"revision":state["revision"],"pod":"p1","fingerprint":"old"});
        assert!(app.mobile_action("ssh/approve", &cmd).is_err());
        cmd["fingerprint"] = json!("new");
        assert!(app.mobile_action("ssh/reject", &cmd).is_ok());
        assert!(app.host_approval.is_none());
        assert!(app.mobile_action("ssh/approve", &cmd).is_err());
    }
}
