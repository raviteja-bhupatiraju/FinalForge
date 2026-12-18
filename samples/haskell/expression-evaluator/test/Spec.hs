module Main (main) where

import Control.Monad (unless)
import Expr
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Expressions"
  results <-
    sequence
      [ check "precedence" (calculate "1 + 2 * 3" == Right 7)
      , check "parentheses" (calculate "(1 + 2) * 3" == Right 9)
      , check "left associative" (calculate "10 - 4 - 3" == Right 3)
      , check "unary minus" (calculate "-(2 + 3)" == Right (-5))
      , check "division by zero" (calculate "1 / 0" == Left "division by zero")
      , check "garbage" (either (const True) (const False) (calculate "2 +"))
      , check "the tree" (parseExpr "1+2" == Right (Add (Num 1) (Num 2)))
      ]
  unless (and results) exitFailure
