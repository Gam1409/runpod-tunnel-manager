use reqwest::blocking::Client as Http;
use serde_json::{Value,json};
use std::time::Duration;
const BASE:&str="https://api.runpod.io/v2";
#[derive(Clone,Debug)]
pub struct Pod {pub id:String,pub name:String,pub status:String,pub cost:f64,pub host:Option<String>,pub port:Option<u16>}
pub struct Client {http:Http,key:zeroize::Zeroizing<String>}
impl Client {
 pub fn new(key:&str)->Result<Self,String>{
  if key.trim().is_empty(){return Err("RunPod API key required".into())}
  Ok(Self{http:Http::builder().connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(40)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"HTTP initialization failed")?,key:zeroize::Zeroizing::new(key.trim().to_owned())})
 }
 pub fn pods(&self)->Result<Vec<Pod>,String>{
  let mut out=vec![];let mut cursor:Option<String>=None;
  for _ in 0..100{
   let mut req=self.http.get(format!("{BASE}/pods")).bearer_auth(&*self.key).query(&[("limit","100")]);
   if let Some(c)=&cursor{req=req.query(&[("cursor",c.as_str())]);}
   let r=req.send().map_err(|_|"RunPod API connection failed")?;
   if !r.status().is_success(){return Err(format!("RunPod API HTTP {}",r.status()))}
   let v:Value=r.json().map_err(|_|"Invalid RunPod response")?;
   for row in v["pods"].as_array().ok_or("Unknown Pod response format")?{out.push(parse_pod(row)?);}
   if !v["pagination"]["hasNextPage"].as_bool().unwrap_or(false){return Ok(out)}
   let next=v["pagination"]["nextCursor"].as_str().ok_or("Missing pagination cursor")?.to_owned();
   if cursor.as_ref()==Some(&next){return Err("Repeated pagination cursor".into())}cursor=Some(next);
  }
  Err("Too many Pod pages".into())
 }
 pub fn pod(&self,id:&str)->Result<Pod,String>{
  if !valid_id(id){return Err("Invalid Pod ID".into())}
  let r=self.http.get(format!("{BASE}/pods/{id}")).bearer_auth(&*self.key).send().map_err(|_|"Pod lookup failed")?;
  if !r.status().is_success(){return Err(format!("Pod lookup HTTP {}",r.status()))}
  parse_pod(&r.json().map_err(|_|"Invalid Pod response")?)
 }
 pub fn balance(&self)->Result<f64,String>{
  let r=self.http.get(format!("{BASE}/billing/balance")).bearer_auth(&*self.key).send().map_err(|_|"Balance API unavailable")?;
  if !r.status().is_success(){return Err(format!("Balance API HTTP {}",r.status()))}
  let v:Value=r.json().map_err(|_|"Invalid balance response")?;
  if v["billingMode"]!="PREPAID"{return Err("Account is not prepaid; remaining rental time is unavailable".into())}
  v["balanceAmount"].as_f64().filter(|x|x.is_finite()).ok_or("Balance not reported".into())
 }
 pub fn stop(&self,id:&str)->Result<(),String>{
  if !valid_id(id){return Err("Invalid Pod ID".into())}
  let r=self.http.post(format!("{BASE}/pods/{id}/action")).bearer_auth(&*self.key).json(&json!({"action":"stop"})).send().map_err(|_|"Stop request failed; check actual Pod status")?;
  if r.status().is_success(){Ok(())}else{Err(format!("Stop HTTP {}",r.status()))}
 }
 pub fn exec(&self,id:&str,command:&[&str],env:Option<Value>)->Result<Value,String>{
  if !valid_id(id){return Err("Invalid Pod ID".into())}
  let mut body=json!({"command":command,"timeoutSeconds":25});if let Some(e)=env{body["env"]=e;}
  let r=self.http.post(format!("{BASE}/pods/{id}/exec")).bearer_auth(&*self.key).json(&body).send().map_err(|_|"Exec transport failed; remote command status unknown, inspect Pod before retry")?;
  if !r.status().is_success(){return Err(format!("Exec HTTP {} (403: permissions, 409: not ready, 503: host unsupported)",r.status()))}
  r.json().map_err(|_|"Invalid exec result; inspect Pod before retry".into())
 }
}
fn valid_id(id:&str)->bool{!id.is_empty()&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')}
fn parse_pod(v:&Value)->Result<Pod,String>{
 let id=v["id"].as_str().filter(|s|valid_id(s)).ok_or("Missing or invalid Pod ID")?.to_owned();
 let tcp=v.pointer("/runtime/ports").and_then(Value::as_array).and_then(|a|a.iter().find(|p|p["private"].as_u64()==Some(22)&&p["type"].as_str()==Some("tcp")));
 let direct=&v["ssh"]["direct"];
 let host=direct["host"].as_str().or_else(||tcp.and_then(|p|p["ip"].as_str())).map(str::to_owned);
 let port=direct["port"].as_u64().or_else(||tcp.and_then(|p|p["public"].as_u64())).and_then(|p|u16::try_from(p).ok()).filter(|p|*p>0);
 let cost=v["cost"].as_f64().filter(|x|x.is_finite()&&*x>=0.0).ok_or("Missing hourly compute rate")?;
 Ok(Pod{id,name:v["name"].as_str().unwrap_or("Unnamed").into(),status:v["status"].as_str().unwrap_or("UNKNOWN").into(),cost,host,port})
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn direct(){let p=parse_pod(&json!({"id":"abc","ssh":{"direct":{"host":"192.0.2.1","port":22022}},"status":"RUNNING","cost":0.59})).unwrap();assert_eq!(p.port,Some(22022));assert_eq!(p.status,"RUNNING");}
 #[test]fn tcp_fallback(){let p=parse_pod(&json!({"id":"abc","cost":0.35,"runtime":{"ports":[{"private":22,"public":2022,"ip":"192.0.2.2","type":"tcp"}]}})).unwrap();assert_eq!(p.port,Some(2022));}
 #[test]fn missing_mapping(){assert!(parse_pod(&json!({"id":"abc","cost":0.0})).unwrap().port.is_none());}
 #[test]fn invalid_id(){assert!(parse_pod(&json!({"id":"../x","cost":1})).is_err());}
}
