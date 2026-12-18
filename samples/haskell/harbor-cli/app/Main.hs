module Main (main) where

import Cli
import Options.Applicative (execParser)
import System.Environment (getArgs)

-- | With real arguments: act like a normal command-line tool (help, errors and exit codes included).
-- With none (for instance when started from the IDE): demonstrate a few invocations.
main :: IO ()
main = do
  args <- getArgs
  if null args
    then demo
    else execParser parserInfo >>= mapM_ putStrLn . run

demo :: IO ()
demo = do
  putStrLn "No arguments given, so here are some example invocations (add arguments in Run Configurations to try your own).\n"
  mapM_
    try
    [ ["list"]
    , ["list", "--category", "bread", "--sort", "price"]
    , ["price", "tr-01", "-n", "3", "-d", "10"]
    , ["categories"]
    , ["price", "TR-01", "--qty", "0"]
    , ["list", "--category", "dessert"]
    , ["frobnicate"]
    , ["--help"]
    ]
  where
    try args = do
      putStrLn ("$ harbor-cli " ++ unwords args)
      case parseArgs args of
        Right cmd -> mapM_ (putStrLn . ("  " ++)) (run cmd)
        Left msg -> mapM_ (putStrLn . ("  " ++)) (lines msg)
      putStrLn ""
