//! Transport only. The desktop event loop authorizes and serializes every request.
use super::{Credentials, Network, PORT};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, Method, StatusCode, Uri},
    routing::{get, post},
    Json, Router,
};
use hyper_util::{rt::TokioIo, server::conn::auto::Builder, service::TowerToHyperService};
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use serde_json::Value;
use std::{
    net::{Ipv4Addr, TcpListener},
    sync::{mpsc, Arc},
    thread,
    time::Duration,
};
use tokio::sync::{oneshot, Semaphore};
use tokio_rustls::{
    rustls::{pki_types::PrivatePkcs8KeyDer, ServerConfig},
    TlsAcceptor,
};

pub type Response = Result<Json<Value>, StatusCode>;
pub struct Request {
    pub token: String,
    pub action: String,
    pub payload: Value,
    pub reply: oneshot::Sender<Response>,
}

#[derive(Clone)]
struct Bridge {
    tx: mpsc::SyncSender<Request>,
    ctx: eframe::egui::Context,
}

async fn route(
    State(bridge): State<Bridge>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let action = uri
        .path()
        .strip_prefix("/api/v1/")
        .ok_or(StatusCode::NOT_FOUND)?;
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or_default();
    if action != "pair" && token.len() != 43 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let payload = if method == Method::POST {
        serde_json::from_slice(&bytes).map_err(|_| StatusCode::BAD_REQUEST)?
    } else {
        Value::Null
    };
    let (reply, rx) = oneshot::channel();
    bridge
        .tx
        .try_send(Request {
            token: token.to_owned(),
            action: action.to_owned(),
            payload,
            reply,
        })
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    bridge.ctx.request_repaint();
    tokio::time::timeout(Duration::from_secs(4), rx)
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
}

fn router(bridge: Bridge) -> Router {
    let mut api = Router::new().route("/api/v1/state", get(route));
    for path in [
        "pair",
        "refresh",
        "pods/start",
        "pods/stop",
        "tunnels/connect",
        "tunnels/disconnect",
        "ssh/configure",
        "ssh/approve",
        "ssh/reject",
    ] {
        api = api.route(&format!("/api/v1/{path}"), post(route));
    }
    api.layer(DefaultBodyLimit::max(4096)).with_state(bridge)
}

fn advertise(ip: Ipv4Addr, id: &str) -> Option<ServiceDaemon> {
    let name = format!("rtm-{id}");
    let info = ServiceInfo::new(
        "_rtm._tcp.local.",
        &name,
        &format!("{name}.local."),
        std::net::IpAddr::V4(ip),
        PORT,
        None,
    )
    .ok()?;
    let daemon = ServiceDaemon::new().ok()?;
    daemon.disable_interface(IfKind::All).ok()?;
    daemon.enable_interface(IfKind::Addr(ip.into())).ok()?;
    daemon.register(info).ok()?;
    Some(daemon)
}

pub struct Server {
    pub network: Network,
    pub requests: mpsc::Receiver<Request>,
    _shutdown: oneshot::Sender<()>,
}
impl Server {
    pub fn start(
        network: Network,
        auth: &Credentials,
        ctx: eframe::egui::Context,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind((network.ip, PORT))?;
        listener.set_nonblocking(true)?;
        let (tls, _) = acceptor(auth)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (tx, requests) = mpsc::sync_channel(16);
        let (shutdown, mut stop) = oneshot::channel();
        let net = network.clone();
        let id = auth.id.clone();
        thread::Builder::new()
            .name("mobile-https".into())
            .spawn(move || {
                let mdns = advertise(net.ip, &id);
                runtime.block_on(async move {
                    let Ok(socket) = tokio::net::TcpListener::from_std(listener) else {
                        return;
                    };
                    let app = router(Bridge { tx, ctx });
                    let slots = Arc::new(Semaphore::new(16));
                    loop {
                        let result = tokio::select! {
                            _=&mut stop=>break,
                            incoming=socket.accept()=>incoming,
                        };
                        let Ok((stream, peer)) = result else { break };
                        let std::net::IpAddr::V4(ip) = peer.ip() else {
                            continue;
                        };
                        if !net.contains(ip) {
                            continue;
                        }
                        let Ok(permit) = slots.clone().try_acquire_owned() else {
                            continue;
                        };
                        let tls = tls.clone();
                        let api = app.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            serve(stream, tls, api).await;
                        });
                    }
                });
                if let Some(daemon) = mdns {
                    let _ = daemon.shutdown();
                }
            })?;
        Ok(Self {
            network,
            requests,
            _shutdown: shutdown,
        })
    }
}
async fn serve(stream: tokio::net::TcpStream, tls: TlsAcceptor, api: Router) {
    let _ = tokio::time::timeout(Duration::from_secs(12), async move {
        if let Ok(stream) = tls.accept(stream).await {
            let mut http = Builder::new(hyper_util::rt::TokioExecutor::new()).http1_only();
            // The timeout covers one request, never a later command on a pooled connection.
            http.http1().keep_alive(false);
            let _ = http
                .serve_connection(TokioIo::new(stream), TowerToHyperService::new(api))
                .await;
        }
    })
    .await;
}
fn acceptor(
    auth: &Credentials,
) -> Result<(TlsAcceptor, rcgen::Certificate), Box<dyn std::error::Error>> {
    let key = auth.key_pair()?;
    let cert =
        rcgen::CertificateParams::new(vec![format!("rtm-{}.local", auth.id)])?.self_signed(&key)?;
    // Share reqwest’s ring backend for TLS 1.2/1.3 compatibility with Android 8+.
    #[expect(deprecated, reason = "ring provider lacks post-quantum suites")]
    let config = ServerConfig::builder_with_provider(
        tokio_rustls::rustls::crypto::ring::default_provider().into(),
    )
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(
        vec![cert.der().clone()],
        PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
    )?;
    Ok((TlsAcceptor::from(Arc::new(config)), cert))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{remote::Pairing, App, Settings};
    use serde_json::json;

    #[test]
    fn loopback_https_pair_and_authorize_without_runpod() {
        let mut desktop = App::with_settings(Settings::default(), String::new(), vec![]);
        let ctx = eframe::egui::Context::default();
        let net = Network {
            name: "test".into(),
            adapter: "test".into(),
            ip: Ipv4Addr::LOCALHOST,
            mask: Ipv4Addr::new(255, 0, 0, 0),
        };
        let (tx, requests) = mpsc::sync_channel(16);
        let (shutdown, _) = oneshot::channel();
        desktop.remote.server = Some(Server {
            network: net,
            requests,
            _shutdown: shutdown,
        });
        desktop.remote.next_check = std::time::Instant::now() + Duration::from_secs(30);
        desktop.remote.auth.init().unwrap();
        let code = Pairing::new(&ctx, &desktop.remote.auth, Ipv4Addr::new(192, 168, 0, 2)).unwrap();
        let payload = json!({"name":"Test","code":code.code});
        desktop.remote.pairing = Some(code);
        let host = format!("rtm-{}.local", desktop.remote.auth.id);
        let (tls, cert) = acceptor(&desktop.remote.auth).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let api = router(Bridge {
            tx,
            ctx: ctx.clone(),
        });
        let (done, mut stop) = oneshot::channel::<()>();
        let server = thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
                let sock=tokio::net::TcpListener::from_std(listener).unwrap();
                loop {
                    tokio::select!{
                        _=&mut stop=>break,
                        Ok((client,_))=sock.accept()=>{tokio::spawn(serve(client,tls.clone(),api.clone()));}
                    }
                }
            });
        });
        let client = thread::spawn(move || {
            let base = format!("https://{host}:{}/api/v1", address.port());
            let make = || {
                reqwest::blocking::Client::builder()
                    .no_proxy()
                    .resolve(&host, address)
                    .timeout(Duration::from_secs(5))
            };
            assert!(make()
                .build()
                .unwrap()
                .get(format!("{base}/state"))
                .send()
                .unwrap_err()
                .is_connect());
            let http = make()
                .add_root_certificate(reqwest::Certificate::from_der(cert.der()).unwrap())
                .build()
                .unwrap();
            let state = || http.get(format!("{base}/state"));
            assert_eq!(state().send().unwrap().status(), StatusCode::UNAUTHORIZED);
            let pair = || {
                http.post(format!("{base}/pair"))
                    .json(&payload)
                    .send()
                    .unwrap()
            };
            let result: Value = pair().error_for_status().unwrap().json().unwrap();
            assert_eq!(pair().status(), StatusCode::UNAUTHORIZED);
            assert_eq!(
                state().bearer_auth("x".repeat(43)).send().unwrap().status(),
                StatusCode::UNAUTHORIZED
            );
            let response: Value = state()
                .bearer_auth(result["token"].as_str().unwrap())
                .send()
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .unwrap();
            assert_eq!(response["hasKey"], false);
            assert!(response["profiles"].as_array().unwrap().len() > 1);
        });
        while !client.is_finished() {
            desktop.mobile_requests(&ctx);
            thread::sleep(Duration::from_millis(5));
        }
        let _ = done.send(());
        server.join().unwrap();
        client.join().unwrap();
    }
}
