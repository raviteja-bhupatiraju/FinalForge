Hand-written guidance per component (read by docs/gen; one section per class).

  [Button]
  use = "When to use it: 2-4 sentences, accurate to the code."
  avoid = "When NOT to use it, and the alternative (name classes in backticks: they become links)."
  start = "Caption, Default, OnClick"
  events = "OnClick"
  usage = "A short typical-usage note (1-3 sentences, inline code allowed, no code fences)."

Values are quoted strings and may continue over several lines (the closing quote ends them).
`start` and `events` are comma-separated member names that the class really has (own or
inherited): the generator checks them against docs/out/members.txt and warns about the rest.
Their one-line descriptions are taken from the class's own data. Classes without a `use`
are listed in docs/out/coverage.txt.
