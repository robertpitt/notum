use notum_math_expand::Definitions;

#[test]
fn command_tokens_and_balanced_arguments() {
    let mut defs = Definitions::default();
    defs.load(
        r#"
        @define("E") { \mathbb{E} }
        \newcommand{\pair}[2]{\left(#1,#2\right)}
        \newcommand{\next}[1]{\alpha#1}
    "#,
    )
    .unwrap();
    assert_eq!(
        defs.expand(r"\E+\Else+\\E").unwrap(),
        r"\mathbb{E}+\Else+\\E"
    );
    assert_eq!(
        defs.expand(r"\pair{\E}{\pair{c}{\{}}").unwrap(),
        r"\left(\mathbb{E},\left(c,\{\right)\right)"
    );
    assert_eq!(defs.expand(r"\next{x}").unwrap(), r"\alpha x");
    let e = defs.expand(r"α+\pair{y}").unwrap_err();
    assert_eq!(e.offset, "α+".len());
    assert!(e.message.contains("argument 2"));
}

#[test]
fn lexical_shadowing_and_atomic_declarations() {
    let mut defs = Definitions::default();
    defs.define("E", 0, "X").unwrap();
    defs.push_scope();
    defs.define("E", 0, "Y").unwrap();
    assert_eq!(defs.expand(r"\E").unwrap(), "Y");
    assert!(
        defs.load(r#"\newcommand{\Aid}{x} @define("E"){y}"#)
            .is_err()
    );
    assert_eq!(defs.expand(r"\Aid").unwrap(), r"\Aid");
    defs.pop_scope();
    assert_eq!(defs.expand(r"\E").unwrap(), "X");
    assert!(defs.define("frac", 0, "V").is_err());
    assert!(defs.define("Bad", 1, "#2").is_err());
    assert!(defs.define("Bad", 0, "$").is_err());
    assert!(defs.load(r"\newcommand{\Bad}[1][default]{f}").is_err());
}

#[test]
fn recursion_and_growth_are_bounded() {
    let mut defs = Definitions::default();
    defs.load(r"\newcommand{\AAa}{\BBb}\newcommand{\BBb}{\AAa}\newcommand{\repeat}[1]{#1#1}")
        .unwrap();
    let e = defs.expand(r"x+\AAa").unwrap_err();
    assert!(e.message.contains("recursive"));
    assert_eq!(e.offset, 2);
    assert!(
        defs.expand(&format!(r"\repeat{{{}}}", "a".repeat(33000)))
            .is_err()
    );
    assert!(defs.expand_with_budget(r"\repeat{a}", &mut 11).is_err());
    assert!(defs.expand(&r"\repeat{x}".repeat(4097)).is_err());
}

#[test]
fn mapped_substitutions_preserve_unicode_literals_and_join_spaces() {
    let mut defs = Definitions::default();
    defs.load(
        r"\newcommand{\one}{x}\newcommand{\first}[1]{\alpha}\newcommand{\second}[1]{#1+\one}",
    )
    .unwrap();
    let input = r"β+\first{a}y+\second{\one}=\one";
    let mapped = defs.expand_mapped(input).unwrap();
    let output = mapped.text.as_ref();
    assert_eq!(output, r"β+\alpha y+x+x=x");
    let source = |s: &str| {
        let start = output.find(s).unwrap();
        &input[mapped.original_span(start..start + s.len())]
    };
    assert_eq!(source("β+"), "β+");
    assert_eq!(source("alpha"), r"\first{a}");
    assert_eq!(source("y"), "y");
    assert_eq!(source("x"), r"\second{\one}");
    assert_eq!(source("x+x="), r"\second{\one}=");
    assert_eq!(source("=x"), r"=\one");
    assert_eq!(source(output), input);
    assert_eq!(
        mapped.original_span(output.len()..output.len()),
        input.len()..input.len()
    );
}
