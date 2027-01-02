# Translating Ferret

The interface is written in English in the code and translated with
[Fluent](https://projectfluent.org) files in `crates/ferret-core/i18n`.

| File | What it is |
|---|---|
| `en.ftl` | Every text, generated from the code. Do not edit it |
| `es.ftl` | Spanish |
| `pt.ftl` | Portuguese (Brazil), draft |
| `fr.ftl` | French, draft |
| `de.ftl` | German, draft |
| `it.ftl` | Italian, draft |
| `zh.ftl` | Chinese (simplified), draft |

A **draft** was written by a machine and nobody who speaks the language has read it.

## Correcting a text

Nothing to install: if you speak one of these languages and a text is wrong or sounds
odd, [open an issue](https://github.com/jigonzalez930209/ferret/issues/new) with what
Ferret says and what it should say. To change it yourself, open its file in
[`crates/ferret-core/i18n`](https://github.com/jigonzalez930209/ferret/tree/main/crates/ferret-core/i18n),
search for the text, press the pencil and send the change. Change only what is to the
right of `=`, and leave each `{ $part }` as it is.

## In the code

```rust
ui.label(tr("Nothing found"));
ui.label(trf!("{n} items", n = count));
const TITLE: &str = later("First steps"); // shown with tr(TITLE)
```

After adding or changing a text, write `en.ftl` again and translate what is new:

```bash
UPDATE_TEXTS=1 cargo test -p ferret-app --test translations
```

The same test fails if a language lacks a text or one of its `{ $parts }`. Never compare
a translated text to decide something: compare what it stands for.

## Plurals

A message can choose its words by a number:

```ftl
n-items-a7ac0303 = { $n ->
        [one] { $n } elemento
       *[other] { $n } elementos
    }
```

## A new language

Copy `en.ftl` to its code (`ja.ftl`), translate the right side of each line, and add the
language to `Language` in `crates/ferret-core/src/i18n.rs`.

Languages written from right to left are not offered yet: the toolkit Ferret draws with
does not lay out the window in that direction.

## The guide

The pages that the app shows are in `docs`, and their translations at the same path in
`docs/es`. A test compares their sections and tables.

## What stays in English

The changelog, the pages of the documentation that are not in the guide of the app, the names and descriptions that plugins give, and
the messages that come from the system.
