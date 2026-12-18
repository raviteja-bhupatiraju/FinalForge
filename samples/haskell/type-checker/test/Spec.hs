module Main (main) where

import Control.Monad (unless)
import Eval
import Infer
import Parser
import Syntax
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check label ok = do
  putStrLn ("  " ++ label ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

-- | The type of the source text as a string, or the error.
typeString :: String -> String
typeString src = case parseExpr src of
  Left e -> "syntax: " ++ e
  Right e -> either (("type: " ++) . showError) prettyType (typeOf e)

valueOf :: String -> String
valueOf src = either id (showValue . eval) (parseExpr src)

main :: IO ()
main = do
  putStrLn "Type checker"
  results <-
    sequence
      [ check "identity" (typeString "\\x -> x" == "a -> a")
      , check "const" (typeString "\\x y -> x" == "a -> b -> a")
      , check "twice" (typeString "\\f x -> f (f x)" == "(a -> a) -> a -> a")
      , check "composition" (typeString "\\f g x -> f (g x)" == "(a -> b) -> (c -> a) -> c -> b")
      , check "arithmetic" (typeString "\\x -> x + 1" == "Int -> Int")
      , check "comparison" (typeString "\\x -> x == 3" == "Int -> Bool")
      , check "application" (typeString "(\\x -> x + 1) 41" == "Int")
      , check "let-polymorphism: one name, two types" (typeString "let id = \\x -> x in if id true then id 1 else 2" == "Int")
      , check "lambda parameters are monomorphic" (take 12 (typeString "\\id -> if id true then id 1 else 2") == "type: cannot")
      , check "occurs check" (typeString "\\x -> x x" == "type: infinite type: t0 would have to contain itself in t0 -> t1")
      , check "mismatch" (take 16 (typeString "1 + true") == "type: cannot mak")
      , check "if needs a Bool" (take 5 (typeString "if 1 then 2 else 3") == "type:")
      , check "branches must agree" (take 5 (typeString "if true then 1 else false") == "type:")
      , check "unknown name" (typeString "\\x -> y" == "type: unknown name y")
      , check "syntax error" (take 7 (typeString "let in") == "syntax:")
      , check "trailing garbage" (take 7 (typeString "1 2 )") == "syntax:")
      , check "recursion with fix" (typeString "fix (\\self n -> if n == 0 then 1 else n * self (n - 1))" == "Int -> Int")
      , check "eval arithmetic" (valueOf "2 + 3 * 4" == "14")
      , check "eval let and lambda" (valueOf "let twice f x = f (f x) in twice (\\n -> n * 3) 7" == "63")
      , check "eval factorial" (valueOf "let fact = fix (\\self n -> if n == 0 then 1 else n * self (n - 1)) in fact 5" == "120")
      , check "eval subtraction is left associative" (valueOf "10 - 3 - 2" == "5")
      , check "precedence" (parseExpr "1 + 2 * 3" == Right (EApp (EApp (EVar "+") (EInt 1)) (EApp (EApp (EVar "*") (EInt 2)) (EInt 3))))
      ]
  unless (and results) exitFailure
