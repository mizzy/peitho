---
layouts: layout.html
css: mixed.css
page_numbers: current
---
<!-- {"key":"mixed"} -->
# Mixed slot

::: {slot=body}

Editable **highlight**, *underline*, and ~~strike~~.

| Matrix heading | Matrix detail |
| :------------- | :------------ |
| Matrix cell | Native table |

```math
x^2 + y^2 = z^2
```

- Matrix outer list
  - Matrix nested list

[Matrix external](https://example.com/matrix) [Matrix relative](../matrix) [Matrix fragment](#matrix) [Matrix unsupported](custom:matrix)

:::

![Matrix native image](native.png)

```rust
let matrix_code = 42;
```

---
<!-- {"key":"conversions"} -->
# PNG conversions

::: {slot=image}

![Matrix SVG](converted.svg)

![Matrix WebP](converted.webp)

:::

---
<!-- {"key":"variant"} -->
# Modal override

Same layout, a different title position, size, colour, and background.
