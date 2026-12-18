module Main (main) where

import Order

orders :: [(String, Raw)]
orders =
  [ ("A good order", Raw "Bayside Deli" "orders@bayside.example" [("TROUT", "3"), ("RYE", "10")])
  , ("One mistake", Raw "Pier 9 Cafe" "kitchen@pier9.example" [("TROUT", "two")])
  , ("Many mistakes", Raw "  " "nobody" [("CAVIAR", "1"), ("RYE", "0"), ("SHRIMP", "5")])
  , ("Nothing ordered", Raw "Dockside Grill" "buy@dockside.example" [])
  ]

main :: IO ()
main = do
  putStrLn "Looking things up (Maybe):"
  putStrLn ("  TROUT -> " ++ maybe "?" money (price "TROUT") ++ ", CAVIAR -> " ++ maybe "not sold" money (price "CAVIAR"))
  mapM_ run orders
  where
    run (title, raw) = do
      putStrLn ("\n" ++ title ++ ":")
      putStrLn ("  first error only: " ++ either id summary (validateFirst raw))
      case validateAll raw of
        Right o -> putStrLn ("  all errors:       " ++ summary o)
        Left errs -> do
          putStrLn "  all errors:"
          mapM_ (putStrLn . ("    - " ++)) errs
    summary o = customerName o ++ " owes " ++ money (total o)
