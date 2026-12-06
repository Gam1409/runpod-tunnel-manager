//! Store SSH private key material in the OS credential vault, never in settings.
use zeroize::Zeroizing;
use std::{path::Path,process::{Command,Stdio},io::Write};
fn entry(name:&str)->Result<keyring::Entry,String>{if name.is_empty()||name.len()>80||!name.chars().all(|c|c.is_alphanumeric()||c=='-'||c=='_'||c==' '){return Err("Invalid key name".into())}keyring::Entry::new("RunPodTunnelManager-SSH",name).map_err(|_|"Credential vault unavailable".into())}
pub fn import(name:&str,path:&str)->Result<(),String>{
 let private=Zeroizing::new(std::fs::read_to_string(path).map_err(|_|"Cannot read private key file")?);
 if !private.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"){return Err("Expected OpenSSH private key".into())}
 let public=std::fs::read_to_string(format!("{path}.pub")).map_err(|_|"Matching .pub file required")?;
 let mut parts=public.split_whitespace();let kind=parts.next().ok_or("Invalid public key")?;let data=parts.next().ok_or("Invalid public key")?;
 if !matches!(kind,"ssh-ed25519"|"ssh-rsa"|"ecdsa-sha2-nistp256"|"ecdsa-sha2-nistp384"|"ecdsa-sha2-nistp521")||!data.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'+'||b==b'/'||b==b'='){return Err("Invalid public key".into())}
 let serialized=Zeroizing::new(serde_json::to_string(&(private.as_str(),format!("{kind} {data}"))).map_err(|_|"Cannot encode key")?);
 entry(name)?.set_password(&serialized).map_err(|_|"Cannot save key (credential vault size limit or access error)".into())
}
fn load(name:&str)->Result<(Zeroizing<String>,String),String>{
 let data=Zeroizing::new(entry(name)?.get_password().map_err(|_|"Saved SSH key not found")?);
 let (private,public):(String,String)=serde_json::from_str(&data).map_err(|_|"Invalid saved key")?;
 Ok((Zeroizing::new(private),public))
}
pub fn public(name:&str)->Result<String,String>{load(name).map(|(_,p)|p)}
pub fn delete(name:&str)->Result<(),String>{entry(name)?.delete_credential().map_err(|_|"Cannot delete saved key".into())}
/// Use the system agent. No temporary private-key file is written.
pub fn add_to_agent(name:&str)->Result<String,String>{
 let (private,public)=load(name)?;
 let mut c=Command::new("ssh-add");c.arg("-").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
 #[cfg(windows)]{use std::os::windows::process::CommandExt;c.creation_flags(0x08000000);}
 let mut child=c.spawn().map_err(|_|"Cannot launch ssh-add; enable Windows OpenSSH Authentication Agent")?;
 let wrote=child.stdin.take().ok_or("Missing ssh-add stdin").and_then(|mut s|s.write_all(private.as_bytes()).map_err(|_|"ssh-add closed stdin"));
 if wrote.is_err(){let _=child.kill();let _=child.wait();return Err("Could not load key into agent".into())}
 let deadline=std::time::Instant::now()+std::time::Duration::from_secs(10);
 loop {match child.try_wait(){Ok(Some(s))=>return if s.success(){Ok(public)}else{Err("ssh-add failed: check agent service or encrypted key; load passphrase-protected keys interactively".into())},Ok(None) if std::time::Instant::now()<deadline=>std::thread::sleep(std::time::Duration::from_millis(100)),_=>{let _=child.kill();let _=child.wait();return Err("ssh-add timed out".into())}}}
}
pub fn file_public(path:&str)->Result<String,String>{let p=Path::new(path);if !p.is_file(){return Err("Key file not found".into())}std::fs::read_to_string(format!("{path}.pub")).map_err(|_|"Matching .pub file required".into())}
