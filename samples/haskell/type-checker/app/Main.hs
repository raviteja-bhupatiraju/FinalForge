module Main (main) where

import Eval
import Infer
import Parser
import Syntax
import System.Environment (getArgs)

examples :: [String]
examples =
  [ "\\x -> x"
  , "\\f x -> f (f x)"
  , "\\f g x -> f (g x)"
  , "\\x y -> x"
  , "(\\x -> x + 1) 41"
  , "let id = \\x -> x in if id true then id 1 else 2"
  , "\\id -> if id true then id 1 else 2"
  , "let fact = fix (\\self n -> if n == 0 then 1 else n * self (n - 1)) in fact 5"
  , "let twice f x = f (f x) in twice (\\n -> n * 3) 7"
  , "\\x -> x x"
  , "1 + true"
  , "if 1 then 2 else 3"
  , "\\x -> y"
  , "let in"
  ]

-- | Parse, infer, and (when the answer is a plain number or boolean) run.
report :: String -> IO ()
report src = do
  putStrLn src
  case parseExpr src of
    Left err -> putStrLn ("    syntax error: " ++ err)
    Right e -> case typeOf e of
      Left err -> putStrLn ("    type error: " ++ showError err)
      Right t
        | t == TInt || t == TBool -> putStrLn ("    : " ++ prettyType t ++ "   = " ++ showValue (eval e))
        | otherwise -> putStrLn ("    : " ++ prettyType t)

main :: IO ()
main = do
  args <- getArgs
  putStrLn "Expression, then its inferred type (and value when it is a number or boolean):\n"
  mapM_ report (if null args then examples else args)
