use crate::{api::Pod,profile::{Profile,Forward}};
use std::{net::{TcpListener,IpAddr},process::{Child,Command,Stdio},time::Duration,io::BufRead,sync::{Arc,Mutex}};
/// Host identity retrieved through authenticated RunPod Exec.
#[derive(Clone,Debug,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
pub struct HostTrust{
 pub pod_id:String,pub ip:IpAddr,pub port:u16,pub public:String,pub fingerprint:String
}
impl HostTrust{
 pub fn fetch(client:&crate::api::Client,p:&Pod)->Result<Self,String>{
  if p.status!="RUNNING"{return Err("Pod must already be running".into())}
  let ip:IpAddr=p.host.as_deref().ok_or("No public SSH IP; configure TCP port 22.")?.parse().map_err(|_|"Invalid SSH IP")?;
  let port=p.port.ok_or("No public SSH port; bootstrap/mapping required.")?;
  let v=client.exec(&p.id,&["cat","/etc/ssh/ssh_host_ed25519_key.pub"],None)?;
  if v["timedOut"].as_bool()==Some(true)||v["exitCode"].as_i64()!=Some(0){return Err("Cannot read SSH host public key through RunPod Exec".into())}
  let (public,fingerprint)=parse_host_public(v["stdout"].as_str().ok_or("Missing SSH host public key")?)?;
  Ok(Self{pod_id:p.id.clone(),ip,port,public,fingerprint})
 }
 pub fn matches_endpoint(&self,p:&Pod)->bool{
  self.pod_id==p.id&&p.host.as_deref().and_then(|h|h.parse::<IpAddr>().ok())==Some(self.ip)&&p.port==Some(self.port)
 }
 fn known_hosts_line(&self,p:&Pod)->Result<String,String>{
  if !self.matches_endpoint(p){return Err("SSH endpoint changed; verify the host key again".into())}
  let (canonical,fingerprint)=parse_host_public(&self.public)?;
  if fingerprint!=self.fingerprint{return Err("Invalid stored SSH host key".into())}
  Ok(format!("runpod-{} {}\n",p.id,canonical))
 }
}
fn parse_host_public(raw:&str)->Result<(String,String),String>{
 if raw.len()>4096||raw.trim().lines().count()!=1{return Err("Invalid SSH host public key".into())}
 let key=ssh_key::PublicKey::from_openssh(raw.trim()).map_err(|_|"Invalid SSH host public key")?;
 if key.algorithm()!=ssh_key::Algorithm::Ed25519{return Err("Expected Ed25519 SSH host key".into())}
 let canonical=key.to_openssh().map_err(|_|"Invalid SSH host public key")?.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
 Ok((canonical,key.fingerprint(ssh_key::HashAlg::Sha256).to_string()))
}
pub struct Tunnel {child:Child,diagnostics:Arc<Mutex<Vec<String>>>,_public:Option<tempfile::NamedTempFile>,_known_hosts:Option<tempfile::NamedTempFile>,_ssh_config:Option<tempfile::NamedTempFile>,#[cfg(windows)] _job:crate::job::Job}
impl Tunnel {
 pub fn open(p:&Pod,profile:&Profile,public:Option<&str>,trust:Option<&HostTrust>)->Result<Self,String>{
    profile.validate()?;
    if p.status!="RUNNING"{return Err("Pod is not running. Start it explicitly in RunPod.".into())}
    let host=p.host.as_deref().ok_or("No public SSH IP; configure TCP port 22.")?;
    let ip:IpAddr=host.parse().map_err(|_|"Invalid SSH IP")?;
    let port=p.port.ok_or("No public SSH port; bootstrap/mapping required.")?;
    let mut listeners=vec![];for f in profile.forwards.iter().filter(|f|f.enabled){listeners.push(TcpListener::bind(("127.0.0.1",f.local)).map_err(|_|format!("Local port {} is occupied",f.local))?);}
    let mut c=Command::new("ssh");
    c.args(["-N","-T","-o","BatchMode=yes","-o","StrictHostKeyChecking=yes","-o","ExitOnForwardFailure=yes","-o","ConnectTimeout=10","-o","ServerAliveInterval=20","-o","ServerAliveCountMax=3","-o","ForwardAgent=no","-p",&port.to_string()]);
    let (known_hosts,ssh_config)=if let Some(trust)=trust{
     use std::io::Write;
     let mut known=tempfile::NamedTempFile::new().map_err(|_|"Cannot create SSH trust file")?;
     known.write_all(trust.known_hosts_line(p)?.as_bytes()).map_err(|_|"Cannot write SSH trust file")?;
     known.as_file().sync_all().map_err(|_|"Cannot flush SSH trust file")?;
     let config=tempfile::NamedTempFile::new().map_err(|_|"Cannot create SSH config")?;
     let path=known.path().to_str().ok_or("Invalid SSH trust file path")?.replace('\\',"/");
     c.arg("-F").arg(config.path());
     c.arg("-o").arg(format!("UserKnownHostsFile=\"{path}\""));
     c.arg("-o").arg(format!("GlobalKnownHostsFile=\"{path}\""));
     c.arg("-o").arg(format!("HostKeyAlias=runpod-{}",p.id));
     c.args(["-o","HostKeyAlgorithms=ssh-ed25519","-o","UpdateHostKeys=no","-o","CheckHostIP=no"]);
     (Some(known),Some(config))
    }else{(None,None)};
    for f in profile.forwards.iter().filter(|f|f.enabled){c.args(["-L",&format!("127.0.0.1:{}:127.0.0.1:{}",f.local,f.remote)]);}
    let public_file=if let Some(public)=public{use std::io::Write;let mut f=tempfile::NamedTempFile::new().map_err(|_|"Cannot create public-key selector")?;f.write_all(public.as_bytes()).and_then(|_|f.write_all(b"\n")).map_err(|_|"Cannot write public-key selector")?;c.args(["-o","IdentitiesOnly=yes","-i"]).arg(f.path());Some(f)}else{None};
    c.arg(format!("root@{ip}")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)] {use std::os::windows::process::CommandExt;c.creation_flags(0x08000000);}
    drop(listeners);
    let mut child=c.spawn().map_err(|_|"Cannot start OpenSSH; install Windows OpenSSH Client.")?;
    #[cfg(windows)] let job=match crate::job::Job::attach(&child){Ok(j)=>j,Err(e)=>{let _=child.kill();let _=child.wait();return Err(e)}};
    let diagnostics=Arc::new(Mutex::new(Vec::new()));let d=diagnostics.clone();
    if let Some(stderr)=child.stderr.take(){std::thread::spawn(move||{for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok){if let Ok(mut v)=d.lock(){if v.len()>=30{v.remove(0);}v.push(line.chars().take(500).collect());}}});}
    Ok(Self{child,diagnostics,_public:public_file,_known_hosts:known_hosts,_ssh_config:ssh_config,#[cfg(windows)] _job:job})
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

#[cfg(test)]mod trust_tests{use super::*;
 fn test_key()->String{let k=ssh_key::PrivateKey::new(ssh_key::private::KeypairData::Ed25519(ssh_key::private::Ed25519Keypair::from_seed(&[9;32])),"host").unwrap();k.public_key().to_openssh().unwrap()}
 #[test]fn canonical_host_key(){let (key,fp)=parse_host_public(&test_key()).unwrap();assert_eq!(key.split_whitespace().count(),2);assert!(fp.starts_with("SHA256:"));assert!(parse_host_public(&(test_key()+"\nextra")).is_err());}
 #[test]fn pin_is_bound_to_pod_and_endpoint(){let (public,fingerprint)=parse_host_public(&test_key()).unwrap();let mut p=Pod{id:"abc".into(),name:"test".into(),status:"RUNNING".into(),cost:0.0,host:Some("192.0.2.1".into()),port:Some(2222),gateway:None,actions:vec![]};let h=HostTrust{pod_id:p.id.clone(),ip:"192.0.2.1".parse().unwrap(),port:2222,public,fingerprint};assert!(h.known_hosts_line(&p).unwrap().starts_with("runpod-abc ssh-ed25519 "));p.port=Some(2223);assert!(h.known_hosts_line(&p).is_err());p.port=Some(2222);p.id="other".into();assert!(h.known_hosts_line(&p).is_err());}
}
