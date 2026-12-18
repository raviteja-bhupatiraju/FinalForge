module Main (main) where

import Lens
import Model
import qualified Data.Map as Map

main :: IO ()
main = do
  let c = harborFoods

  putStrLn "-- Reading: a path is just composed functions"
  putStrLn ("company:          " ++ c ^. companyName)
  putStrLn ("depot cities:     " ++ show (c ^.. depots . traversed . city))
  putStrLn ("manager names:    " ++ show (c ^.. depots . traversed . manager . name))
  putStrLn ("total stock:      " ++ show (sumOf (depots . traversed . stock . traversed) c))
  putStrLn ("trout in stock:   " ++ show (sumOf (depots . traversed . stock . ix "trout") c))
  putStrLn ("first depot city: " ++ show (preview (depots . traversed . city) c))

  putStrLn "\n-- Writing: update deep inside, rebuild the rest for free"
  let c1 = c & depots . traversed . manager . age %~ (+ 1)
  putStrLn ("ages after a year: " ++ show (c1 ^.. depots . traversed . manager . age))
  let c2 = c & depots . traversed . stock . traversed %~ (+ 10)
  putStrLn ("stock after a delivery: " ++ show (map (Map.toList . (^. stock)) (c2 ^. depots)))
  let c3 = c & depots . traversed . stock . at "caviar" .~ Just 5
  putStrLn ("caviar added to every depot: " ++ show (c3 ^.. depots . traversed . stock . ix "caviar"))
  let c4 = c & companyName .~ "Harbor Foods International"
  putStrLn ("renamed: " ++ show (c4 ^. companyName) ++ " (and the original is untouched: " ++ show (c ^. companyName) ++ ")")

  putStrLn "\n-- Small optics"
  putStrLn ("both on a pair:       " ++ show ((3, 4 :: Int) & both %~ (* 10)))
  putStrLn ("_1 and _2:            " ++ show (("fish", True) & _1 %~ reverse & _2 .~ False))
  putStrLn ("prism _Just' on Just: " ++ show (Just (2 :: Int) & prismT _Just' %~ (+ 1)))
  putStrLn ("prism _Just' on Nothing: " ++ show (Nothing & prismT _Just' %~ (+ (1 :: Int))))
  putStrLn ("prism _Left' over a list: " ++ show ([Left 1, Right "x", Left (2 :: Int)] & traversed . prismT _Left' %~ (* 100)))
