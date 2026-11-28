//! The solver alone, on its own schema: it knows no events.

use akhook_core::cond::{Cond, Field, Path, Schema, Type};
use serde_json::{Value, json};

struct Orders;

impl Schema for Orders {
    fn field(&self, name: &str) -> Option<Field> {
        let (path, ty) = match name {
            "customer" => ("customer", Type::Text),
            "item.sku" => ("items[].sku", Type::Text),
            "item.size" => (
                "items[].size",
                Type::Choice(vec!["s".into(), "m".into(), "l".into()]),
            ),
            "coupon" => ("coupons[]", Type::Text),
            _ => return None,
        };
        Some(Field {
            path: Path::parse(path),
            ty,
        })
    }
}

fn solve(cond: Value, value: Value) -> Vec<Vec<usize>> {
    let cond: Cond = serde_json::from_value(cond).unwrap();
    cond.compile(&Orders).unwrap().solve(&value)
}

#[test]
fn fields_through_one_array_share_its_element() {
    let order = json!({"customer": "ada", "items": [
        {"sku": "tee", "size": "s"},
        {"sku": "hat", "size": "l"}
    ]});
    let large_tee = json!({"all": [
        {"match": {"field": "item.sku", "test": {"eq": "tee"}}},
        {"match": {"field": "item.size", "test": {"eq": "l"}}}
    ]});
    assert!(solve(large_tee, order.clone()).is_empty());

    let large = json!({"match": {"field": "item.size", "test": {"eq": "l"}}});
    assert_eq!(solve(large, order.clone()), vec![vec![1]]);

    let whole = json!({"match": {"field": "customer", "test": {"glob": "a*"}}});
    assert_eq!(solve(whole, order), vec![Vec::<usize>::new()]);
}

#[test]
fn different_arrays_pair_every_element() {
    let order = json!({
        "items": [{"sku": "tee"}, {"sku": "hat"}],
        "coupons": ["HATS10", "TEES5"]
    });
    let matching_coupon = json!({"any": [
        {"all": [
            {"match": {"field": "item.sku", "test": {"eq": "hat"}}},
            {"match": {"field": "coupon", "test": {"regex": "^HATS"}}}
        ]},
        {"all": [
            {"match": {"field": "item.sku", "test": {"eq": "tee"}}},
            {"match": {"field": "coupon", "test": {"regex": "^TEES"}}}
        ]}
    ]});
    assert_eq!(solve(matching_coupon, order), vec![vec![0, 1], vec![1, 0]]);
}

#[test]
fn a_tree_through_an_empty_array_never_holds() {
    let not_hat = json!({"not": {"match": {"field": "item.sku", "test": {"eq": "hat"}}}});
    assert!(solve(not_hat.clone(), json!({"items": []})).is_empty());
    assert!(solve(not_hat, json!({})).is_empty());
}
