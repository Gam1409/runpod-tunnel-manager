use crate::{api::Pod,profile::{Profile,Forward}};
use std::{net::{TcpListener,IpAddr},process::{Child,Command,Stdio},time::Duration,io::BufRead,sync::{Arc,Mutex}};
pub struct Tunnel {child:Child,diagnostics:Arc<Mutex<Vec<String>>>,_public:Option<tempfile::NamedTempFile>,#[cfg(windows)] _job:crate::job::Job}
impl Tunnel {
 pub fn open(p:&Pod,profile:&Profile,public:Option<&str>)->Result<Self,String>{
    profile.validate()?;
    if p.status!="RUNNING"{return Err("Pod is not running. Start it explicitly in RunPod.".into())}
    let host=p.host.as_deref().ok_or("No public SSH IP; configure TCP port 22.")?;
    let ip:IpAddr=host.parse().map_err(|_|"Invalid SSH IP")?;
    let port=p.port.ok_or("No public SSH port; bootstrap/mapping required.")?;
    let mut listeners=vec![];for f in profile.forwards.iter().filter(|f|f.enabled){listeners.push(TcpListener::bind(("127.0.0.1",f.local)).map_err(|_|format!("Local port {} is occupied",f.local))?);}
    let mut c=Command::new("ssh");
    c.args(["-N","-T","-o","BatchMode=yes","-o","StrictHostKeyChecking=yes","-o","ExitOnForwardFailure=yes","-o","ConnectTimeout=10","-o","ServerAliveInterval=20","-o","ServerAliveCountMax=3","-o","ForwardAgent=no","-p",&port.to_string()]);
    for f in profile.forwards.iter().filter(|f|f.enabled){c.args(["-L",&format!("127.0.0.1:{}:127.0.0.1:{}",f.local,f.remote)]);}
    let public_file=if let Some(public)=public{use std::io::Write;let mut f=tempfile::NamedTempFile::new().map_err(|_|"Cannot create public-key selector")?;f.write_all(public.as_bytes()).and_then(|_|f.write_all(b"\n")).map_err(|_|"Cannot write public-key selector")?;c.args(["-o","IdentitiesOnly=yes","-i"]).arg(f.path());Some(f)}else{None};
    c.arg(format!("root@{ip}")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)] {use std::os::windows::process::CommandExt;c.creation_flags(0x08000000);}
    drop(listeners);
    let mut child=c.spawn().map_err(|_|"Cannot start OpenSSH; install Windows OpenSSH Client.")?;
    #[cfg(windows)] let job=match crate::job::Job::attach(&child){Ok(j)=>j,Err(e)=>{let _=child.kill();let _=child.wait();return Err(e)}};
    let diagnostics=Arc::new(Mutex::new(Vec::new()));let d=diagnostics.clone();
    if let Some(stderr)=child.stderr.take(){std::thread::spawn(move||{for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok){if let Ok(mut v)=d.lock(){if v.len()>=30{v.remove(0);}v.push(line.chars().take(500).collect());}}});}
    Ok(Self{child,diagnostics,_public:public_file,#[cfg(windows)] _job:job})
 }
 pub fn alive(&mut self)->bool{matches!(self.child.try_wait(),Ok(None))}
 pub fn error(&self)->String{self.diagnostics.lock().ok().and_then(|v|v.iter().find(|line|is_host_key_error(line)).or_else(||v.last()).cloned()).unwrap_or("SSH exited; check host key, mapping and authentication.".into())}
}
impl Drop for Tunnel{fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}}
pub fn health(f:&Forward)->bool{
 if f.health_path.is_empty(){return std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127,0,0,1],f.local)),Duration::from_secs(2)).is_ok()}
 reqwest::blocking::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(3)).build().ok().and_then(|c|c.get(format!("http://127.0.0.1:{}{}",f.local,f.health_path)).send().ok()).map(|r|r.status().is_success()).unwrap_or(false)
}

pub fn is_host_key_error(message:&str)->bool{let s=message.to_ascii_lowercase();s.contains("host key verification failed")||s.contains("remote host identification has changed")||s.contains("no host key is known")||s.contains("host key for")&&s.contains("has changed")}
#[cfg(test)]mod tests{use super::*;#[test]fn trust_errors_are_distinct(){assert!(is_host_key_error("Host key verification failed."));assert!(is_host_key_error("WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!"));assert!(!is_host_key_error("Connection timed out"));}}
