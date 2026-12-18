# Records and JSON (aeson)

Real programs spend a lot of their time turning JSON into typed data and back. In Haskell the
type *is* the schema: if decoding succeeds, you hold a value of the record type, and nothing can be
missing.  This sample reads Harbor Foods inventory documents with `aeson` (cabal downloads it
the first time; hspec for tests).

* `src/Inventory.hs`: `Item` and `Category` with **hand-written** `FromJSON`/`ToJSON` (other key names,
  an optional field with a default, validation while reading, a friendly error), and `Inventory` with
  **derived** instances (`genericParseJSON` with options).  `decodeInventory` returns `Either String`.
* `src/Report.hs`: a report record (value by category, low-stock items) that is also encodable.
* `src/SampleData.hs`: a good document and four broken ones.
* `app/Main.hs`: decodes each and prints the report or the exact place of the error (for example
  `Error in $.items[1].category: unknown category "dessert"...`).  Pass file names to read your own.
* `test/Spec.hs` (hspec): decoding, errors, round trip, report arithmetic.

## Run it

Press F9 to build and run: it decodes the bundled documents. Pass file names as arguments to read your own. Run the tests from the Test Explorer (or `cabal test`).

## How to read it

Read `Item`'s `FromJSON` instance as a recipe: `o .: "sku"` means "the field `sku`, as whatever type the
record needs here"; `.:?` means "maybe missing"; `.!=` supplies a default.  Applicative style (`<$>`,
`<*>`) builds the record.  Compare it with the derived instance for `Inventory`, which needs only
the options.

## Try this

1. Add a field `supplier :: Maybe String` to `Item`: optional in the file, `null` in the output.
2. Add a `Category` called `Drinks` and see which functions the compiler flags (`[minBound .. maxBound]`
   picks the new one up automatically in the parser).
3. Add a `--csv` output: write `reportToCsv :: Report -> String`.
4. Make decoding collect *all* problems instead of the first: use `Validation` from the "Order Validation"
   sample over a list of raw `Value`s.
