# Writing Notum

Each fenced example below is an independent manuscript. [Five complete starter documents](themes.md) cover theme choice, charts, tables and page breaks. Look up detailed [argument types](schema.md) and [production rules](grammar.md) as needed.

## Text, structure and references

Write UTF-8. Separate paragraphs with blank lines. Use `//` on its own line for a comment. Commands begin with `@`. Supply positional arguments first, then named fields. Braces hold content. Omit empty parentheses for built-ins. Use double quotes for strings, bare names for identifiers, `on` or `off` for switches, and explicit units such as `11pt` and `4mm`.

Use `#`, `##`, `###` for three heading levels. Add stable labels with `{#key}` or `id: key`. Use `[#key]` for an automatic reference or `[words](#key)` for custom text. Keep labels unique. Use `*italic*`, `**bold**`, backticks for literal text and `\@` or `\$` for literal markers. Use fenced code for multiline listings.

```notum
@title { Field notes }
@author { Jo Chen }

# A second visit {#visit}

We found **two** nests.@footnote{Both were empty.}

- Photograph the bank.
- Record the time.

## Records

See [the visit](#visit) and [the project](https://example.org).
```

## Theme, styles and layout

Declare the theme once near the top. Put shared visual settings under role names, then use named styles for exceptions. Use `@page` to override page settings, `@pagebreak` for a forced break and `@columns` for flowing columns. Put independent side-by-side content in a row of boxes. Running text can interpolate `${page}` and `${pages}`.

```notum
@theme(report) {
    section { color: "#185B51", size: 17pt, leading: 22pt }
}
@page(A4, margin: 22mm, footer: "${page} / ${pages}")
@style(lead, for: paragraph) { size: 13pt, leading: 18pt, face: italic }

# Two routes

@paragraph(style: lead) { Both paths end at the pier. }

@row(gap: 6mm) {
    @box(width: 48%) { **North** follows the river. }
    @box { **South** passes the mill. }
}
```

## Tables, charts and files

Use the first row for column names and give every row the same logical width. Match quoted series names to headers exactly. Put units in the headings or caption. For a table and chart together use one `@data` block as in the [report starter](../assets/report.notum). For a local CSV use `@data(id: counts, source: "data/counts.csv")`. Give each figure a concise description of its content or trend.

```notum
@table(id: spans, caption: "Bridge lengths", align: [left, right]) {
    Bridge | Length (m)
    West   | 36
    East   | 48
}

The east bridge is 12 metres longer, as shown in [#spans].
```

Use `@figure("images/map.png", height: 45mm, caption: "Walking route", alt: "Path from station to pier")` for local artwork. Use PNG or restricted SVG with numeric dimensions and the SVG namespace. Avoid external references, stylesheets, transforms and scripts. Resolve every referenced path from the root manuscript directory, even inside an included fragment. Keep dependencies beneath that directory. Absolute paths, symlinks, parent traversal and cycles are rejected. Place `@include("sections/method.notum")` alone at a block boundary.

## Maths, citations and bibliography

Use a single dollar pair for inline maths. Give displayed expressions an `@equation` body. Use braces for grouped exponents and subscripts. For a local BibTeX file use `@sources("refs.bib")`. Citation keys use their own namespace. Put `@bibliography` last. Replace these fictional details with verified source material.

```notum
@sources {
    @book{field, author={Field, Ana}, title={Counting Birds},
          year={2024}, publisher={Marsh Press}}
}
# Mean count

For $n$ visits the average is given by [#mean]. See [@field, p. 12].

@equation(id: mean) { \bar{x} = \frac{1}{n} \sum_{i=1}^{n} x_i }

@bibliography(style: apa)
```

## Drawings and plots

Inside graphics, use the child command by its short name. For example the schema entry `@draw.arrow` becomes `@arrow` in the drawing. Canvas coordinates are unitless. Keep labels and arrowheads inside the canvas.

```notum
@draw(height: 30mm, alt: "An arrow leads from intake to review.") {
    @canvas(width: 320, height: 70)
    @label((50,35), "Intake")
    @arrow((90,35),(230,35))
    @label((270,35), "Review")
}

@plot(domain: -2..=2, range: 0..=4, caption: "A square function",
      alt: "The curve falls from four to zero and rises back to four.") {
    @function(x^2)
}
```

## Repeated content

Declare bindings before use. Supply expressions directly as arguments. In prose and strings use `${expression}`. A component can take parameters and insert its caller's body with `@content`. Ranges exclude the upper endpoint with `..` and include it with `..=`.

```notum
@let days = ["Monday", "Tuesday"]
@define shift(day: string) {
    @paragraph { **${day}** }
    @content
}
@for day in days {
    @shift(day) { Open the east gate at nine. }
}
```
