# Syntax and grammar reference

Start with `document` under Document structure. Quoted tokens match literally.
Read *descriptions* in productions as lexical conditions. Names are case sensitive.
Use [schema.md](schema.md) to expand argument lists and [syntax.md](syntax.md) for examples.
The final sections cover math names, libraries, operators and file limits.

## Source and notation

Grammar notation | How to read it
--- | ---
`a b` | `Match a followed by b. Sequence binds more tightly than choice.`
`a or b` | `Choose one alternative.`
`( a b )` | `Treat the sequence as a group.`
`[ a ]` | `Match a once or omit it.`
`{ a }` | `Repeat a zero or more times.`

Token | Rule | Example
--- | --- | ---
`newline` | `LF or CRLF` | `Line break`
`space` | `One or more spaces or horizontal tabs` | `Tab`
`letter` | `ASCII A to Z or a to z` | `K`
`digit` | `ASCII 0 to 9` | `7`
`digits` | `digit { digit }` | `2048`
`name` | `( letter or "_" ) { letter or digit or "_" }` | `batch_2`
`key` | `keyChar { keyChar }` | `sec:tea`
`keyChar` | `letter or digit or "_" or "-" or "." or ":"` | `:`
`number` | `( digits [ "." [ digits ] ] or "." digits ) [ exponent ]` | `2.75e-3`
`exponent` | `( "e" or "E" ) [ "+" or "-" ] digits` | `e-3`
`signed` | `[ "+" or "-" ] number` | `-2.75`
`quote` | `Double quote, U+0022` | `"`
`string` | `Nonempty text between double quotes, with no inner quotes` | `"Green tea"`
`comment` | `"//" *rest of the line*` | `// check cost`
`bar` | `Vertical bar, U+007C` | `Cell break`

## Arguments and values

Rule | Production
--- | ---
`args` | `"(" argument { "," argument } ")"`
`argument` | `[ name ":" ] value`
`value` | `expr or signed "fr" or key or interpolation or "[" value { "," value } "]" or "{" field { "," field } "}" or inlineMath or pair or interval or plotExpr`
`field` | `name ":" value`

## Document structure

Rule | Production
--- | ---
`document` | `{ opening or flow } [ bibliography ]`
`opening` | `"@theme" args [ themeBody ] or "@page" [ args ] or "@sources" ( args or bibtex ) or ( "@title" or "@author" or "@abstract" ) [ args ] prose`
`flow` | `comment or declaration or invocation or shortcut or basic or heading or columns or row or panel or grid or "@with" args "{" { flow } "}" or "@outline" args or "@content" or "@columnbreak" or "@pagebreak" [ args ] or ( "@footnote" or "@margin" ) prose or "@entry" args or "@index"`
`basic` | `paragraph or "@paragraph" [ args ] prose or list or code or table or graphic or "@equation" [ args ] formula`
`declaration` | `program or "@include" args or notation or dataset`
`heading` | `( "@chapter" or "@appendix" or "@section" or "@subsection" or "@subsubsection" or "@theorem" or "@proof" ) [ args ] prose`
`bibliography` | `"@bibliography" [ args ]`
`bibtex` | `"{" *balanced BibTeX entries* "}"`

## Prose and literal text

Rule | Production
--- | ---
`paragraph` | `inline { newline inline }`
`prose` | `"{" inline "}"`
`inline` | `run { run }`
`run` | `plain or escape or emphasis or literal or inlineMath or interpolation or citation or reference or link or "@footnote" prose`
`plain` | `*text up to the next active inline marker or block boundary*`
`backslash` | `*Reverse solidus, U+005C*`
`escape` | `backslash ( "@" or "~" or "{" or "}" or "*" or "$" or "[" or "]" or backslash or "/" )`
`emphasis` | `"*" inline "*" or "**" inline "**"`
`literal` | ``"`" *nonempty text without a backtick or line break* "`" or "@literal" "{" *nonempty single line with balanced braces* "}"``
`inlineMath` | `"$" mathBody "$"`

Meaning | Source
--- | ---
`Two prices` | `$5 to $10`
`Inline formula` | `$2x + 1$`
`Grouped base` | `${x}_{i}$`
`Substitution` | `${count} people`

## Headings, lists and code

Rule | Production
--- | ---
`shortcut` | `( "#" or "##" or "###" ) space inline [ space "{#" key "}" ] or markedLine { newline ( markedLine or continuation ) } or pipeTable or fence`
`markedLine` | `[ space ] ( "-" or "+" or "*" or digits "." ) space inline`
`continuation` | `*non-block prose indented beyond the current marker*`
`list` | `"@list" [ args ] "{" item { newline item } "}"`
`item` | `[ space ] [ comment or inline ]`
`code` | `"@code" [ args ] ( "{" *literal text with balanced braces* "}" or newline *fence without a hint* )`
`fence` | `*line of at least three backticks or tildes, optional hint, literal lines and closing line*`

## Links and citations

Rule | Production
--- | ---
`reference` | `"@ref" args or "[#" key "]" or "[" linkText "](#" key ")"`
`link` | `"@link" args "{" linkText "}" or "[" linkText "](" url ")"`
`linkText` | `*plain nonempty label on one line*`
`url` | `*absolute HTTPS address as specified below*`
`citation` | `"[@" key ( { ";" "@" key } or "," "p." digits ) "]"`

Source | Destination
--- | ---
`[#results]` | `The numbered object with the label results.`
`[data](#results)` | `The same object, with data as the link text.`
`[@results]` | `The bibliography entry with the key results.`
`[@results, p. 12]` | `Page 12 of that entry.`

## Pages and paragraphs

Rule | Production
--- | ---
`columns` | `"@columns" args "{" { flow } [ bibliography ] "}"`

Content | Sheet and margins
--- | ---
`Opening notes` | `A4 portrait with 20 mm margins.`
`First wide table` | `A4 landscape with 10 mm margins.`
`Second wide table` | `The plain break keeps A4 landscape and the 10 mm margins.`
`Closing notes` | `The final break restores portrait and 20 mm margins explicitly.`

## Paper sizes and orientation

Number | A | B | C | JIS-B
--- | --- | --- | --- | ---
`0` | `841 × 1189` | `1000 × 1414` | `917 × 1297` | `1030 × 1456`
`1` | `594 × 841` | `707 × 1000` | `648 × 917` | `728 × 1030`
`2` | `420 × 594` | `500 × 707` | `458 × 648` | `515 × 728`
`3` | `297 × 420` | `353 × 500` | `324 × 458` | `364 × 515`
`4` | `210 × 297` | `250 × 353` | `229 × 324` | `257 × 364`
`5` | `148 × 210` | `176 × 250` | `162 × 229` | `182 × 257`
`6` | `105 × 148` | `125 × 176` | `114 × 162` | `128 × 182`
`7` | `74 × 105` | `88 × 125` | `81 × 114` | `91 × 128`
`8` | `52 × 74` | `62 × 88` | `57 × 81` | `64 × 91`
`9` | `37 × 52` | `44 × 62` | `40 × 57` | `45 × 64`
`10` | `26 × 37` | `31 × 44` | `28 × 40` | `32 × 45`

Name | Millimetres | Inches or use
--- | --- | ---
`Letter` | `215.9 × 279.4` | `8.5 × 11`
`Legal` | `215.9 × 355.6` | `8.5 × 14`
`Tabloid` | `279.4 × 431.8` | `11 × 17`
`Ledger` | `431.8 × 279.4` | `17 × 11`
`Executive` | `184.15 × 266.7` | `7.25 × 10.5`
`Statement` | `139.7 × 215.9` | `5.5 × 8.5`
`DL` | `110 × 220` | `Envelope for A4 folded in thirds`

## Rows, panels and grids

Rule | Production
--- | ---
`row` | `"@row" [ args ] "{" box { box } "}"`
`box` | `"@box" [ args ] boxed`
`boxed` | `"{" { basic or notation or program or invocation or comment or "@with" args boxed } "}"`
`panel` | `"@panel" args "{" part { part } "}"`
`part` | `graphic or box or "@subfigure" [ args ] boxed`
`grid` | `"@grid" args "{" { gridCell or program or comment } "}"`
`gridCell` | `( "@cell" [ args ] or "@region" args ) boxed`

## Programs and components

Rule | Production
--- | ---
`program` | `binding or function or component or loop or conditional or style or template`
`binding` | `"@let" name [ ":" type ] "=" expr endLine`
`function` | `"@fn" name parameters "=" expr endLine`
`endLine` | `newline or *end of input*`
`component` | `"@define" name parameters body`
`parameters` | `"(" [ parameter { "," parameter } ] ")"`
`parameter` | `name [ ":" type ]`
`type` | `"number" or "int" or "length" or "percent" or "bool" or "string" or "list" or "record" or "any"`
`body` | `"{" { flow } "}"`
`invocation` | `"@" name "(" [ argumentExpr { "," argumentExpr } ] ")" [ body ]`
`argumentExpr` | `[ name ":" ] expr`
`loop` | `"@for" name "in" expr body`
`conditional` | `"@if" expr body [ "@else" body ]`
`interpolation` | `"$" "{" expr "}"`

## Expressions

Rule | Production
--- | ---
`expr` | `conjunction { bar bar conjunction }`
`conjunction` | `equality { "&&" equality }`
`equality` | `comparison { ( "==" or "!=" ) comparison }`
`comparison` | `range { ( "<" or "<=" or ">" or ">=" ) range }`
`range` | `sum { ( ".." or "..=" ) sum }`
`sum` | `product { ( "+" or "-" ) product }`
`product` | `unary { ( "*" or "/" or "%" ) unary }`
`unary` | `( "+" or "-" or "!" ) unary or power`
`power` | `access [ "^" unary ]`
`access` | `atom { "." name or "[" expr "]" }`
`atom` | `number [ "pt" or "mm" or "cm" or "in" or "px" or "em" or "%" ] or "true" or "false" or exprString or name [ "(" [ sequence ] ")" ] or "(" expr ")" or "[" [ sequence ] "]" or "{" [ member { "," member } [ "," ] ] "}"`
`sequence` | `expr { "," expr } [ "," ]`
`member` | `( name or exprString ) ":" expr`
`exprString` | `quote *zero or more ordinary characters or string escapes* quote`

## Themes and styles

Rule | Production
--- | ---
`style` | `"@style" args properties`
`template` | `( "@template" or "@master" ) args properties`
`themeBody` | `"{" { comment or name "{" { comment or property or name properties } "}" } "}"`
`properties` | `"{" { comment or property } "}"`
`property` | `name ":" value ( "," or ";" or newline or *immediately before closing brace* )`

## Tables and datasets

Rule | Production
--- | ---
`dataset` | `"@data" args [ rows ]`
`table` | `"@table" [ args ] [ rows or "{" pipeTable "}" ]`
`rows` | `"{" record newline record { newline record } "}"`
`pipeTable` | `pipeRow newline [ alignment newline ] pipeRow { newline pipeRow }`
`pipeRow` | `bar record bar`
`alignment` | `bar rule { bar rule } bar`
`rule` | `[ ":" ] "-" { "-" } [ ":" ]`
`record` | `cell { bar cell }`
`cell` | `cellText or ( "@span" or "@rows" ) args "{" cellText "}"`
`cellText` | `*cell text within one physical row, including any allowed formatting*`

## Images and charts

Rule | Production
--- | ---
`graphic` | `"@figure" args [ prose ] or chart or graph or drawing or plot`
`chart` | `"@chart" args [ "{" mark { mark } "}" ]`
`mark` | `( "@x" or "@reference" or "@series" or "@line" or "@bar" or "@scatter" or "@area" or "@step" or "@lollipop" or "@stacked" ) args or "@with" args "{" mark { mark } "}"`

## Network diagrams

Rule | Production
--- | ---
`graph` | `"@graph" [ args ] "{" ( "@edge" args or network ) "}"`
`network` | `statement { statement }`
`statement` | `comment or chain or "@group" args "{" network "}" or "@with" args "{" network "}" or "@node" args [ "{" *plain text or a complete inline formula* "}" ]`
`chain` | `nodeName { ( "->" or "--" ) nodeName [ "[" "label" ":" mathLabel "]" ] }`
`nodeName` | `*key ending before the next edge marker or statement boundary*`
`mathLabel` | `string or inlineMath`

## Technical drawings

Rule | Production
--- | ---
`drawing` | `"@draw" [ args ] "{" instructions "}"`
`instructions` | `instruction { newline instruction }`
`instruction` | `comment or "@with" args "{" instructions "}" or ( "@canvas" or "@point" or "@label" or "@dimension" or "@line" or "@path" or "@usepath" or "@mesh" or "@arrow" or "@polyline" or "@polygon" or "@rect" or "@dot" or "@circle" or "@ellipse" or "@arc" or "@quadratic" or "@bezier" or "@grid" or electrical ) args`
`pair` | `"(" coordinate "," coordinate ")"`
`coordinate` | `expr`

## Electrical diagrams

Rule | Production
--- | ---
`electrical` | `"@wire" or "@junction" or "@net" or "@ground" or bipole or device`
`bipole` | `"@resistor" or "@capacitor" or "@inductor" or "@battery" or "@voltage" or "@current" or "@switch" or "@diode" or "@led"`
`device` | `"@transistor" or "@mosfet" or "@opamp" or "@gate"`

Component | Terminals before rotation or reflection
--- | ---
`Two-terminal part` | `a then b. The positive end of a battery or voltage source and the anode of a diode or LED are at a. Current points towards b.`
`Transistor` | `base on the left, collector above and emitter below`
`MOSFET` | `gate on the left, drain above and source below`
`Op-amp` | `plus above minus on the left, out on the right`
`Logic gate` | `a above b on the left, out on the right. NOT has only a and out.`

## Paths, paint and full-page art

Rule | Production
--- | ---
`pathData` | `subpath { space subpath }`
`subpath` | `"M" space xy { space segment } [ space "Z" ]`
`segment` | `"L" space xy or "Q" space xy space xy or "C" space xy space xy space xy`
`xy` | `signed space signed`
`vertices` | `meshRow ";" meshRow { ";" meshRow }`
`meshRow` | `vertex space vertex { space vertex }`
`vertex` | `signed "," signed`

## Mathematical plots

Rule | Production
--- | ---
`plot` | `"@plot" [ args ] "{" trace { newline trace } "}"`
`trace` | `( "@area" or "@guide" or "@function" or "@parametric" or "@polar" or "@point" or "@label" ) args or "@with" args "{" trace { newline trace } "}"`
`interval` | `plotExpr "..=" plotExpr`
`plotExpr` | `factor { ( "+" or "-" ) factor }`
`factor` | `operand { ( "*" or "/" ) operand }`
`operand` | `( "+" or "-" ) operand or primary [ "^" operand ]`
`primary` | `number or name or "(" plotExpr ")" or plotFn "(" plotExpr ")"`
`plotFn` | `"sin" or "cos" or "tan" or "asin" or "acos" or "atan" or "sinh" or "cosh" or "tanh" or "exp" or "ln" or "log10" or "sqrt" or "abs" or "floor" or "ceil" or "round" or "sign"`

## Mathematical expressions

Rule | Production
--- | ---
`formula` | `"{" mathBody "}"`
`mathBody` | `mathAtom { mathAtom }`
`mathAtom` | `nucleus { ( "_" or "^" ) script or "'" or *Unicode subscript digits* }`
`nucleus` | `mathGroup or control or environment or *a mathematical character or number*`
`mathGroup` | `"{" [ mathBody ] "}"`
`script` | `mathGroup or *a single mathematical token with its operands*`
`control` | `backslash ( letters or *one supported punctuation or spacing character* ) *operands determined by the control word*`
`letters` | `letter { letter }`
`environment` | `"\begin{" env "}" *environment-specific contents* "\end{" env "}"`
`env` | `"matrix" or "pmatrix" or "bmatrix" or "Bmatrix" or "vmatrix" or "Vmatrix" or "smallmatrix" or "aligned" or "alignedat" or "align" or "align*" or "alignat" or "alignat*" or "split" or "array" or "cases" or "dcases" or "gather" or "gather*" or "gathered" or "multline" or "multline*" or "multlined" or "eqnarray" or "eqnarray*" or "scriptsize" or "tikzcd" or "diagram"`

## Reserved mathematical names

Initial | Reserved control words
--- | ---
`A` | `acute, aleph, Alpha, alpha, amalg, angle, approx, arccos, arcsin, arctan, arg, arraycolsep, ast, asymp, atop`
`B` | `backsimeq, backslash, bar, because, begin, Beta, beta, beth, bf, Big, big, bigcap, bigcirc, bigcup, Bigg, bigg, Biggl, biggl, Biggr, biggr, Bigl, bigl, bigodot, bigoplus, bigotimes, Bigr, bigr, bigsqcup, bigtriangledown, bigtriangleup, biguplus, bigvee, bigwedge, binom, bm, bmod, boldsymbol, bot, bowtie, Box, boxed, boxminus, boxplus, boxtimes, bra, braket, breve, bullet`
`C` | `cal, cap, cdot, cdotp, cdots, cfrac, check, checkmark, Chi, chi, choose, circ, colon, coloneq, coloneqq, color, cong, coprod, cos, cosh, cot, coth, cr, csc, cup, curvearrowleft, curvearrowright`
`D` | `dag, dagger, daleth, dashv, dbinom, ddag, ddagger, dddot, ddot, ddots, deg, Delta, delta, det, dfrac, diamond, digamma, dim, displaylimits, displaystyle, div, dot, Doteq, doteq, doteqdot, dots, dotsb, dotsc, dotsm, dotso, downarrow`
`E–F` | `ell, emph, emptyset, end, enspace, ensuremath, Epsilon, epsilon, eqcolon, eqqcolon, equiv, Eta, eta, exists, exp, flat, forall, frac`
`G–K` | `Gamma, gamma, gcd, ge, geq, geqslant, gets, gg, gimel, grave, gtrsim, hat, hbar, hdots, hline, hom, hookleftarrow, hookrightarrow, hspace, IEEEnonumber, IEEEyesnumber, iff, iiiint, iiint, iint, Im, imath, impliedby, implies, in, inf, infty, int, Iota, iota, it, jmath, Kappa, kappa, ker, ket`
`L` | `Lambda, lambda, land, langle, lbrace, lbrack, lceil, ldotp, ldots, le, leadsto, left, Leftarrow, leftarrow, Leftrightarrow, leftrightarrow, leftrightharpoons, leq, leqslant, lesssim, lfloor, lg, lim, liminf, limits, limsup, ll, llangle, llbracket, ln, lnot, log, Longleftarrow, longleftarrow, Longleftrightarrow, longleftrightarrow, longmapsto, Longrightarrow, longrightarrow, lor, lVert, lvert`
`M` | `makebox, mapsto, mathbb, mathbbm, mathbf, mathbfcal, mathbfscr, mathbin, mathcal, mathds, mathfrak, mathit, mathop, mathord, mathrel, mathring, mathrm, mathscr, mathsf, mathtt, max, mbox, medspace, mid, middle, min, mod, models, mp, Mu, mu, multicolumn, multimap`
`N` | `nabla, natural, ncong, ne, nearrow, neg, negthinspace, neq, nequiv, nexists, ngeq, ngtr, ni, nLeftarrow, nleftarrow, nLeftrightarrow, nleftrightarrow, nleq, nless, nmid, nolimits, nonumber, normalfont, not, notag, notin, nparallel, nprec, nRightarrow, nrightarrow, nsim, nsimeq, nsubseteq, nsucc, nsupseteq, Nu, nu, nvdash, nwarrow`
`O–P` | `odot, oiiint, oint, Omega, omega, Omicron, omicron, ominus, ooint, operatorname, oplus, oslash, otimes, over, overbrace, overleftarrow, overleftrightarrow, overline, overrightarrow, overset, owns, P, parallel, parbox, partial, perp, Phi, phi, Pi, pi, pm, pmb, pmod, Pr, prec, preccurlyeq, preceq, prescript, prime, prod, propto, Psi, psi`
`Q–R` | `qquad, quad, raisemathbox, rangle, rbrace, rbrack, rceil, Re, rfloor, Rho, rho, right, Rightarrow, rightarrow, rightleftharpoons, rightsquigarrow, rm, rrangle, rrbracket, rule, rVert, rvert`
`S` | `S, scriptscriptstyle, scriptsize, scriptstyle, searrow, sec, setminus, sf, sharp, sideset, Sigma, sigma, sim, simeq, sin, sinh, slash, small, smallsetminus, sqcap, sqcup, sqrt, sqsubset, sqsubseteq, sqsupset, sqsupseteq, square, stackrel, star, subset, subseteq, subsetneq, substack, succ, succcurlyeq, succeq, sum, sup, supset, supseteq, supsetneq, surd, swarrow`
`T` | `tag, tan, tanh, Tau, tau, tbinom, text, textbf, textcolor, textit, textnormal, textrm, textsc, textsf, textstyle, texttt, textup, tfrac, therefore, Theta, theta, thickspace, thinspace, tilde, times, tiny, to, top, triangle, triangleleft, triangleq, triangleright, tt`
`U` | `underbrace, underline, underset, upAlpha, upalpha, uparrow, upBeta, upbeta, upChi, upchi, upDelta, updelta, updownarrow, upEpsilon, upepsilon, upEta, upeta, upGamma, upgamma, upIota, upiota, upKappa, upkappa, upLambda, uplambda, uplus, upMu, upmu, upNu, upnu, upOmega, upomega, upOmicron, upomicron, upPhi, upphi, upPi, uppi, upPsi, uppsi, upRho, uprho, upSigma, upsigma, Upsilon, upsilon, upTau, uptau, upTheta, uptheta, upUpsilon, upupsilon, upvarepsilon, upvarkappa, upvarphi, upvarpi, upvarrho, upvarsigma, upvartheta, upXi, upxi, upZeta, upzeta`
`V–Z` | `varepsilon, varkappa, varnothing, varphi, varpi, varrho, varsigma, vartheta, vdash, vdots, vec, vee, Vert, vert, vline, wedge, widehat, widetilde, wp, wr, Xi, xi, xleftarrow, xrightarrow, Zeta, zeta`

## Local mathematical notation

Rule | Production
--- | ---
`notation` | `"@math" ( args or "{" definition { definition } "}" )`
`definition` | `"@use" args or "@define" letters "(" [ name { "," name } ] ")" replacement or "@define" args replacement or "\newcommand" "{" backslash letters "}" [ "[" digit "]" [ "[" *literal default* "]" ] ] replacement`
`replacement` | `"{" *balanced maths, empty only for a command with no arguments* "}"`

Library | Control words
--- | ---
`probability` | `E, Prob, given`
`statistics` | `Var, Cov, Corr, mean/1`
`algebra` | `R, C, N, Z, Q, norm/1, abs/1, Tr, inner/2`
`calculus` | `dd, deriv/2, pderiv/2`
`vectors` | `bu, bv, bw, bx, by, bz, vect/1, matr/1, transpose/1`
`sets` | `powerset/1, card/1, setof/2`
`optimization` | `prox, dom, epi, conv, aff`

## Mathematical shorthand and operators

Pattern | Meaning
--- | ---
`C, E, N, P, Q, R, Z` | `Corresponding blackboard capital`
`c or cal + capital` | `Calligraphic capital`
`bb or mb + capital` | `Blackboard capital`
`b + capital` | `Bold upright capital`
`bf + letter` | `Bold upright letter`
`bu, bv, bw, bx, by, bz` | `Bold italic coordinate`
`frak + capital` | `Fraktur capital`

Group | Operator names
--- | ---
`Extrema` | `argmin, argmax`
`Linear algebra` | `diag, rank, rk, Tr, tr, trace, span, nullity`
`Geometry and analysis` | `sgn, sign, dist, diam, supp, codim, grad, curl, divergence`
`Algebra` | `id, Id, Ker, Hom, Aut, End, Ext, Tor, Pic, Spec, Gal, Der, lcm`
`Groups` | `GL, SL, SO, SU, PGL`
`Statistics` | `Var, Cov, Corr, KL`
`Functions` | `sech, csch, arccot, arcsec, arccsc`

## Files, bounds and rejection

Resource | Maximum
--- | ---
`Source and includes` | `16 MiB source, 128 includes, depth 16, 256 MiB cumulative input`
`Structure` | `32768 blocks, 262144 nodes, 256 nested braces`
`Ordinary command` | `32 named fields, 64 bytes per name, 16 KiB per value`
`Code block` | `256 KiB after decoding`
`Expansion` | `262144 source pieces, 16 MiB output`
`Program` | `65536 steps, 48 levels, 128 MiB work, 16 active component calls`
`Declarations` | `256 visible components, 256 styles or templates or masters combined`
`Expression` | `64 KiB, 1024 nodes, depth 32, 32768 steps, 32 call arguments`
`Value` | `4096 entries per collection, 64 KiB per string`
`Styles` | `16 KiB per rule, 64 KiB per theme or combined style list`
`Tables and citations` | `256 columns per table, 65536 logical slots, 65536 citation keys`
`Bibliography and data` | `4 MiB per bibliography file, 1 MiB per dataset`
`Chart data` | `4096 records, 64 unique headers, 128 bytes per nonempty cell`
`Images` | `12 MiB and 16777216 pixels per PNG, 1 MiB per SVG`
`Graphics` | `64 graphs, 64 chart series, 64 drawings and plots together`
`Graph` | `128 nodes, 256 edges, 16 groups`
`Drawing or plot` | `64 KiB per body, 256 KiB for high detail drawings`
`Drawing` | `1024 commands, 256 labels of 512 bytes, 32768 path elements, 1 MiB output`
`High detail` | `4096 commands, 65536 path elements, same label and vector limits`
`Plot` | `64 commands, 65536 samples and path segments`
`Plot expression` | `1024 bytes, 128 operations, depth 32`
`Formula` | `64 KiB, depth 64, 32 expansion levels, 4096 substitutions`
`Notation` | `512 active definitions, 4096 bytes per replacement, 1 MiB of maths`
`Notation expansion` | `1 MiB work per formula, 16 MiB across the manuscript`
