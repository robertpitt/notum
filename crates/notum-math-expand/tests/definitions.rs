use notum_math_expand::Definitions;

#[test]
fn explicit_commands_accept_single_tokens_and_keep_invocation_spans() {
    let mut defs = Definitions::notum();
    defs.load(
        r#"\newcommand{\deriv}[2]{\frac{\mathrm{d} #1}{\mathrm{d} #2}}
        @define("First", args: 1) { (#1) }
        \newcommand{\Pwr}[2][2]{#2^{#1}}"#,
    )
    .unwrap();
    for (bare, braced) in [
        (r"\deriv ux", r"\deriv{u}{x}"),
        (r"\deriv \rho x", r"\deriv{\rho}{x}"),
        (r"\First αβ", r"\First{α}β"),
        (r"\Pwr 3+\Pwr[4]z", r"\Pwr{3}+\Pwr[4]{z}"),
    ] {
        assert_eq!(defs.expand(bare).unwrap(), defs.expand(braced).unwrap());
    }
    let src = r"β+\deriv \rho x+y";
    let mapped = defs.expand_mapped(src).unwrap();
    let i = mapped.text.find("rho").unwrap();
    assert_eq!(&src[mapped.original_span(i..i + 3)], r"\deriv \rho x");
    for bad in [
        r"\deriv a",
        r"\First{a",
        r"\First}",
        r"\First&",
        r"\First\\",
        r"\First_1",
    ] {
        assert!(defs.expand(bad).is_err(), "{bad}");
    }
    // Conventional syntax outside the expansion engine is left alone.
    assert_eq!(defs.expand(r"\norm x").unwrap(), r"\norm x");
}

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
    assert!(defs.load(r"\newcommand{\Bad}[0][default]{f}").is_err());
}

#[test]
fn optional_first_argument_preserves_scope_whitespace_and_spans() {
    let mut defs = Definitions::notum();
    defs.load(
        r"\newcommand{\norm}[1][\cdot]{\lvert #1 \rvert}
        \newcommand{\Tuple}[3][a]{(#1,#2,#3)}",
    )
    .unwrap();
    assert_eq!(
        defs.expand(r"\norm+\norm[β]").unwrap(),
        r"\lvert \cdot \rvert+\lvert β \rvert"
    );
    assert_eq!(
        defs.expand(r"\Tuple{x}{y} \Tuple [b]{x}{y}").unwrap(),
        "(a,x,y) (b,x,y)"
    );
    assert_eq!(defs.expand(r"\Tuple[]{x}{y}").unwrap(), "(,x,y)");
    assert_eq!(
        defs.expand(r"\Tuple[{\sqrt[3]{x}}]{x}{y}").unwrap(),
        r"({\sqrt[3]{x}},x,y)"
    );
    let input = r"β+\norm [x] + \norm y";
    let mapped = defs.expand_mapped(input).unwrap();
    let x = mapped.text.find('x').unwrap();
    let dot = mapped.text.find(r"\cdot").unwrap();
    assert_eq!(&input[mapped.original_span(x..x + 1)], r"\norm [x]");
    assert_eq!(&input[mapped.original_span(dot..dot + 5)], r"\norm");
    let y = mapped.text.find('y').unwrap();
    assert_eq!(&input[mapped.original_span(y..y + 1)], "y");
    defs.push_scope();
    defs.load(r"\newcommand{\norm}[1][z]{#1^2}").unwrap();
    assert_eq!(defs.expand(r"\norm+\norm[x]").unwrap(), "z^2+x^2");
    defs.pop_scope();
    assert_eq!(defs.expand(r"\norm").unwrap(), r"\lvert \cdot \rvert");
}

#[test]
fn optional_arguments_keep_the_existing_expansion_limits() {
    let mut defs = Definitions::default();
    for default in [
        r"\input{x}",
        r"\def\inner{x}",
        "#1",
        "@",
        "$",
        "//",
        "%",
        r"\sqrt[3]{x}",
        &"a".repeat(4097),
    ] {
        let input =
            format!(r"\newcommand{{\Before}}{{x}}\newcommand{{\Unsafe}}[1][{default}]{{#1}}");
        assert!(defs.load(&input).is_err(), "{default}");
        assert_eq!(defs.expand(r"\Before").unwrap(), r"\Before");
    }
    defs.load(r"\newcommand{\Pair}[2][a]{#1+#2}\newcommand{\Loop}[1][\Loop]{#1}")
        .unwrap();
    for input in [
        r"λ+\Pair[bad",
        r"λ+\Pair[x]",
        r"λ+\Pair[x[y]]{y}",
        r"λ+\Loop",
    ] {
        assert_eq!(defs.expand(input).unwrap_err().offset, "λ+".len());
    }
    assert!(defs.expand_with_budget(r"\Pair{y}", &mut 8).is_err());
    let big = "x".repeat(4096);
    defs.load(&format!(r"\newcommand{{\BigDefault}}[1][{big}]{{#1}}"))
        .unwrap();
    assert_eq!(defs.expand(r"\BigDefault").unwrap(), big);
    assert!(defs.expand(&r"\BigDefault".repeat(17)).is_err());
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
