module Main (main) where

import Life

showBoard :: Board -> IO ()
showBoard = mapM_ (putStrLn . ("  " ++)) . render

main :: IO ()
main = do
  putStrLn "A glider walks diagonally (generations 0 to 4):"
  mapM_ (\(i, b) -> putStrLn ("gen " ++ show (i :: Int)) >> showBoard b) (zip [0 ..] (take 5 (generations glider)))
  putStrLn ("After 4 generations the glider is the same shape moved by (1, 1): " ++ show (generations glider !! 4 == translate (1, 1) glider))

  putStrLn "\nA blinker flips between two shapes:"
  mapM_ showBoard (take 2 (generations blinker))

  putStrLn "\nThe R-pentomino: five cells that stay chaotic for 1103 generations."
  let r = generations rPentomino
  putStrLn ("  population: gen 0 = " ++ show (population (r !! 0)) ++ ", gen 100 = " ++ show (population (r !! 100)) ++ ", gen 1103 = " ++ show (population (r !! 1103)))
  putStrLn ("  it has settled: population at gens 1103, 1500, 3000 = " ++ show [population (r !! n) | n <- [1103, 1500, 3000]])

  putStrLn "\nGosper's glider gun, generation 0:"
  showBoard gosperGun
  let g = generations gosperGun
  putStrLn ("It fires a glider every 30 generations: population at 0, 30, 60, 90, 120 = " ++ show [population (g !! n) | n <- [0, 30, 60, 90, 120]])
