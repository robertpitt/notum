use notum_expr::{Env, Value};

fn rendered(s: &str) -> String {
    Env::default().eval(s).unwrap().render().unwrap()
}

#[test]
fn units_precedence_and_round_trip() {
    assert_eq!(rendered("2mm + 4mm * 3"), "14mm");
    assert_eq!(rendered("25.4mm + 72pt"), "50.8mm");
    assert_eq!(rendered("72pt / 25.4mm"), "1");
    assert_eq!(rendered("50% + 10%"), "60%");
    assert_eq!(rendered("25% * 8mm"), "2mm");
    assert_eq!(rendered("-(1+2)^2"), "-9");
    assert_eq!(rendered("2^3^2"), "512");
    assert_eq!(rendered("true || 1 / 0 == 0"), "true");
    assert_eq!(rendered("false && (1/0 > 2)"), "false");
    assert_eq!(rendered("round(3.75)"), "4");
    assert_eq!(rendered("min(12mm, 3mm)"), "3mm");
}

#[test]
fn functions_use_declaration_scope() {
    let mut env = Env::default();
    env.bind("gap", env.eval("2mm").unwrap()).unwrap();
    env.define("pad", &["n: number"], "n * gap").unwrap();
    let old = env.clone();
    env.push_scope();
    env.bind("gap", env.eval("7mm").unwrap()).unwrap();
    assert_eq!(env.eval("pad(3) + gap").unwrap().render().unwrap(), "13mm");
    assert_eq!(old.eval("gap").unwrap().render().unwrap(), "2mm");
    assert!(env.bind("gap", Value::Bool(true)).is_err());
    assert!(env.eval("pad(true)").is_err());
    assert!(env.eval("pad()").is_err());
    env.pop_scope();
    assert_eq!(env.eval("gap").unwrap().render().unwrap(), "2mm");
}

#[test]
fn lists_records_and_ranges() {
    assert_eq!(
        rendered(r#"[{label:"é"}, {label:"🎶"}][1].label + "!""#),
        "🎶!"
    );
    assert_eq!(rendered(r#"len("hé😃")"#), "3");
    assert_eq!(rendered("len(2..5)"), "3");
    assert_eq!(rendered("len(2..=5)"), "4");
    assert_eq!(rendered("(0..3)[2]"), "2");
    assert!(Env::default().eval("0..2").unwrap().render().is_err());
}

#[test]
fn rejected_inputs_and_offsets() {
    let env = Env::default();
    for s in [
        "",
        "1 +",
        "1mm + 1",
        "2pt * 3mm",
        "1/0",
        "0..1000000",
        "1e999",
        "false && (",
        "[][-1]",
        "[1][3]",
        "[1][4294967296]",
        "{a: 1, a:2}",
        "{a:1}.x",
        "\"unterminated",
        "true ||",
        "sqrt(-1)",
        "unknown()",
        "1.2.3",
        "2px",
        "true + false",
        "1 + true",
        "1 % 0",
    ] {
        let e = env.eval(s).expect_err(s);
        assert!(s.is_char_boundary(e.offset), "{s}: {e:?}");
    }
    assert_eq!(env.eval("\"café\" + typo").unwrap_err().offset, 10);
    assert!(env.eval(&"(".repeat(8192)).is_err());
}

#[test]
fn pure_function_and_resource_limits() {
    let mut env = Env::default();
    assert!(env.define("recursive", &["n"], "recursive(n)").is_err());
    assert!(env.define("broken", &["n", "n"], "n").is_err());
    assert!(env.define("broken", &["n: bad"], "n").is_err());
    env.define("repeat", &["s"], "s+s").unwrap();
    env.define("quad", &["s"], "repeat(repeat(s))").unwrap();
    assert_eq!(
        env.eval(r#"quad("α")"#).unwrap(),
        Value::String("αααα".into())
    );
    assert!(
        env.eval(&format!("{}\"text\"{}", "quad(".repeat(10), ")".repeat(10)))
            .is_err()
    );
}

#[test]
fn repeated_calls_share_a_program_budget() {
    let env = Env::default();
    let mut budget = 300_000;
    let first = env.eval_with_budget("len(0..4096)", &mut budget).unwrap();
    assert_eq!(first, Value::Number(4096.));
    assert!(env.eval_with_budget("len(0..4096)", &mut budget).is_err());
    assert!(env.eval_with_budget("1", &mut 0).is_err());
}

#[test]
fn names_shadow_without_retroactive_capture() {
    let mut env = Env::default();
    env.define("n", &["x: int"], "x * 2").unwrap();
    env.define("old", &[], "n(4)").unwrap();
    env.push_scope();
    env.define("n", &[], "9").unwrap();
    assert_eq!(env.eval("n() + old()").unwrap(), Value::Number(17.));
    env.pop_scope();
    assert!(env.eval("n(3.5)").is_err());
    assert!(env.eval("n(2)").is_ok());
}

#[test]
fn rejected_data_and_string_escapes() {
    let mut env = Env::default();
    assert!(env.bind("huge", Value::Number(f64::INFINITY)).is_err());
    assert!(
        env.bind("huge", Value::List(vec![Value::Bool(true); 4097]))
            .is_err()
    );
    assert_eq!(rendered(r#""Line\n\\end\"""#), "Line\n\\end\"");
    assert_eq!(rendered(r#"{"a b": 42}["a b"]"#), "42");
    assert_eq!(rendered("pt(25.4mm)"), "72pt");
    assert_eq!(rendered("mm(72pt)"), "25.4mm");
    assert_eq!(rendered("13 % 5"), "3");
    assert_eq!(rendered("-2^2"), "-4");
}
