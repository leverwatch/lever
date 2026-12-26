//! What the tokens a contract holds are worth, priced by an on-chain oracle.
//!
//! Prices come from a SEP-40 oracle read by simulation, so nothing is signed and
//! no outside price feed is trusted beyond the one contracts on chain already use.

use serde::Serialize;
use stellar_xdr::{Limits, ReadXdr, ScAddress, ScSymbol, ScVal, ScVec};

use lever_rpc::{keys, Rpc, Transport};

use crate::callers::{envelope, SIMULATION_SOURCE};
use crate::report::ContractReport;
use crate::Error;

/// The oracle both mapped Blend pools store as `Config.oracle`.
pub const DEFAULT_ORACLE: &str = "CCVTVW2CVA7JLH4ROQGP3CU4T3EXVCK66AZGSM4MUQPXAI4QHCZPOATS";

/// Stellar asset contracts use 7 decimals.
const SAC_DECIMALS: u32 = 7;

#[derive(Debug, Serialize)]
pub struct Oracle {
    pub contract: String,
    /// What `base()` returned, e.g. `USD`, or a contract address.
    pub base: String,
    pub decimals: u32,
    /// Stellar asset contracts the oracle prices, from its own `assets()`.
    pub assets: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Price {
    /// Raw price, scaled by the oracle's decimals.
    pub price: String,
    pub timestamp: u64,
}

#[derive(Debug, Serialize)]
pub struct Holding {
    pub token: String,
    /// `storage` when the contract references the token, `oracle` when it was checked
    /// because the oracle prices it.
    pub found_by: &'static str,
    pub asset: String,
    /// Balance in the token's smallest unit.
    pub amount: String,
    pub price: Option<Price>,
    /// Amount times price, in the oracle's base. `None` when the oracle has no price.
    pub value: Option<f64>,
    pub unpriced: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Holdings {
    pub contract: String,
    pub holdings: Vec<Holding>,
    /// Sum of the priced holdings.
    pub total: f64,
}

/// A read-only call, simulated: `Ok(Err(reason))` when the contract refused it.
pub(crate) fn call<T: Transport>(
    rpc: &Rpc<T>,
    oracle: &str,
    function: &str,
    args: Vec<ScVal>,
) -> Result<Result<ScVal, String>, Error> {
    let sim = rpc.simulate(&envelope(SIMULATION_SOURCE, oracle, function, args)?)?;
    Ok(match (sim.result, sim.error) {
        (Some(r), None) => ScVal::from_xdr_base64(&r, Limits::none())
            .map_err(|e| format!("cannot decode the result: {e}")),
        (_, Some(e)) => Err(e),
        (None, None) => Err("no result".into()),
    })
}

pub fn oracle<T: Transport>(rpc: &Rpc<T>, contract: &str) -> Result<Oracle, Error> {
    let bad = |what: &str| Error::Unexpected(format!("oracle {contract}: {what}"));
    let decimals = match call(rpc, contract, "decimals", vec![])? {
        Ok(ScVal::U32(d)) => d,
        other => return Err(bad(&format!("decimals() gave {other:?}"))),
    };
    let base = match call(rpc, contract, "base", vec![])? {
        Ok(v) => asset_name(&v).ok_or_else(|| bad("base() is not an asset"))?,
        Err(e) => return Err(bad(&e)),
    };
    let assets = match call(rpc, contract, "assets", vec![])? {
        Ok(ScVal::Vec(Some(items))) => items
            .iter()
            .filter_map(asset_name)
            .filter(|a| a.starts_with('C'))
            .collect(),
        other => return Err(bad(&format!("assets() gave {other:?}"))),
    };
    Ok(Oracle {
        contract: contract.into(),
        base,
        decimals,
        assets,
    })
}

/// SEP-40 `Asset`: `Stellar(Address)` or `Other(Symbol)`.
fn asset_name(v: &ScVal) -> Option<String> {
    let ScVal::Vec(Some(items)) = v else {
        return None;
    };
    match items.as_slice() {
        [ScVal::Symbol(_), ScVal::Address(a)] => Some(crate::Address::from(a).to_string()),
        [ScVal::Symbol(_), ScVal::Symbol(s)] => Some(s.to_utf8_string_lossy()),
        _ => None,
    }
}

/// `Ok(Err(reason))` when the oracle has no price for the token.
pub fn price<T: Transport>(
    rpc: &Rpc<T>,
    oracle: &str,
    token: &str,
) -> Result<Result<Price, String>, Error> {
    let asset = ScVal::Vec(Some(ScVec(
        vec![
            ScVal::Symbol(ScSymbol("Stellar".try_into().unwrap())),
            ScVal::Address(ScAddress::Contract(keys::contract_id(token)?)),
        ]
        .try_into()
        .unwrap(),
    )));
    Ok(match call(rpc, oracle, "lastprice", vec![asset])? {
        Ok(v) => price_data(&v).ok_or_else(|| "the oracle has no price for it".to_string()),
        Err(e) => Err(format!("the oracle could not price it: {e}")),
    })
}

/// `Option<PriceData { price: i128, timestamp: u64 }>`.
fn price_data(v: &ScVal) -> Option<Price> {
    let ScVal::Map(Some(m)) = v else {
        return None;
    };
    let mut price = None;
    let mut timestamp = None;
    for e in m.iter() {
        match (&e.key, &e.val) {
            (ScVal::Symbol(k), ScVal::I128(p)) if k.to_utf8_string_lossy() == "price" => {
                price = Some(((p.hi as i128) << 64 | p.lo as i128).to_string())
            }
            (ScVal::Symbol(k), ScVal::U64(t)) if k.to_utf8_string_lossy() == "timestamp" => {
                timestamp = Some(*t)
            }
            _ => {}
        }
    }
    Some(Price {
        price: price?,
        timestamp: timestamp?,
    })
}

pub fn value_of(amount: &str, price: &Price, oracle_decimals: u32) -> Option<f64> {
    let a: f64 = amount.parse().ok()?;
    let p: f64 = price.price.parse().ok()?;
    Some(a / 10f64.powi(SAC_DECIMALS as i32) * p / 10f64.powi(oracle_decimals as i32))
}

/// Every positive balance, once per token, with its price: the tokens the report found in
/// storage, plus every token the oracle prices, checked directly. Other tokens are not seen.
pub fn holdings<T: Transport>(
    rpc: &Rpc<T>,
    oracle: &Oracle,
    report: &ContractReport,
) -> Result<Holdings, Error> {
    let mut seen = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    for a in &report.asset_powers {
        if let Some(b) = &a.balance {
            found.push((
                a.token.clone(),
                a.asset.clone(),
                b.amount.clone(),
                "storage",
            ));
        }
    }
    let holder = crate::Address::Contract(report.contract.clone());
    for token in &oracle.assets {
        if found.iter().any(|f| &f.0 == token) {
            continue;
        }
        if let Some(info) = crate::assets::sac_info(rpc, "oracle", token, &holder)? {
            if let Some(b) = info.balance {
                found.push((token.clone(), info.asset, b.amount, "oracle"));
            }
        }
    }
    let mut out = Vec::new();
    for (token, asset, amount, found_by) in found {
        if amount.parse::<i128>().map_or(true, |x| x <= 0) || !seen.insert(token.clone()) {
            continue;
        }
        let (price, unpriced) = match price(rpc, &oracle.contract, &token)? {
            Ok(p) => (Some(p), None),
            Err(reason) => (None, Some(reason)),
        };
        let value = price
            .as_ref()
            .and_then(|p| value_of(&amount, p, oracle.decimals));
        out.push(Holding {
            token,
            found_by,
            asset,
            amount,
            price,
            value,
            unpriced,
        });
    }
    let total = out.iter().filter_map(|h| h.value).fold(0.0, |a, b| a + b);
    Ok(Holdings {
        contract: report.contract.clone(),
        holdings: out,
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellar_xdr::{Int128Parts, ScMap, ScMapEntry};

    fn sym(s: &str) -> ScVal {
        ScVal::Symbol(ScSymbol(s.try_into().unwrap()))
    }

    #[test]
    fn price_data_and_value() {
        let v = ScVal::Map(Some(ScMap(
            vec![
                ScMapEntry {
                    key: sym("price"),
                    val: ScVal::I128(Int128Parts {
                        hi: 0,
                        lo: 1_180_690,
                    }),
                },
                ScMapEntry {
                    key: sym("timestamp"),
                    val: ScVal::U64(1_798_234_200),
                },
            ]
            .try_into()
            .unwrap(),
        )));
        let p = price_data(&v).unwrap();
        assert_eq!(p.price, "1180690");
        assert_eq!(p.timestamp, 1_798_234_200);
        // 699,531,683.75 XLM at 0.1180690 USD
        let usd = value_of("6995316837513698", &p, 7).unwrap();
        assert!((usd - 82_593_006.4).abs() < 1.0, "{usd}");
        assert!(price_data(&ScVal::Void).is_none());
    }

    #[test]
    fn asset_names() {
        let usd = ScVal::Vec(Some(ScVec(
            vec![sym("Other"), sym("USD")].try_into().unwrap(),
        )));
        assert_eq!(asset_name(&usd).as_deref(), Some("USD"));
        assert_eq!(asset_name(&ScVal::U32(1)), None);
    }
}
