//! The solver alone, on fields and tests of its own: it knows no events
//! and no standard tests.

use akhook_cond::{
    Check, Cond, CondError, Field, Fields, Matcher, Matchers, Path, TestError, Type,
};
use serde_json::{Value, json};

/// `{"is": value}`.
struct Is;

#[derive(Debug)]
struct IsCheck(Value);

impl Matcher for Is {
    fn compile(&self, _: &Type, args: &Value) -> Result<Box<dyn Check>, TestError> {
        Ok(Box::new(IsCheck(args.clone())))
    }
}

impl Check for IsCheck {
    fn check(&self, value: &Value) -> bool {
        *value == self.0
    }
}

/// `{"starts": "prefix"}`, on strings only.
struct Starts;

#[derive(Debug)]
struct StartsCheck(String);

impl Matcher for Starts {
    fn compile(&self, ty: &Type, args: &Value) -> Result<Box<dyn Check>, TestError> {
        if *ty != Type::String {
            return Err(TestError::WrongType);
        }
        let prefix = args
            .as_str()
            .ok_or(TestError::Invalid("takes a string".into()))?;
        Ok(Box::new(StartsCheck(prefix.to_owned())))
    }
}

impl Check for StartsCheck {
    fn check(&self, value: &Value) -> bool {
        value.as_str().is_some_and(|s| s.starts_with(&self.0))
    }
}

fn matchers() -> Matchers {
    Matchers::new().with("is", Is).with("starts", Starts)
}

struct Orders;

impl Fields for Orders {
    fn field(&self, name: &str) -> Option<Field> {
        let (path, ty) = match name {
            "customer" => ("customer", Type::String),
            "item.sku" => ("items[].sku", Type::String),
            "item.size" => (
                "items[].size",
                Type::Choice(vec!["s".into(), "m".into(), "l".into()]),
            ),
            "coupon" => ("coupons[]", Type::String),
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
    cond.compile(&Orders, &matchers()).unwrap().solve(&value)
}

#[test]
fn fields_through_one_array_share_its_element() {
    let order = json!({"customer": "ada", "items": [
        {"sku": "tee", "size": "s"},
        {"sku": "hat", "size": "l"}
    ]});
    let large_tee = json!({"all": [
        {"match": {"field": "item.sku", "test": {"is": "tee"}}},
        {"match": {"field": "item.size", "test": {"is": "l"}}}
    ]});
    assert!(solve(large_tee, order.clone()).is_empty());

    let large = json!({"match": {"field": "item.size", "test": {"is": "l"}}});
    assert_eq!(solve(large, order.clone()), vec![vec![1]]);

    let whole = json!({"match": {"field": "customer", "test": {"starts": "a"}}});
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
            {"match": {"field": "item.sku", "test": {"is": "hat"}}},
            {"match": {"field": "coupon", "test": {"starts": "HATS"}}}
        ]},
        {"all": [
            {"match": {"field": "item.sku", "test": {"is": "tee"}}},
            {"match": {"field": "coupon", "test": {"starts": "TEES"}}}
        ]}
    ]});
    assert_eq!(solve(matching_coupon, order), vec![vec![0, 1], vec![1, 0]]);
}

#[test]
fn a_tree_through_an_empty_array_never_holds() {
    let not_hat = json!({"not": {"match": {"field": "item.sku", "test": {"is": "hat"}}}});
    assert!(solve(not_hat.clone(), json!({"items": []})).is_empty());
    assert!(solve(not_hat, json!({})).is_empty());
}

#[test]
fn tests_are_looked_up_and_checked_against_the_field() {
    let compile = |cond: Value| {
        let cond: Cond = serde_json::from_value(cond).unwrap();
        cond.compile(&Orders, &matchers()).unwrap_err()
    };
    assert_eq!(
        compile(json!({"match": {"field": "customer", "test": {"glob": "a*"}}})),
        CondError::UnknownTest("glob".into())
    );
    assert_eq!(
        compile(json!({"match": {"field": "item.size", "test": {"starts": "x"}}})),
        CondError::WrongType {
            field: "item.size".into(),
            test: "starts".into(),
            ty: Type::Choice(vec!["s".into(), "m".into(), "l".into()]),
        }
    );
    assert_eq!(
        compile(json!({"match": {"field": "customer", "test": {"starts": 1}}})),
        CondError::Invalid {
            field: "customer".into(),
            test: "starts".into(),
            reason: "takes a string".into(),
        }
    );
}
