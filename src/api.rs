use reqwest::blocking::Client as Http;
use serde_json::Value;
use std::time::Duration;
const BASE:&str="https://rest.runpod.io/v1";
#[derive(Clone,Debug)]
pub struct Pod {pub id:String,pub name:String,pub status:String,pub cost:f64,pub host:Option<String>,pub port:Option<u16>}
pub struct Client {http:Http,key:zeroize::Zeroizing<String>}
impl Client {
    pub fn new(key:&str)->Result<Self,String>{
        if key.trim().is_empty(){return Err("API key required.".into())}
        Ok(Self{http:Http::builder().timeout(Duration::from_secs(15)).build().map_err(|_|"HTTP initialization failed")?,key:zeroize::Zeroizing::new(key.trim().to_owned())})
    }
    pub fn pods(&self)->Result<Vec<Pod>,String>{
        let r=self.http.get(format!("{BASE}/pods")).bearer_auth(&*self.key).send().map_err(|_|"RunPod API connection failed")?;
        if !r.status().is_success(){return Err(format!("RunPod API HTTP {}",r.status()))}
        let v:Value=r.json().map_err(|_|"Invalid RunPod response")?;
        let rows=v.as_array().or_else(||v.get("pods").and_then(Value::as_array)).ok_or("Unknown Pod response format")?;
        rows.iter().map(parse_pod).collect()
    }
    pub fn balance(&self)->Result<f64,String>{
        let r=self.http.get(format!("{BASE}/account/balance")).bearer_auth(&*self.key).send().map_err(|_|"Balance API unavailable")?;
        if !r.status().is_success(){return Err(format!("Balance API HTTP {}; endpoint may not be available",r.status()))}
        let v:Value=r.json().map_err(|_|"Invalid balance response")?;
        v["balanceAmount"].as_f64().filter(|x|x.is_finite()).ok_or("Balance not reported".into())
    }
    pub fn stop(&self,id:&str)->Result<(),String>{
        if !valid_id(id){return Err("Invalid Pod ID".into())}
        let r=self.http.post(format!("{BASE}/pods/{id}/stop")).bearer_auth(&*self.key).send().map_err(|_|"Stop request failed")?;
        if r.status().is_success(){Ok(())}else{Err(format!("Stop HTTP {}",r.status()))}
    }
}
fn valid_id(id:&str)->bool{!id.is_empty()&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')}
fn parse_pod(v:&Value)->Result<Pod,String>{
    let id=v["id"].as_str().filter(|s|valid_id(s)).ok_or("Missing or invalid Pod ID")?.to_owned();
    let mapping=v.pointer("/portMappings/22").and_then(Value::as_u64).and_then(|p|u16::try_from(p).ok()).filter(|p|*p>0);
    let tcp=v.pointer("/runtime/ports").and_then(Value::as_array).and_then(|a|a.iter().find(|p|p["private"].as_u64()==Some(22)&&p["type"].as_str()==Some("tcp")));
    let host=v["publicIp"].as_str().or_else(||tcp.and_then(|p|p["ip"].as_str())).map(str::to_owned);
    let port=mapping.or_else(||tcp.and_then(|p|p["public"].as_u64()).and_then(|p|u16::try_from(p).ok())).filter(|p|*p>0);
    Ok(Pod{id,name:v["name"].as_str().unwrap_or("Unnamed").into(),status:v["desiredStatus"].as_str().or_else(||v["status"].as_str()).unwrap_or("UNKNOWN").into(),cost:v["costPerHr"].as_f64().or_else(||v["cost"].as_f64()).unwrap_or(0.0),host,port})
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn mapping(){let p=parse_pod(&serde_json::json!({"id":"abc","publicIp":"192.0.2.1","portMappings":{"22":22022},"desiredStatus":"RUNNING"})).unwrap();assert_eq!(p.port,Some(22022));}
 #[test] fn missing_mapping(){assert!(parse_pod(&serde_json::json!({"id":"abc"})).unwrap().port.is_none());}
 #[test] fn invalid_id(){assert!(parse_pod(&serde_json::json!({"id":"../x"})).is_err());}
}
