module Main (main) where

import Data.Aeson (encode)
import qualified Data.ByteString.Lazy as BL
import qualified Data.ByteString.Lazy.Char8 as BC
import Inventory
import Report
import SampleData
import System.Environment (getArgs)

-- | Decode a document and print the report, or the reason it was rejected.
process :: String -> BL.ByteString -> IO ()
process title input = do
  putStrLn ("== " ++ title)
  case decodeInventory input of
    Left err -> putStrLn ("  rejected: " ++ err)
    Right inv -> do
      putStrLn ("  read " ++ show (length (invItems inv)) ++ " items from the " ++ invDepot inv ++ " depot")
      let r = report inv
      putStrLn ("  report: " ++ BC.unpack (encode r))
      putStrLn ("  reorder soon: " ++ show (rpLowStock r))
  putStrLn ""

main :: IO ()
main = do
  args <- getArgs
  case args of
    [] -> do
      process "good inventory" (BC.pack goodInventory)
      process "unknown category" (BC.pack badCategory)
      process "price is not a number" (BC.pack badPrice)
      process "negative quantity" (BC.pack negativeQuantity)
      process "not even JSON" (BC.pack notJson)
      putStrLn "Pass file names as arguments to read your own inventory files."
    files -> mapM_ (\f -> BL.readFile f >>= process f) files
