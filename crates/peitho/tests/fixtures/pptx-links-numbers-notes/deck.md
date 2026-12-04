---
layouts: ./layout.html
css: ./theme.css
page_numbers: current
public_reveal: steps
---
# Links

[External](https://example.com/body) [Mail](mailto:speaker@example.com) [Relative](../deck) [Fragment](#local) [Unsupported](custom:target)

[Brackets](<https://example.com/a[1]?q=[x]>) [Percent](https://example.com/%zz) [Hashes](https://example.com/#a#b)

| External | Mail | Relative | Fragment |
| -------- | ---- | -------- | -------- |
| [Cell](https://example.com/cell) | [Mail](mailto:cell@example.com) | [Relative](../table) | [Fragment](#table) |

- [Telephone](tel:+1234), [relative](../list) and [fragment](#list).

::: {reveal}

[Later](https://example.com/later).

:::

<!-- Speaker line one.

Speaker line three. -->

---

<!-- {"page_number":false} -->
# Hidden

This slide has no page number.

<!-- Hidden notes. -->

---

# Closing

This logical slide is always numbered 3.
