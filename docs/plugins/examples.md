# Bundled examples

Two plugins ship with Ferret, in the
[`plugins/`](https://github.com/jigonzalez930209/ferret/tree/main/plugins) folder of the
repository and of every package. Both need Python 3. Enable them in **Settings ›
Plugins**.

## word-count

An **action** for text files: right-click one or more files and choose **Count
words**. A notification shows the totals, and a window lists the lines, words and
characters of each file.

```toml
id = "word-count"
name = "Word count"
version = "0.1.0"
description = "Counts lines, words and characters of the selected text files."
api = 1
command = ["python3", "main.py"]

[[actions]]
id = "count"
title = "Count words"
when = "file"
```

## csv-preview

A **previewer** for `.csv` and `.tsv` files: it shows them as aligned columns in the
previewer panel.

```toml
id = "csv-preview"
name = "CSV table preview"
version = "0.1.0"
description = "Shows CSV and TSV files as aligned columns in the previewer."
api = 1
command = ["python3", "main.py"]

[[previewers]]
extensions = ["csv", "tsv"]
```

## Official catalog

Rendered Markdown, HTML, highlighted code, PDF, Office/OpenDocument and SVG come from
the official plugins in
[`ferret-official-plugin`](https://github.com/jigonzalez930209/ferret-official-plugin).
Install them from **Settings › Plugins › Marketplace**. Without those plugins Ferret
shows the plain source of text formats.

## From the command line

The `plugins` example runs every bundled plugin against a file, without the window:

```bash
cargo run -p ferret-examples --example plugins -- README.md
```
