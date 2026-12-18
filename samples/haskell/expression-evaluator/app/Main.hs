module Main (main) where

import Expr (calculate)
import System.IO

main :: IO ()
main = do
  hSetBuffering stdout NoBuffering
  putStrLn "Type an expression such as 2 * (3 + 4), or an empty line to quit."
  loop
  where
    loop = do
      putStr "> "
      eof <- isEOF
      if eof then putStrLn "" else do
        line <- getLine
        if null (words line)
          then putStrLn "Bye."
          else do
            putStrLn (either ("error: " ++) show (calculate line))
            loop
