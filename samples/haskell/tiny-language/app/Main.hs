module Main (main) where

import qualified HandParser
import Lang
import qualified MegaParser

script :: String
script =
  unlines
    [ "# Harbor Foods weekly order"
    , "trout  = 3 * 18.5"
    , "shrimp = 2 * 24"
    , "subtotal = trout + shrimp; tax = subtotal * 0.08"
    , "print subtotal + tax"
    , "print 2 ^ 3 ^ 2   # right associative: 2 ^ 9"
    , "print -(1 + 2) * 3"
    ]

main :: IO ()
main = do
  putStrLn "Script:"
  putStr (unlines (map ("  | " ++) (lines script)))
  let hand = HandParser.parseProgram script
      mega = MegaParser.parseProgram script
  putStrLn ("\nBoth parsers build the same tree: " ++ show (hand == mega))
  case hand of
    Left err -> putStrLn ("parse error: " ++ err)
    Right prog -> do
      putStrLn ("A statement as a tree: " ++ show (head prog))
      putStrLn "Output:"
      either (putStrLn . ("  error: " ++)) (mapM_ (putStrLn . ("  " ++))) (run prog)
  let broken = "x = 1 +\nprint x"
  putStrLn "\nA mistake in \"x = 1 +\\nprint x\":"
  putStrLn ("  hand-made: " ++ either id show (HandParser.parseProgram broken))
  putStrLn "  megaparsec:"
  putStr (either (unlines . map ("    " ++) . lines) show (MegaParser.parseProgram broken))
