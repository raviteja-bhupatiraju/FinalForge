module Main (main) where

import Shop

main :: IO ()
main = do
  putStrLn "The same program, run by three interpreters."

  putStrLn "\n1. Pure, with 5000 cents in the account:"
  let (spent, messages, left) = runPure catalog 5000 basket
  mapM_ (putStrLn . ("  " ++)) messages
  putStrLn ("  result " ++ show spent ++ ", balance left " ++ show left)

  putStrLn "\n2. Pure again, with only 2500 cents (some payments are declined):"
  let (spent2, messages2, left2) = runPure catalog 2500 basket
  mapM_ (putStrLn . ("  " ++)) messages2
  putStrLn ("  result " ++ show spent2 ++ ", balance left " ++ show left2)

  putStrLn "\n3. In IO with 9000 cents:"
  total <- runIO catalog 9000 basket
  putStrLn ("  returned " ++ show total)

  putStrLn ("\n4. Dry run: the program has " ++ show (instructions basket) ++ " instructions (assuming every answer is yes).")
