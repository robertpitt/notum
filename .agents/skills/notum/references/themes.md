# Built-in themes and starter documents

Sizes are in points, shown as type size / baseline spacing. Use one theme per manuscript.

Setting | Article | Report | Book | Letter | Slides
--- | --- | --- | --- | --- | ---
`Sheet` | `A4` | `A4` | `A5` | `A4` | `16:9`
`Width × height (mm)` | `210 × 297` | `210 × 297` | `148 × 210` | `210 × 297` | `224 × 126`
`Margin` | `20 mm` | `25 mm` | `19 mm` | `25 mm` | `11 mm`
`Text and maths` | `Latin Modern` | `Pagella` | `Pagella` | `Pagella` | `Pagella`
`Page number` | `Centre, 8 pt` | `Centre, 8 pt` | `Centre, 10 pt` | `Off` | `Off`
`Body alignment` | `Justified` | `Justified` | `Justified` | `Left` | `Left`
`First-line indent` | `None` | `None` | `15 pt` | `None` | `None`
`Paragraph gap` | `5 pt` | `8 pt` | `0 pt` | `10 pt` | `10 pt`

Role | Article | Report | Book | Letter | Slides
--- | --- | --- | --- | --- | ---
`Title` | `22 / 30` | `30 / 36` | `24 / 31` | `18 / 24` | `32 / 39`
`Author` | `11 / 20` | `11 / 16` | `11 / 15` | `11 / 16` | `16 / 21`
`Abstract` | `10 / 13` | `13 / 19` | `10 / 14` | `10 / 13` | `19 / 26`
`Chapter, appendix` | `17 / 26` | `24 / 30` | `22 / 29` | `17 / 26` | `29 / 36`
`Section` | `12 / 21` | `18 / 23` | `15 / 20` | `13 / 18` | `25 / 31`
`Subsection` | `11 / 18` | `13 / 18` | `12 / 16` | `11 / 18` | `21 / 26`
`Subsubsection` | `10 / 17` | `11 / 15` | `10.5 / 14` | `10 / 17` | `18 / 23`
`Paragraph` | `10 / 12.6` | `11 / 16` | `10.5 / 14` | `11 / 16` | `18 / 25`
`List item` | `10 / 12.6` | `10 / 12.6` | `10 / 12` | `10 / 12.6` | `18 / 25`
`Caption` | `9 / 11` | `9 / 11` | `9 / 11` | `9 / 11` | `14 / 18`
`Code` | `9 / 12` | `10 / 14` | `9 / 11` | `9 / 12` | `15 / 20`

Setting | Article | Report | Book | Letter | Slides
--- | --- | --- | --- | --- | ---
`Body ink` | `#162936` | `#17293E` | `#000000` | `#202B30` | `#162936`
`Section ink` | `#006964` | `#174AA1` | `#773A27` | `#214957` | `#006861`
`Link ink` | `#006964` | `#174AA1` | `#773A27` | `#214957` | `#114C9B`
`Table rules` | `Rows` | `None` | `Header` | `Header` | `Rows`
`Striped rows` | `Off` | `On` | `Off` | `Off` | `Off`
`Cell padding` | `Auto` | `6 pt` | `3 pt` | `4 pt` | `6 pt`
`Header fill` | `None` | `#193D6A` | `None` | `None` | `#102E4A`

## article

Start here for papers, notes and equations. Omitting the theme also selects article. [Copy the starter](../assets/article.notum).

```notum
@theme(article)
@title { Measuring a garden path }
@author { Rowan Lee }
@abstract { A right triangle gives the length of a proposed diagonal path. }

# Method {#method}

The two sides of the garden measure $3$ and $4$ metres. The diagonal has length $d$.

@equation { d^2 = 3^2 + 4^2 = 25 }

# Result

The [calculation](#method) gives a path length of **5 metres**.
```

## report

Use for findings and data. Change the dataset once, then update the summary, caption and alt text. [Copy the starter](../assets/report.notum).

```notum
@theme(report)
@title { Weekend bicycle counts }

We counted **46 crossings** over two mornings. Saturday accounted for 28.

# Crossings at the east gate

@data(id: crossings) {
    Day      | Bicycles
    Saturday | 28
    Sunday   | 18
}

@chart(data: crossings, height: 55mm,
       caption: "Morning crossings by day",
       alt: "Saturday had 28 crossings and Sunday had 18.") {
    @bar("Bicycles", color: "#174AA1")
}

@table(data: crossings, align: [left, right], caption: "East gate observations")

# Next count

Repeat the count next weekend at the same time.
```

## book

Use chapters for long-form prose. Leave blank lines between paragraphs to get the built-in indent. [Copy the starter](../assets/book.notum).

```notum
@theme(book)
@title { The last crossing }
@author { Jules Hart }

@chapter(id: landing) { The landing }

When the bell rang, Kit was still tying the boat to the landing. A strip of blue cloth fluttered from the rail.

She knew that cloth. It was the missing corner of her father's sail.

# A note in the seam

Inside the hem she found a folded map.
```

## letter

Use for correspondence. Put the date, greeting, body and signature in separate paragraphs. [Copy the starter](../assets/letter.notum).

```notum
@theme(letter)

14 March 2026

Dear Mira,

Thank you for lending us the harbour maps. We will return them on Friday morning in their original cases.

Would you like a copy of the exhibition catalogue?

Yours sincerely,

Eleanor Vale
```

## slides

Use one idea per sheet. Insert a page break between slides and check the rendered page count. [Copy the starter](../assets/slides.notum).

```notum
@theme(slides)
# A quieter reading room

**The question** is where to put four extra desks.

@pagebreak

# Try the east window

- Move four desks for one week.
- Count occupied seats at noon.
- Ask readers about glare before deciding.
```
