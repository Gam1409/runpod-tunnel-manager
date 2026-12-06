use crate::api::Pod;
use std::{net::{TcpListener,IpAddr},process::{Child,Command,Stdio},time::Duration};
pub struct Tunnel {child:Child}
impl Tunnel {
 pub fn open(p:&Pod,identity:&str)->Result<Self,String>{
    if p.status!="RUNNING"{return Err("Pod is not running. Start it explicitly in RunPod.".into())}
    let host=p.host.as_deref().ok_or("No public SSH IP; configure TCP port 22.")?;
    let ip:IpAddr=host.parse().map_err(|_|"Invalid SSH IP")?;
    let port=p.port.ok_or("No public SSH port; bootstrap/mapping required.")?;
    for local in [18000,18001]{TcpListener::bind(("127.0.0.1",local)).map_err(|_|format!("Local port {local} is occupied"))?;}
    let mut c=Command::new("ssh");
    c.args(["-N","-T","-o","BatchMode=yes","-o","StrictHostKeyChecking=yes","-o","ExitOnForwardFailure=yes","-o","ConnectTimeout=10","-o","ServerAliveInterval=20","-o","ServerAliveCountMax=3","-L","127.0.0.1:18000:127.0.0.1:8000","-L","127.0.0.1:18001:127.0.0.1:8001","-p",&port.to_string()]);
    if !identity.trim().is_empty(){c.args(["-i",identity]);}
    c.arg(format!("root@{ip}")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] {use std::os::windows::process::CommandExt;c.creation_flags(0x08000000);}
    Ok(Self{child:c.spawn().map_err(|_|"Cannot start OpenSSH; install Windows OpenSSH Client.")?})
 }
 pub fn alive(&mut self)->bool{matches!(self.child.try_wait(),Ok(None))}
}
impl Drop for Tunnel{fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}}
pub fn health(port:u16)->bool{
 reqwest::blocking::Client::builder().no_proxy().timeout(Duration::from_secs(3)).build().ok().and_then(|c|c.get(format!("http://127.0.0.1:{port}/health")).send().ok()).map(|r|r.status().is_success()).unwrap_or(false)
}
