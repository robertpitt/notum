# Command schema

Search for the exact command, then look up capitalised groups such as `Text` or `Running`
in the same file. Groups expand in place. A qualified name such as `@draw.line` means
`@line` inside `@draw`. The `@inline` prefix marks commands used in prose, such as
`@ref` and `@link`. Use [grammar.md](grammar.md) for bodies, nesting and special forms.

Read positional fields from left to right, then supply named fields in any order.
Each field can be supplied once. A dash means no fields. Omit unused parentheses.
Bounds include both endpoints. Switches take `on`, `off`, `true` or `false`.
Labels must be unique. Reserve the prefixes `bib-`, `math-`, `f0-`, `f1-` and `f2-`.

## Common field types

| Type | How to supply it |
| --- | --- |
| StyleList | A style name or a list of 1–32 names. Later styles take precedence. Explicit fields win. |
| PaperSize | A named sheet such as `A4` or `Letter`. See the paper tables in the grammar. For a custom size set both width and height. |
| Font family | Set `font` and `math_font` independently. The built-ins are `latin-modern` and `pagella`. |
| Color, Ink | Use a quoted RGB value like `"#174AA1"` or ink, gray, teal, blue, orange, gold, purple, red, white or black. Each has a light- variant. Ink also accepts `none`. |
| Opacity, Stroke | Opacity is 0–1. Use a positive absolute stroke width up to 64 pt. |
| BoxWidth | A percentage, a positive fractional share such as `2fr`, `auto` or `fill`. |
| TrackWidths | A list such as `[40%, 1fr, 2fr]`. Reserve gaps before percentages and distribute the rest by share. Percentages alone must total 100%. |
| TableWidths | Track sizes or positive physical lengths, one per column. |
| AlignmentList | One of `left`, `center`, `right` or `decimal` per column, for example `[left, decimal]`. |

## Source and notation

Unit | Meaning
--- | ---
`pt, mm, cm, in, px` | `Points, millimetres, centimetres, inches and fixed pixels. Use these for pages, strokes and plot thickness.`
`em` | `On size, use the inherited font size or the theme’s size for that role. On leading, inset, space_before, space_after and tag_size, use the resulting font size.`
`%` | `A share of the available width.`
`fr` | `A share of the remaining width. In [1fr, 2fr] the second track gets twice as much as the first.`

## Arguments and values

Signature | Meaning
--- | ---
`name!: Type` | `Required field. For example, count!: Integer[1..8] requires a count from 1 to 8.`
`name: Type` | `Optional field. An omitted field can inherit a value.`
`name...!: Type` | `One or more positional operands, all of the given type.`
`name: Type = value` | `Default when omitted. For example, gap: mm[0..] = 6mm sets a 6 mm gap.`
`left / center / right` | `Choose one of the listed words.`

Type | Accepted value
--- | ---
`Number, Integer` | `A finite number or, for Integer, unsigned decimal digits.`
`Length, pt, mm` | `Use any absolute unit. Bounds are in points unless the signature specifies mm.`
`Percentage` | `A number greater than zero and at most 100 followed by a percent sign.`
`String, StringOrOff` | `A double-quoted string. StringOrOff also accepts the bare word off.`
`AssetPath` | `A quoted path or an allowed image URI.`
`Identifier, Dataset` | `A key of at most 512 bytes.`
`Label, Reference` | `A key of at most 512 bytes, optionally quoted.`
`DatasetColumn` | `A quoted column heading.`
`MathLabel` | `A string or one complete inline formula.`

## Document structure

Command or group | Positional fields | Named fields
--- | --- | ---
`Text` | `—` | `text_align: left / center / right, style: StyleList, size: pt[6..64], leading: pt[6..72], color: Color, face: regular / italic / bold, space_after: pt[0..144]`
`@title` | `—` | `Text, short_title: String, keywords: String, conference: String, date: String, location: String, doi: String, isbn: String`
`@author` | `—` | `Text, affiliation: String, department: String, city: String, country: String, email: String, orcid: String, corresponding: Switch = off`
`@abstract` | `—` | `Text, inset: pt[0..144]`
`@chapter, @appendix, @subsection, @subsubsection` | `—` | `Text, id: Label`
`@section` | `—` | `Text, id: Label, level: 1 / 2 / 3 = 1`
`@theorem` | `—` | `Text, id: Label, name: String, counter: Identifier, numbering: document / section / division / off, title: String, tag: String`
`@proof` | `—` | `id: Label`
`@outline` | `kind!: sections / figures / tables` | `pages: Switch = off, depth: 1 / 2 / 3 = 3`
`@entry` | `term!: String` | `target!: Reference`
`@sources` | `path: AssetPath` | `—`
`@bibliography` | `—` | `style: ieee / apa = ieee`
`@include` | `path!: AssetPath` | `—`

## Headings, lists and code

Command or group | Positional fields | Named fields
--- | --- | ---
`@list` | `kind: unordered / ordered = unordered` | `markers: Switch`
`@code` | `—` | `style: StyleList, language: Identifier, frame: Switch = off, numbers: Switch = off, highlight: Switch = off, monospace: Switch = off, size: pt[6..64], leading: pt[6..72], color: Color, fill: Color, border: Color, space_after: pt[0..144], escaped: Switch`

## Links and citations

Command or group | Positional fields | Named fields
--- | --- | ---
`@inline.ref` | `label!: Reference` | `text: String`
`@inline.link` | `url!: String` | `—`

## Pages and paragraphs

Command or group | Positional fields | Named fields
--- | --- | ---
`Flow` | `—` | `style: StyleList, master: Identifier, widths: TrackWidths, balance: Switch`
`Heads` | `—` | `header: StringOrOff, header_left: StringOrOff, header_center: StringOrOff, header_right: StringOrOff`
`Running` | `—` | `Heads, footer: StringOrOff, footer_left: StringOrOff, footer_center: StringOrOff, footer_right: StringOrOff`
`Furniture` | `—` | `running_size: pt[6..64], running_face: regular / italic / bold, running_gap: pt[0..144]`
`Families` | `—` | `font: Identifier, math_font: Identifier, link_color: Color`
`Paper` | `—` | `orientation: portrait / landscape, width: mm[25..500], height: mm[25..500], margin: mm[0..], margin_x: mm[0..], margin_y: mm[0..]`
`Margins` | `—` | `side_note: String, tab: String, headwords: auto / off = off`
`Type` | `—` | `optical: Switch = off, face: regular / italic / bold = regular, byline_face: regular / italic / bold = regular, dropcap: 2 / 3, grid: pt[1..842]`
`Language` | `—` | `language: LanguageTag, features: FeatureMap, hyphenate: en-us / off = off`
`@page` | `paper: PaperSize = A4` | `master: Identifier, style: StyleList, template: article, background: Color, Paper, Margins, Running, Type, Language, Furniture, Families`
`@columns` | `count!: 1 / 2 / 3 / 4 / 5 / 6` | `Flow, gap: mm[0..] = 6mm`
`@pagebreak` | `paper: PaperSize` | `Paper, Flow, columns: 1 / 2 / 3 / 4 / 5 / 6, gap: mm[0..], Running`
`Paragraph` | `—` | `Text, keep_next: Switch, widows: Integer[1..16], orphans: Integer[1..16], lang: LanguageTag, span: column / all = column`
`@paragraph` | `—` | `Paragraph`

## Rows, panels and grids

Command or group | Positional fields | Named fields
--- | --- | ---
`Row` | `—` | `style: StyleList, gap: mm[0..] = 4mm, span: column / all = column`
`@row` | `—` | `Row`
`@row.box` | `—` | `width: BoxWidth, tracks: Integer[1..8]`
`@panel` | `—` | `Row, id: Label, caption!: String`
`@panel.box, @panel.subfigure` | `—` | `width: BoxWidth, id: Label, caption: String`
`@grid` | `—` | `Row, master: Identifier, widths: TrackWidths, columns: Integer[1..8], regions: RegionList`
`@grid.cell` | `—` | `span: Integer[1..8]`
`@grid.region` | `name!: Identifier` | `—`

## Themes and styles

Command or group | Positional fields | Named fields
--- | --- | ---
`@theme` | `name!: article / report / book / letter / slides` | `—`
`@style` | `name!: Identifier` | `for: Identifier, extends: Identifier`
`@template, @master` | `name!: Identifier` | `extends: Identifier`
`Paint` | `—` | `fill: Ink, stroke: Stroke, dash: solid / dashed / dotted, opacity: Opacity, arrows: none / start / end / both`
`Nodes` | `—` | `node_shape: rect / pill / circle / diamond / rounded / ellipse, node_color: Color, node_fill: Color, node_stroke: Stroke, edge_color: Color, edge_stroke: Stroke`
`Cells` | `—` | `padding: Length[0..72], header_face: regular / italic / bold, cell_face: regular / italic / bold, header_fill: Color, header_color: Color, cell_color: Color`
`@with` | `—` | `Paragraph, Paint, Nodes, Cells, thickness: Thickness, shape: rect / pill / circle / diamond / rounded / ellipse`

## Tables and datasets

Command or group | Positional fields | Named fields
--- | --- | ---
`@data` | `—` | `id!: Identifier, source: AssetPath`
`@table` | `—` | `style: StyleList, float: here / next / top, id: Label, span: column / all = column, caption: String, note: String, data: Dataset, align: AlignmentList, widths: TableWidths, Cells, rules: rows / grid / none / header = rows, stripe: Switch = off, rich: Switch, escaped: Switch = off, header: plain / shaded = plain`
`@table.span, @table.rows` | `count!: Integer[2..256]` | `—`

## Images and charts

Command or group | Positional fields | Named fields
--- | --- | ---
`Graphic` | `—` | `style: StyleList, float: here / next / top, id: Label, alt: String, width: Percentage = 100%, span: column / all = column`
`Left` | `—` | `Graphic, align: left / center / right = left`
`Centre` | `—` | `Graphic, align: left / center / right = center, caption: String`
`@figure` | `source!: AssetPath` | `Left, caption: String, height: Length[1..2000]`
`@chart` | `—` | `Left, data!: Dataset, caption!: String, type: line / bar / scatter / area / step / lollipop / stacked = line, height: mm[25..250] = 52mm, grid: Switch = on, legend: Switch = on`
`@chart.x` | `field!: DatasetColumn` | `scale: category / linear = category`
`@chart.reference` | `—` | `y!: Number, label!: String`
`@chart.series, @chart.line, @chart.bar, @chart.scatter, @chart.area, @chart.step, @chart.lollipop, @chart.stacked` | `field!: DatasetColumn` | `color: Color, style: StyleList`

## Network diagrams

Command or group | Positional fields | Named fields
--- | --- | ---
`Layout` | `—` | `layout: layered / layout-rs / tree / circular / grid / force / manual = layered, columns: Integer[1..128], spacing: Length[1..512] = 24pt`
`Edges` | `—` | `direction: down / right / up / left = down, routing: straight / curved / orthogonal = straight`
`@graph` | `—` | `Centre, Nodes, Layout, Edges, height: Length[1..2000], data: Dataset`
`@graph.group` | `label!: MathLabel` | `—`
`@graph.node` | `id!: Node` | `label: MathLabel, shape: rect / pill / circle / diamond / rounded / ellipse = rect, style: StyleList, color: Color, fill: Color, stroke: Stroke, x: Length[0..4096], y: Length[0..4096]`
`@graph.edge` | `—` | `from!: DatasetColumn, to!: DatasetColumn`

## Technical drawings

Command or group | Positional fields | Named fields
--- | --- | ---
`@draw` | `—` | `detail: normal / high, Centre, Paint, color: Ink, height: Length[1..2000], bleed: page / spread / left / right`
`Pen` | `—` | `style: StyleList, color: Ink, fill: Ink, stroke: Stroke, opacity: Opacity = 1, dash: solid / dashed / dotted = solid`
`Shape` | `—` | `Pen, arrows: none / start / end / both = none`
`Ends` | `start!: Point, second!: Point` | `—`
`@draw.canvas` | `—` | `width!: Coordinate, height!: Coordinate`
`@draw.point` | `name!: Identifier, x!: Coordinate, y!: Coordinate` | `—`
`@draw.label` | `start!: Point, text!: MathLabel` | `size: pt[6..64], color: Color, rotate: Number = 0, gap: Coordinate = 10, position: center / above / below / left / right = center`
`@draw.dimension` | `Ends` | `Pen, label: MathLabel, offset: Coordinate = 14, arrows: none / start / end / both = both`
`@draw.line` | `Ends` | `Shape`
`@draw.arrow` | `Ends` | `Pen, arrows: none / start / end / both = end`
`@draw.rect` | `Ends` | `radius: Coordinate = 0, Shape`
`@draw.dot` | `start!: Point` | `radius: Coordinate = 2, Shape`
`@draw.circle` | `start!: Point, radius!: Coordinate` | `Shape`
`@draw.ellipse` | `start!: Point, rx!: Coordinate, ry!: Coordinate` | `rotate: Number = 0, Shape`
`@draw.arc` | `start!: Point, radius!: Coordinate, from!: Number, to!: Number` | `Shape`

## Electrical diagrams

Command or group | Positional fields | Named fields
--- | --- | ---
`Circuit` | `—` | `style: StyleList, color: Color, stroke: Stroke, opacity: Opacity = 1`
`Placement` | `—` | `position: above / below / left / right, gap: Coordinate`
`Component` | `—` | `Circuit, Placement, label: MathLabel, mirror: Switch = off`
`Bipole` | `—` | `Component, name: Identifier`
`Device` | `name!: Identifier, center!: Point` | `—`
`@draw.wire` | `start!: Point, second...!: Point` | `Circuit`
`@draw.junction` | `start!: Point` | `Circuit`
`@draw.net` | `start!: Point, name!: Identifier` | `color: Color, Placement`
`@draw.ground` | `start!: Point` | `Circuit, rotate: Number = 0`
`@draw.resistor, @draw.capacitor, @draw.inductor, @draw.battery, @draw.voltage, @draw.current, @draw.diode, @draw.led` | `Ends` | `Bipole`
`@draw.switch` | `Ends` | `Bipole, state: open / closed = open`
`@draw.transistor` | `Device` | `Component, rotate: Number = 0, type: npn / pnp = npn`
`@draw.mosfet` | `Device` | `Component, rotate: Number = 0, type: nmos / pmos = nmos`
`@draw.opamp` | `Device` | `Component, rotate: Number = 0`
`@draw.gate` | `Device` | `Component, rotate: Number = 0, type: and / or / not / nand / nor / xor / xnor = and`

## Paths, paint and full-page art

Command or group | Positional fields | Named fields
--- | --- | ---
`@draw.path` | `segments!: String` | `Shape, name: Identifier`
`@draw.usepath` | `name!: Identifier` | `Shape, dx: Coordinate, dy: Coordinate`
`@draw.mesh` | `vertices!: String, colors!: String` | `stroke: Stroke, opacity: Opacity = 1`
`@draw.polyline` | `start!: Point, second...!: Point` | `Shape`
`@draw.polygon` | `Ends, third...!: Point` | `Shape`
`@draw.quadratic` | `Ends, third!: Point` | `Shape`
`@draw.bezier` | `Ends, third!: Point, end!: Point` | `Shape`
`@draw.grid` | `Ends` | `step: Coordinate = 10, Shape`

## Mathematical plots

Command or group | Positional fields | Named fields
--- | --- | ---
`Line` | `—` | `color: Color, thickness: Thickness, dash: solid / dashed = solid`
`Curve` | `—` | `Line, style: StyleList`
`@plot` | `—` | `Centre, Line, grid: Switch = on, domain: Interval = -10..=10, range: Interval = -2..=2, height: Length[60..900] = 50mm`
`@plot.area` | `y!: Expression` | `baseline: Expression = 0, domain: Interval, color: Color, style: StyleList`
`@plot.guide` | `—` | `x: Expression, y: Expression, Curve`
`@plot.function` | `y!: Expression` | `domain: Interval, Curve`
`@plot.polar` | `radius!: Expression` | `domain: Interval = 0..=2*pi, Curve`
`@plot.parametric` | `x!: Expression, y!: Expression` | `domain: Interval = 0..=2*pi, Curve`
`@plot.point` | `x!: Expression, y!: Expression` | `style: StyleList, color: Color`
`@plot.label` | `x!: Expression, y!: Expression, text!: MathLabel` | `—`

## Mathematical expressions

Command or group | Positional fields | Named fields
--- | --- | ---
`@equation` | `—` | `id: Label, span: column / all, tag: String, style: StyleList, size: pt[6..64], tag_size: pt[6..64], space_before: pt[0..144], space_after: pt[0..144]`

## Local mathematical notation

Command or group | Positional fields | Named fields
--- | --- | ---
`@math` | `—` | `shorthand: Switch`
`@math.define` | `name!: String` | `args: Integer[0..9] = 0`
`@math.use` | `library!: "probability" / "statistics" / "algebra" / "calculus" / "vectors" / "sets" / "optimization"` | `—`
