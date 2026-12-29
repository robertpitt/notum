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
        "2fr",
        "2pc",
        "1emx",
        "1e+",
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
fn builtins_remain_available_in_every_scope() {
    let mut env = Env::default();
    for name in [
        "pi", "e", "true", "false", "min", "max", "len", "str", "upper", "lower", "abs", "round",
        "ceil", "floor", "sqrt", "sin", "cos", "tan", "mm", "pt", "cm", "inch", "px", "em",
    ] {
        assert!(env.bind(name, Value::Number(1.)).is_err(), "{name}");
        env.push_scope();
        assert!(env.define(name, &[], "2").is_err(), "{name}");
        assert!(env.define("test", &[name], "3").is_err(), "{name}");
        env.pop_scope();
    }
    assert_eq!(env.eval("cos(pi)").unwrap(), Value::Number(-1.));
    assert_eq!(rendered("{pi: 1, len: 2}.len + len([e])"), "3");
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

#[test]
fn length_literals_preserve_units_and_scientific_notation() {
    for (source, expected) in [
        ("2.5cm", "2.5cm"),
        ("1in", "1in"),
        ("-4px", "-4px"),
        (".75em", "0.75em"),
        ("1e2em", "100em"),
        ("1E-2in", "0.01in"),
        ("1e-3", "0.001"),
        ("0em", "0em"),
        ("cm(2)", "2cm"),
        ("inch(3)", "3in"),
        ("px(12)", "12px"),
        ("em(1.25)", "1.25em"),
    ] {
        assert_eq!(rendered(source), expected, "{source}");
    }
}

#[test]
fn physical_lengths_convert_for_arithmetic_and_comparison() {
    for (source, expected) in [
        ("1cm + 10mm", "2cm"),
        ("1in + 72pt", "2in"),
        ("96px - 0.5in", "48px"),
        ("px(72pt)", "96px"),
        ("pt(96px)", "72pt"),
        ("inch(96px)", "1in"),
        ("cm(1in)", "2.54cm"),
        ("mm(1in)", "25.4mm"),
        ("144pt / 96px", "2"),
        ("96px == 1in", "true"),
        ("1cm < 1in", "true"),
        ("min(2in, 96px)", "96px"),
    ] {
        assert_eq!(rendered(source), expected, "{source}");
    }
}

#[test]
fn em_remains_relative_until_layout() {
    for (source, expected) in [
        ("1em + .25em", "1.25em"),
        ("50% * 3em", "1.5em"),
        ("2em / 0.5em", "4"),
        ("em(2em) > 1em", "true"),
    ] {
        assert_eq!(rendered(source), expected, "{source}");
    }
    let env = Env::default();
    for source in [
        "1em + 12pt",
        "1cm - 2em",
        "2em / 1in",
        "1em == 16px",
        "em(2pt)",
        "px(1em)",
    ] {
        let err = env.eval(source).expect_err(source);
        assert!(err.message.contains("em"), "{source}: {err}");
        assert!(source.is_char_boundary(err.offset));
    }
    for source in ["1em * 2em", "inch(3%)", "in(1)", "1fr", "1e308in + 1e308in"] {
        assert!(env.eval(source).is_err(), "{source}");
    }
}
