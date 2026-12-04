---
layouts: ./layout.html
css: ./theme.css
---
# Mixed content

::: {slot=body}

Before the table.

| Heading | Detail |
| :------ | -----: |
| Middle | A taller cell with enough words to wrap onto several measured lines. |
| Last | |

After the table.

```math
\left(\frac{x}{y}\right)^2
```

After the raster.

:::

::: {slot=code}

```rust
let first = 1;
```

```rust
let second = 2;
```

:::

::: {slot=png}

![Native PNG](native.png)

:::

::: {slot=svg}

![Converted SVG](converted.svg)

:::

::: {slot=columns}

Left column.

Right column.

:::

::: {slot=geometry}

![Cover crop](wide.png)

![Rounded clip](wide.png)

![Fractional rounded contain](contain.png)

:::


::: {slot=spaced}

| Spaced | Cells |
| ------ | ----- |
| Raster | Table |

:::

::: {slot=clipped}

![Ancestor rounded clip](native.png)

:::

::: {slot=circle}

![Small circle](native.png)

:::

::: {slot=rounded}

| Rounded | Table |
| ------- | ----- |
| Raster | Clip |

:::

::: {slot=conflicting}

| Border | Conflict |
| ------ | -------- |
| Raster | Table |

:::

::: {slot=dashed}

| Dashed | Cells |
| ------ | ----- |
| Raster | Table |

:::

::: {slot=row-border}

| Row | Border |
| --- | ------ |
| Raster | Table |

:::
