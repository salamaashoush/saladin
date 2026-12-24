//! Commands and state as JSON. Serde does the shapes; this turns fixed point,
//! which serde writes as raw bits, into decimals a person can type and read.

use crate::PlayerCommand;
use saladin_sim::{Fx, V2};
use serde_json::{Map, Value, json};

/// Names of the fields that hold fixed point in a command.
const FIXED: [&str; 3] = ["x", "y", "width"];
const HALF: u128 = 1 << 31;

/// `{"Order": {"companies": [2048], "intent": {"task": "March", "at": {"x": 90.5, "y": 40}}}}`,
/// serde's own shape. Parts of an intent left out keep their plain meaning.
pub fn command_from_json(v: &Value) -> Result<PlayerCommand, String> {
    let mut v = v.clone();
    if let Some(intent) = v.pointer_mut("/Order/intent").and_then(Value::as_object_mut) {
        for (key, plain) in [("subject", json!(0)), ("facing", Value::Null), ("width", json!(0)), ("shape", json!("Line")), ("at", json!({"x": 0, "y": 0}))] {
            intent.entry(key).or_insert(plain);
        }
    }
    if let Some(order) = v.pointer_mut("/Order").and_then(Value::as_object_mut) {
        order.entry("queued").or_insert(json!(false));
    }
    to_bits(&mut v)?;
    serde_json::from_value(v).map_err(|e| e.to_string())
}

fn to_bits(v: &mut Value) -> Result<(), String> {
    match v {
        Value::Object(m) => {
            for (key, value) in m.iter_mut() {
                if FIXED.contains(&key.as_str()) && value.is_number() {
                    let fx = fx_from(value).map_err(|e| format!("{key}: {e}"))?;
                    *value = json!(fx);
                } else {
                    to_bits(value)?;
                }
            }
            Ok(())
        }
        Value::Array(a) => a.iter_mut().try_for_each(to_bits),
        _ => Ok(()),
    }
}

/// State as people read it: fixed point becomes a decimal.
pub fn readable(v: Value) -> Value {
    match v {
        Value::Object(m) if m.len() == 1 && m.contains_key("bits") => {
            let bits = m["bits"].as_i64().unwrap_or_default();
            json!(Fx::from_bits(bits).to_num::<f64>())
        }
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, readable(v))).collect()),
        Value::Array(a) => Value::Array(a.into_iter().map(readable).collect()),
        v => v,
    }
}

/// A decimal, read digit by digit so that no float comes near the sim.
pub(super) fn fx_from(v: &Value) -> Result<Fx, String> {
    let text = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().to_string(),
        _ => return Err("expected a number".into()),
    };
    let bad = || format!("not a plain decimal: {text}");
    let (negative, digits) = text.strip_prefix('-').map_or((false, text.as_str()), |d| (true, d));
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && part.is_empty() || !whole.bytes().chain(part.bytes()).all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let whole: i64 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| bad())? };
    if whole > i64::from(i32::MAX) {
        return Err(format!("out of range: {text}"));
    }
    let part = &part[..part.len().min(18)];
    let ten = 10u128.pow(part.len() as u32);
    let part: u128 = if part.is_empty() { 0 } else { part.parse().map_err(|_| bad())? };
    let fraction = ((part * (HALF * 2) + ten / 2) / ten) as i64;
    let bits = (whole << 32).checked_add(fraction).ok_or_else(|| format!("out of range: {text}"))?;
    Ok(Fx::from_bits(if negative { -bits } else { bits }))
}

/// A place, as `{"x": 1.5, "y": 2}` or `[1.5, 2]`.
pub(super) fn v2_from(v: &Value) -> Result<V2, String> {
    let (x, y) = match v {
        Value::Array(a) if a.len() == 2 => (&a[0], &a[1]),
        Value::Object(m) => (at(m, "x")?, at(m, "y")?),
        _ => return Err("expected {\"x\": .., \"y\": ..} or [x, y]".into()),
    };
    Ok(V2::new(fx_from(x)?, fx_from(y)?))
}

pub(super) fn at<'a>(m: &'a Map<String, Value>, key: &str) -> Result<&'a Value, String> {
    m.get(key).ok_or_else(|| format!("missing {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_become_exact_fixed_point() {
        let fx = |s: &str| fx_from(&json!(s));
        assert_eq!(fx("1.5"), Ok(saladin_sim::fx!("1.5")));
        assert_eq!(fx("-0.25"), Ok(saladin_sim::fx!("-0.25")));
        assert_eq!(fx("120"), Ok(Fx::from_num(120)));
        assert_eq!(fx("0.1"), Ok(saladin_sim::fx!("0.1")));
        for bad in ["", "-", ".", "1e3", "abc", "99999999999"] {
            assert!(fx(bad).is_err(), "{bad:?} was read as a number");
        }
    }

    #[test]
    fn a_command_reads_as_a_person_would_write_it() {
        let v = json!({"Order": {"companies": [7], "intent": {"task": "March", "at": {"x": 90.5, "y": 4}}}});
        let PlayerCommand::Order { companies, intent, queued } = command_from_json(&v).unwrap() else {
            panic!("another command came out");
        };
        assert_eq!((companies, queued), (vec![7], false));
        assert_eq!(intent.at, V2::new(saladin_sim::fx!("90.5"), saladin_sim::fx!("4")));
        assert!(command_from_json(&json!({"Conquer": {}})).unwrap_err().contains("Conquer"));
        assert_eq!(command_from_json(&json!("Capitulate")), Ok(PlayerCommand::Capitulate));
    }
}
