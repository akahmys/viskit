//! `Calculator`'s expressions, value by value: precedence, associativity, unary minus,
//! functions, arrays and what it refuses (ADR-0046).

use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use viskit_core::{Array, Association, Attributes, CellArray, DataArray, Points, PolyData};
use viskit_filters::{Calculator, Filter};

fn dataset() -> PolyData {
    let mut pd = Attributes::new();
    pd.push(Array::new("a", 1, DataArray::F64(Arc::from([2.0, 0.5]))).expect("a"));
    pd.push(Array::new("b", 1, DataArray::I32(Arc::from([3, 4]))).expect("b"));
    pd.push(Array::new("v", 2, DataArray::F64(Arc::from([1.0, 2.0, 3.0, 4.0]))).expect("v"));
    PolyData::new(
        Points::new(DataArray::F64(Arc::from([0.0; 6]))).expect("points"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(pd)
    .expect("pd")
}

fn eval(expr: &str) -> Vec<f64> {
    let out = Calculator::new(Association::Point, "r", expr).execute(&dataset()).expect(expr);
    let DataArray::F64(r) = out.point_data().get("r").expect("r").data() else {
        panic!("the result is not F64");
    };
    r.to_vec()
}

fn eval_const(expr: &str) -> f64 {
    let r = eval(expr);
    assert_eq!(r[0].to_bits(), r[1].to_bits(), "{expr} differs between points");
    r[0]
}

#[test]
fn operators_bind_by_precedence_and_power_and_minus_to_the_right() {
    for (expr, expected) in [
        ("2+3*4", 14.0),
        ("2*3+4", 10.0),
        ("(2+3)*4", 20.0),
        ("8-3-2", 3.0),
        ("16/4/2", 2.0),
        ("2^3^2", 512.0),
        ("-2^2", -4.0),
        ("2*-3", -6.0),
        ("--3", 3.0),
        ("5-3", 2.0),
        ("6/4", 1.5),
        ("2+5", 7.0),
    ] {
        assert_eq!(eval_const(expr).to_bits(), f64::to_bits(expected), "{expr}");
    }
}

#[test]
fn functions_apply_to_their_argument() {
    for (expr, expected) in [
        ("sin(0)", 0.0),
        ("cos(0)", 1.0),
        ("abs(-2.5)", 2.5),
        ("sqrt(16)", 4.0),
        ("sqrt(16)*2", 8.0),
    ] {
        assert_eq!(eval_const(expr).to_bits(), f64::to_bits(expected), "{expr}");
    }
    assert_eq!(eval("sin(a)"), [2.0_f64.sin(), 0.5_f64.sin()]);
    assert_eq!(eval("cos(a)"), [2.0_f64.cos(), 0.5_f64.cos()]);
}

#[test]
fn arrays_load_each_point_s_value_whatever_their_order_and_repetition() {
    assert_eq!(eval("a-b"), [-1.0, -3.5]);
    assert_eq!(eval("b-a"), [1.0, 3.5]);
    assert_eq!(eval("a*b+a"), [8.0, 2.5]);
    assert_eq!(eval("a+2"), [4.0, 2.5]);
    assert_eq!(eval("2/a"), [1.0, 4.0]);
}

/// Evaluates on another thread and fails after five seconds, far past the microseconds it
/// takes, so that a tokenizer that never ends fails a test.
fn eval_in_time(expr: &'static str) -> Vec<f64> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || send.send(eval(expr)).expect("send"));
    receive.recv_timeout(Duration::from_secs(5)).expect("the evaluation never ended")
}

#[test]
fn whitespace_numbers_and_names_are_read_to_their_end() {
    assert_eq!(eval_in_time("  a +\tb * 2 "), [8.0, 8.5]);
    assert_eq!(eval_in_time("12.5-a"), [10.5, 12.0]);
    assert_eq!(eval_in_time("a*10"), [20.0, 5.0]);
}

#[test]
fn a_missing_array_a_vector_or_an_unknown_symbol_is_refused() {
    assert!(matches!(
        Calculator::new(Association::Point, "r", "c+1").execute(&dataset()),
        Err(viskit_filters::Error::MissingArray { .. })
    ));
    assert!(matches!(
        Calculator::new(Association::Point, "r", "v*2").execute(&dataset()),
        Err(viskit_filters::Error::ScalarComponents { .. })
    ));
    for expr in ["a $ b", "1..2"] {
        assert!(
            matches!(
                Calculator::new(Association::Point, "r", expr).execute(&dataset()),
                Err(viskit_filters::Error::InvalidExpression(_))
            ),
            "{expr}"
        );
    }
}
