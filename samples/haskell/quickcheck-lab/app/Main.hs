module Main (main) where

import Props
import Test.QuickCheck
import Test.QuickCheck.Random (mkQCGen)

main :: IO ()
main = do
  -- Fixed seeds make every run print the same thing; remove "replay" to get fresh random tests.
  let args = stdArgs {replay = Just (mkQCGen 2024, 0), chatty = False, maxSuccess = 200}

  putStrLn "Properties that hold:"
  mapM_
    ( \(name, prop) -> do
        r <- quickCheckWithResult args prop
        putStrLn ("  " ++ name ++ ": " ++ (if isSuccess r then "passed " ++ show (numTests r) ++ " tests" else "FAILED"))
    )
    propertyList

  putStrLn "\nThe model test on the queue with a planted bug:"
  r <- quickCheckWithResult args (property (prop_model badQueue))
  putStr (indent (output r))
  putStrLn "\nRead it: QuickCheck found a failing sequence of operations, then SHRANK it, dropping"
  putStrLn "operations and making numbers smaller, until nothing smaller still failed."
  where
    indent = unlines . map ("  " ++) . lines
