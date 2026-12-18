-- | Inventory documents to play with: one good, and several broken in different ways.
module SampleData (goodInventory, badCategory, badPrice, negativeQuantity, notJson) where

goodInventory :: String
goodInventory =
  unlines
    [ "{"
    , "  \"depot\": \"Bayside\","
    , "  \"updated\": \"2026-10-27\","
    , "  \"items\": ["
    , "    {\"sku\": \"TR-01\", \"name\": \"Smoked trout\", \"category\": \"fish\", \"unit_price\": 18.5, \"quantity\": 40, \"tags\": [\"smoked\", \"local\"]},"
    , "    {\"sku\": \"SH-02\", \"name\": \"Shrimp, 1 kg\", \"category\": \"fish\", \"unit_price\": 24, \"quantity\": 6},"
    , "    {\"sku\": \"RY-01\", \"name\": \"Rye bread\", \"category\": \"bread\", \"unit_price\": 6.5, \"quantity\": 120, \"tags\": [\"fresh\"]},"
    , "    {\"sku\": \"CH-07\", \"name\": \"Chowder tub\", \"category\": \"soup\", \"unit_price\": 9, \"quantity\": 8},"
    , "    {\"sku\": \"SA-11\", \"name\": \"Sea salt\", \"category\": \"other\", \"unit_price\": 3.25, \"quantity\": 200}"
    , "  ]"
    , "}"
    ]

badCategory :: String
badCategory =
  unlines
    [ "{"
    , "  \"depot\": \"Northpier\","
    , "  \"updated\": \"2026-10-27\","
    , "  \"items\": ["
    , "    {\"sku\": \"TR-01\", \"name\": \"Smoked trout\", \"category\": \"fish\", \"unit_price\": 18.5, \"quantity\": 40},"
    , "    {\"sku\": \"XX-99\", \"name\": \"Mystery crate\", \"category\": \"dessert\", \"unit_price\": 5, \"quantity\": 3}"
    , "  ]"
    , "}"
    ]

badPrice :: String
badPrice =
  unlines
    [ "{\"depot\": \"Southquay\", \"updated\": \"2026-10-27\", \"items\": [{\"sku\": \"RY-01\", \"name\": \"Rye bread\", \"category\": \"bread\", \"unit_price\": \"cheap\", \"quantity\": 4}]}"
    ]

negativeQuantity :: String
negativeQuantity =
  unlines
    [ "{\"depot\": \"Eastdock\", \"updated\": \"2026-10-27\", \"items\": [{\"sku\": \"RY-01\", \"name\": \"Rye bread\", \"category\": \"bread\", \"unit_price\": 6, \"quantity\": -4}]}"
    ]

notJson :: String
notJson = "{\"depot\": \"Westpier\", "
