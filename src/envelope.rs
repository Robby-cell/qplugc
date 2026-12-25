use std::fmt;

use anyhow::{Context, Result, ensure};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value};

use crate::crypto::{SealedData, decode};

#[derive(Serialize)]
struct Package<'a> {
    mode: &'a str,
    version: i32,
    language: &'static str,
    designtime: &'a SealedData,
    runtime: &'a SealedData,
}

pub fn write_v1(s: &SealedData) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(s)?)
}
pub fn write_v2(
    mode: &str,
    version: i32,
    design: &SealedData,
    runtime: &SealedData,
) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&Package {
        mode,
        version,
        language: "Lua",
        designtime: design,
        runtime,
    })?)
}
#[derive(PartialEq, Debug)]
pub enum EnvelopeKind {
    Unknown,
    V1,
    V2,
}
const FIELDS: [&str; 3] = ["key", "iv", "data"];
fn sealed(v: &Value) -> bool {
    FIELDS.iter().all(|k| v[*k].is_string())
}
pub fn detect(v: &Value) -> EnvelopeKind {
    if sealed(v) && v.as_object().is_some_and(|obj| obj.len() == 3) {
        EnvelopeKind::V1
    } else if v["mode"].is_string()
        && v["language"].is_string()
        && v["version"]
            .as_i64()
            .is_some_and(|n| i32::try_from(n).is_ok())
        && sealed(&v["designtime"])
        && sealed(&v["runtime"])
    {
        EnvelopeKind::V2
    } else {
        EnvelopeKind::Unknown
    }
}
pub fn read_sealed(v: &Value) -> Result<SealedData> {
    let get = |k: &str| decode(v[k].as_str().context("Missing sealed field")?);
    Ok(SealedData {
        key: get("key")?,
        iv: get("iv")?,
        data: get("data")?,
    })
}
pub fn v2_signature_payload(v: &Value) -> Result<String> {
    ensure!(detect(v) == EnvelopeKind::V2, "Invalid envelope");
    let mut s = format!(
        "{}{}{}",
        v["mode"].as_str().unwrap(),
        v["version"],
        v["language"].as_str().unwrap()
    );
    for group in ["designtime", "runtime"] {
        for k in FIELDS {
            s.push_str(v[group][k].as_str().unwrap());
        }
    }
    Ok(s)
}

// Check keys during deserialization, before serde_json can overwrite duplicates.
struct Strict(Value);
struct StrictVisitor;
impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(StrictVisitor)
    }
}
impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Strict;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON with unique property names")
    }
    fn visit_unit<E>(self) -> Result<Strict, E> {
        Ok(Strict(Value::Null))
    }
    fn visit_bool<E>(self, v: bool) -> Result<Strict, E> {
        Ok(Strict(v.into()))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Strict, E> {
        Ok(Strict(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Strict, E> {
        Ok(Strict(v.into()))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Strict, E> {
        Ok(Strict(v.into()))
    }
    fn visit_str<E>(self, v: &str) -> Result<Strict, E> {
        Ok(Strict(v.into()))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Strict, A::Error> {
        let mut items = Vec::new();
        while let Some(Strict(v)) = a.next_element()? {
            items.push(v);
        }
        Ok(Strict(Value::Array(items)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Strict, A::Error> {
        let mut obj = Map::new();
        while let Some(k) = a.next_key::<String>()? {
            if obj.contains_key(&k) {
                return Err(de::Error::custom("Duplicate JSON property"));
            }
            obj.insert(k, a.next_value::<Strict>()?.0);
        }
        Ok(Strict(Value::Object(obj)))
    }
}
pub fn parse_strict(input: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice::<Strict>(input)?.0)
}
pub fn append_signature(input: &[u8], signature: &str) -> Result<Vec<u8>> {
    let v = parse_strict(input)?;
    let obj = v.as_object().context("Envelope must be a JSON object.")?;
    ensure!(
        !obj.contains_key("signature"),
        "Envelope is already signed."
    );
    let pos = input
        .iter()
        .rposition(|&b| b == b'}')
        .context("Missing closing brace")?;
    let mut result = input[..pos].to_vec();
    if !obj.is_empty() {
        result.push(b',');
    }
    result.extend_from_slice(b"\"signature\":");
    serde_json::to_writer(&mut result, signature)?;
    result.extend_from_slice(&input[pos..]);
    Ok(result)
}
