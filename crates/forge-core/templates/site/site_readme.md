# $NAME

A static site generator: every Markdown page in `content/` becomes an
HTML page in `site/` (pulldown-cmark), with an index of them all.

    cargo run
    cargo test

Then open `site/index.html`.  The pages are `templates/page.html` with
`{{title}}` and `{{body}}` filled in; `templates/style.css` styles them.
