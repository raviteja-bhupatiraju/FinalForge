-- | Two stateful programs that never leave pure code.
module Machine
  ( push
  , pop
  , addTop
  , program
  , runStack
  , nextRandom
  , randoms
  ) where

import State

-- | A stack machine: the state is the stack.
push :: Int -> State [Int] ()
push x = modify (x :)

pop :: State [Int] (Maybe Int)
pop = do
  stack <- get
  case stack of
    [] -> pure Nothing
    (x : rest) -> put rest >> pure (Just x)

-- | Replace the two top items by their sum.
addTop :: State [Int] ()
addTop = do
  a <- pop
  b <- pop
  case (a, b) of
    (Just x, Just y) -> push (x + y)
    _ -> pure ()

-- | Push 1, 2 and 3, add the top two, and report the top of the stack.
program :: State [Int] (Maybe Int)
program = do
  mapM_ push [1, 2, 3]
  addTop
  pop

runStack :: State [Int] a -> (a, [Int])
runStack m = runState m []

-- | A linear congruential generator: the state is the seed.
nextRandom :: State Int Int
nextRandom = do
  seed <- get
  let seed' = (seed * 1103515245 + 12345) `mod` 2147483648
  put seed'
  pure (seed' `div` 65536 `mod` 100)

-- | @n@ numbers below 100 from a seed: the same seed gives the same numbers.
randoms :: Int -> Int -> [Int]
randoms n seed = evalState (mapM (const nextRandom) [1 .. n]) seed
